//! Discord's soundboard in a call: which sounds this account may play,
//! playing one for everyone, hearing it first, its favourites, its join
//! sound, and hearing the sounds others play. Discord only passes on who
//! played what; each client downloads the sound and mixes it into its own
//! speakers, which [`crate::discord_audio::Hearing`] does here, so echo
//! cancellation hears it too.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Cursor,
    sync::{Arc, Mutex, Weak},
};

use anyhow::{Context, Result, bail};
use backcord_discord::{
    frecency::Uses,
    ready::{self, PRIVATE, permission},
    service::{Discord, Live, Snapshot},
    soundboard::{DEFAULT_VOLUME, JoinSound, MOST_FAVORITES, Sound},
};

use crate::{
    discord_audio::Hearing,
    video::Video,
    video_player::Resampler,
    voice::{SoundChoice, SoundGroup, TOP_SOUNDS},
};

/// Discord takes sounds up to 5.2 s; anything longer is cut there and a
/// little after, so a file that claims more can't fill the memory.
const LONGEST_SECONDS: usize = 6;
/// What the downloaded files kept for playing again may take: a few dozen
/// typical sounds.
const KEPT_FILES: usize = 2 << 20;

/// How long Discord gets to send every server's sounds for [`Catalog`].
const CATALOG_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Every sound this account may choose as a join sound, which needs Nitro:
/// Discord's own and every server's, outside any call.
pub struct Catalog {
    defaults: Arc<[Sound]>,
    servers: HashMap<String, Vec<Sound>>,
    favorites: Vec<String>,
}

impl Catalog {
    /// Asks Discord for the sounds, waiting a few seconds at most for the
    /// servers' to come.
    pub async fn load(discord: &Discord) -> Result<Self> {
        let mut live = discord.live();
        let guilds: Vec<String> = discord
            .snapshots()
            .borrow()
            .servers
            .iter()
            .map(|server| server.id.clone())
            .collect();
        discord.request_soundboard(guilds.clone());
        let (defaults, favorites) =
            tokio::try_join!(discord.default_sounds(), discord.favorite_sounds())?;
        let mut servers = HashMap::new();
        let _ = tokio::time::timeout(CATALOG_WAIT, async {
            while servers.len() < guilds.len() {
                match live.recv().await {
                    Ok(Live::SoundboardSounds { guild, sounds }) => {
                        servers.insert(guild, sounds);
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    Ok(_) | Err(_) => {}
                }
            }
        })
        .await;
        Ok(Self {
            defaults,
            servers,
            favorites,
        })
    }

    /// The sounds in groups, as the call's soundboard shows them.
    pub fn groups(&self, snapshot: &Snapshot) -> Vec<SoundGroup> {
        grouped(
            snapshot,
            &self.defaults,
            &self.servers,
            &self.favorites,
            &[],
            "",
            |sound| sound.available,
        )
    }
}

/// The soundboard of one call, from joining until leaving.
pub(crate) struct Soundboard {
    /// Discord's own sounds, once they came.
    defaults: Arc<[Sound]>,
    /// The sounds of each server asked for, by server.
    servers: HashMap<String, Vec<Sound>>,
    /// The account's favourite sounds, in order.
    favorites: Vec<String>,
    /// Discord said what they are: until then a star, which writes the whole
    /// list, would put its sound in place of them all.
    favorites_came: bool,
    /// The sounds this account played and how often.
    played: Vec<(String, Uses)>,
    /// The call's server's most played sounds, by id, the best first.
    top: Vec<String>,
    /// What may be played as of the last [`Self::groups`]; none until it
    /// runs, and again once the sounds change.
    shown: Option<Option<Allowed>>,
    /// Discord refused to play one: with Soundboard Everywhere the rest go
    /// through the microphone at once.
    refused: bool,
    files: Arc<Mutex<Files>>,
}

/// Which sounds this account may play in the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Allowed {
    /// Its servers' sounds, as with Nitro, rather than only the call's.
    everywhere: bool,
    /// Discord plays the call's server's sounds and its own for it.
    native: bool,
    /// Soundboard Everywhere: the rest go through the microphone.
    through_mic: bool,
}

impl Soundboard {
    /// Asks for the sounds this account may play in a call in `guild`, or
    /// with [`PRIVATE`] a DM's: Discord's own, the server's, and with Nitro
    /// every server's, which Discord's client asks for as a call connects.
    pub(crate) fn start(discord: &Discord, guild: &str) -> Self {
        let snapshot = discord.snapshots().borrow().clone();
        let guilds = if nitro(&snapshot) || crate::extras::soundboard_everywhere() {
            snapshot
                .servers
                .iter()
                .map(|server| server.id.clone())
                .collect()
        } else if guild != PRIVATE {
            vec![guild.to_owned()]
        } else {
            vec![]
        };
        discord.request_soundboard(guilds);
        Self {
            defaults: Arc::from([]),
            servers: HashMap::new(),
            favorites: Vec::new(),
            favorites_came: false,
            played: Vec::new(),
            top: Vec::new(),
            shown: None,
            refused: false,
            files: Arc::default(),
        }
    }

    /// Discord refused to play a sound, which goes through the microphone
    /// instead, and so do all from now on.
    pub(crate) fn refused_natively(&mut self) {
        self.refused = true;
    }

    /// [`allowed`], as this call found it.
    fn allowed(
        &self,
        snapshot: &Snapshot,
        me: &str,
        guild: &str,
        channel: &str,
    ) -> Option<Allowed> {
        allowed(snapshot, me, guild, channel).map(|allowed| after_refusal(allowed, self.refused))
    }

    pub(crate) fn set_defaults(&mut self, sounds: Arc<[Sound]>) {
        self.defaults = sounds;
        self.shown = None;
    }

    /// Whether Discord's list of the favourites came.
    pub(crate) fn favorites_came(&self) -> bool {
        self.favorites_came
    }

    pub(crate) fn set_favorites(&mut self, favorites: Vec<String>) {
        self.favorites_came = true;
        if favorites != self.favorites {
            self.favorites = favorites;
            self.shown = None;
        }
    }

    pub(crate) fn set_played(&mut self, played: Vec<(String, Uses)>) {
        if played != self.played {
            self.played = played;
            self.shown = None;
        }
    }

    /// The call's server's most played sounds, as Discord ranks them.
    pub(crate) fn set_top(&mut self, top: Vec<String>) {
        if top != self.top {
            self.top = top;
            self.shown = None;
        }
    }

    /// This account played the sound `id` just now: it counts for the
    /// suggestions at once, before Discord's settings bring the count back.
    pub(crate) fn counted(&mut self, id: &str, now_ms: u64) {
        backcord_discord::soundboard::count_play(&mut self.played, id, now_ms);
        self.shown = None;
    }

    /// The sounds played most lately, the most first, by id.
    pub(crate) fn suggested(&self, now_ms: u64) -> Arc<[String]> {
        ranked(&self.played, now_ms).into()
    }

    /// The sound with this id, whoever may play it, as a call shows it.
    pub(crate) fn describe(&self, id: &str) -> Option<SoundChoice> {
        let sound = self.all().find(|sound| sound.id == id)?;
        Some(choice(sound, self.favorites.contains(&sound.id)))
    }

    /// Adds the sound `id` to the favourites, last, or takes it out: the
    /// favourites to keep, if they changed, and none before Discord's came.
    /// Discord keeps at most [`MOST_FAVORITES`].
    pub(crate) fn favorite(&mut self, id: &str, favorite: bool) -> Option<Vec<String>> {
        if !self.favorites_came {
            return None;
        }
        let had = self.favorites.iter().any(|kept| kept == id);
        if favorite == had || (favorite && self.favorites.len() >= MOST_FAVORITES) {
            return None;
        }
        if favorite {
            self.favorites.push(id.to_owned());
        } else {
            self.favorites.retain(|kept| kept != id);
        }
        self.shown = None;
        Some(self.favorites.clone())
    }

    /// A server's sounds, all of them, as Discord sent them.
    pub(crate) fn set_server(&mut self, guild: String, sounds: Vec<Sound>) {
        self.servers.insert(guild, sounds);
        self.shown = None;
    }

    /// A server's sound that was added or changed; one of a server not
    /// asked for is left out.
    pub(crate) fn changed(&mut self, sound: Sound) {
        let Some(sounds) = sound
            .guild
            .as_ref()
            .and_then(|guild| self.servers.get_mut(guild))
        else {
            return;
        };
        match sounds.iter_mut().find(|kept| kept.id == sound.id) {
            Some(kept) => *kept = sound,
            None => sounds.push(sound),
        }
        self.shown = None;
    }

    pub(crate) fn deleted(&mut self, guild: &str, id: &str) {
        if let Some(sounds) = self.servers.get_mut(guild) {
            sounds.retain(|sound| sound.id != id);
            self.shown = None;
        }
    }

    /// The sound with this id, if this account may play it in the call.
    pub(crate) fn find(
        &self,
        snapshot: &Snapshot,
        me: &str,
        guild: &str,
        channel: &str,
        id: &str,
    ) -> Option<Sound> {
        let allowed = self.allowed(snapshot, me, guild, channel)?;
        self.all()
            .find(|sound| sound.id == id && playable(sound, guild, allowed))
            .cloned()
    }

    /// Whether `sound` goes into the call through the microphone, as
    /// Soundboard Everywhere plays those Discord wouldn't.
    pub(crate) fn through_mic(
        &self,
        snapshot: &Snapshot,
        me: &str,
        guild: &str,
        channel: &str,
        sound: &Sound,
    ) -> bool {
        self.allowed(snapshot, me, guild, channel)
            .is_some_and(|allowed| only_through_mic(sound, guild, allowed))
    }

    /// Plays the sound `id` into the call through the microphone, as
    /// SoundPad does, and with `here` here too, at half its volume. Nothing
    /// while muted: the others would hear an account that shows muted. With
    /// `here` it counts as played, unless it wasn't.
    pub(crate) fn play_through_mic(
        &mut self,
        discord: &Discord,
        hearing: &Arc<Hearing>,
        id: &str,
        volume: f32,
        here: bool,
    ) {
        let (discord, hearing, files, id) = (
            discord.clone(),
            hearing.clone(),
            self.files.clone(),
            id.to_owned(),
        );
        // From here, so a stop is heard while it still downloads.
        let Some(turn) = self.begin(&id, here) else {
            tracing::info!(sound = id, "muted: no sound goes through the microphone");
            return;
        };
        tokio::spawn(async move {
            let played = async {
                let samples = load(&discord, &files, &id).await?;
                if backcord_discord::soundpad::play(turn, &samples, volume) && here {
                    hearing.play_turn(samples, volume * 0.5, turn);
                }
                anyhow::Ok(())
            };
            if let Err(error) = played.await {
                tracing::warn!(
                    error = format!("{error:#}"),
                    sound = id,
                    "could not play a soundboard sound through the microphone"
                );
            }
        });
    }

    /// The turn of the sound `id` through the microphone, counted as a play
    /// with `counts`; none while muted, which isn't one.
    fn begin(&mut self, id: &str, counts: bool) -> Option<u64> {
        let turn = backcord_discord::soundpad::begin_unmuted()?;
        if counts {
            self.counted(id, crate::clock::now_ms());
        }
        Some(turn)
    }

    fn all(&self) -> impl Iterator<Item = &Sound> {
        self.defaults.iter().chain(self.servers.values().flatten())
    }

    /// The sounds to offer in the call, when they changed since last asked,
    /// or what may be played did: none where the call has no soundboard.
    pub(crate) fn groups(
        &mut self,
        snapshot: &Snapshot,
        me: &str,
        guild: &str,
        channel: &str,
    ) -> Option<Option<Arc<[SoundGroup]>>> {
        let allowed = self.allowed(snapshot, me, guild, channel);
        if self.shown == Some(allowed) {
            return None;
        }
        self.shown = Some(allowed);
        let Some(allowed) = allowed else {
            return Some(None);
        };
        let mut groups = grouped(
            snapshot,
            &self.defaults,
            &self.servers,
            &self.favorites,
            &self.top,
            guild,
            |sound| playable(sound, guild, allowed),
        );
        if allowed.through_mic {
            let ids: HashSet<&str> = self
                .all()
                .filter(|sound| only_through_mic(sound, guild, allowed))
                .map(|sound| sound.id.as_str())
                .collect();
            for group in &mut groups {
                let sounds = group.sounds.iter().map(|sound| &sound.id);
                group.through_mic = sounds
                    .filter(|id| ids.contains(id.as_str()))
                    .cloned()
                    .collect();
            }
        }
        Some(Some(groups.into()))
    }

    /// Downloads the sound `id`, unless this call has it, for the play that
    /// follows: it waits for this, and doesn't ask again.
    pub(crate) fn fetch(&self, discord: &Discord, id: &str) {
        let (discord, files, id) = (discord.clone(), self.files.clone(), id.to_owned());
        tokio::spawn(async move {
            if let Err(error) = file(&files, &id, discord.sound_file(&id)).await {
                // A play that waited for it says why. One that comes after
                // it failed asks for itself, as any new try does.
                tracing::debug!(error = format!("{error:#}"), sound = id, "no sound yet");
            }
        });
    }

    /// Plays the sound `id` into the call at its own `volume`, downloading
    /// it unless this call played it already.
    pub(crate) fn play(
        &self,
        discord: &Discord,
        hearing: &Arc<Hearing>,
        id: &str,
        volume: f32,
        who: Option<u64>,
    ) {
        let (discord, hearing, files, id) = (
            discord.clone(),
            hearing.clone(),
            self.files.clone(),
            id.to_owned(),
        );
        tokio::spawn(async move {
            let played = async {
                let samples = load(&discord, &files, &id).await?;
                // Who played it shows speaking while it lasts.
                if let Some(user) = who {
                    let seconds = samples.len() as f64 / (2.0 * crate::audio_io::RATE as f64);
                    hearing.sounding(user, std::time::Duration::from_secs_f64(seconds));
                }
                hearing.play(samples, volume);
                anyhow::Ok(())
            };
            if let Err(error) = played.await {
                tracing::warn!(
                    error = format!("{error:#}"),
                    sound = id,
                    "could not play a soundboard sound"
                );
            }
        });
    }
}

/// The sounds `fits` lets through, in groups as Discord's picker lists them:
/// the favourites, in their order, then `top`, the call's server's most
/// played, Discord's "Top Sounds in {guildName}", the server `first`'s
/// sounds, the other servers' in the account's order, and Discord's own.
pub fn grouped(
    snapshot: &Snapshot,
    defaults: &[Sound],
    servers: &HashMap<String, Vec<Sound>>,
    favorites: &[String],
    top: &[String],
    first: &str,
    fits: impl Fn(&Sound) -> bool,
) -> Vec<SoundGroup> {
    let all = || defaults.iter().chain(servers.values().flatten());
    let choices = |sounds: &mut dyn Iterator<Item = &Sound>| -> Vec<SoundChoice> {
        sounds
            .filter(|sound| fits(sound))
            .map(|sound| choice(sound, favorites.contains(&sound.id)))
            .collect()
    };
    let mut groups = Vec::new();
    let favorite = choices(
        &mut favorites
            .iter()
            .filter_map(|id| all().find(|sound| &sound.id == id)),
    );
    if !favorite.is_empty() {
        groups.push(SoundGroup {
            name: "Favorites".into(),
            sounds: favorite,
            server: None,
            through_mic: Vec::new(),
        });
    }
    let top = choices(
        &mut top
            .iter()
            .filter_map(|id| all().find(|sound| &sound.id == id)),
    );
    if !top.is_empty() {
        groups.push(SoundGroup {
            name: TOP_SOUNDS.into(),
            sounds: top,
            server: None,
            through_mic: Vec::new(),
        });
    }
    let mut ordered: Vec<&_> = snapshot.servers.iter().collect();
    ordered.sort_by_key(|server| server.id != first);
    groups.extend(ordered.into_iter().filter_map(|server| {
        let sounds = choices(&mut servers.get(&server.id)?.iter());
        (!sounds.is_empty()).then(|| SoundGroup {
            name: server.name.clone(),
            sounds,
            server: Some(server.id.clone()),
            through_mic: Vec::new(),
        })
    }));
    let defaults = choices(&mut defaults.iter());
    if !defaults.is_empty() {
        groups.push(SoundGroup {
            name: "Default".into(),
            sounds: defaults,
            server: None,
            through_mic: Vec::new(),
        });
    }
    groups
}

/// What a play counts for by its age in days, as Discord's client weighs
/// what it suggests.
fn weight(days: i64) -> u32 {
    match days {
        ..=3 => 100,
        4..=15 => 70,
        16..=30 => 50,
        31..=45 => 30,
        46..=80 => 10,
        _ => 1,
    }
}

/// The sounds `played`, the most played lately first, by id.
pub(crate) fn ranked(played: &[(String, Uses)], now_ms: u64) -> Vec<String> {
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    let mut scored: Vec<(&str, u64)> = played
        .iter()
        .filter(|(_, uses)| !uses.recent.is_empty())
        .map(|(id, uses)| {
            let recent: u64 = uses
                .recent
                .iter()
                .rev()
                .take(10)
                .map(|at| u64::from(weight((now_ms as i64 - *at as i64) / DAY_MS)))
                .sum();
            let score = u64::from(uses.total.max(1)) * recent / uses.recent.len() as u64;
            (id.as_str(), score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    scored.into_iter().map(|(id, _)| id.to_owned()).collect()
}

/// The gain the account's soundboard volume plays sounds at, on top of
/// their own; Discord keeps it already on its slider's curve.
pub(crate) fn gain(snapshot: &Snapshot) -> f32 {
    (snapshot.soundboard_volume.unwrap_or(DEFAULT_VOLUME) / 100.0).clamp(0.0, 1.0)
}

/// The join sound the account's settings give a call in `guild`: the
/// server's own, else the one for every server, which a DM's call plays.
pub fn join_sound<'a>(snapshot: &'a Snapshot, guild: &str) -> Option<&'a JoinSound> {
    let server = (guild != PRIVATE)
        .then(|| {
            snapshot
                .join_sounds
                .iter()
                .find(|join| join.server.as_deref() == Some(guild))
        })
        .flatten();
    server.or_else(|| {
        snapshot
            .join_sounds
            .iter()
            .find(|join| join.server.is_none())
    })
}

/// The voice channel, by Discord id, to join next without the join sound:
/// Join Without Entrance Sound, which the next call takes, whichever it is.
static QUIET_JOIN: Mutex<Option<String>> = Mutex::new(None);

/// The next call into `channel` plays no join sound.
pub fn join_quietly(channel: &str) {
    *quiet_join() = Some(channel.to_owned());
}

/// Whether the call into `channel` starting now was joined without its
/// join sound; it asks once.
pub(crate) fn joined_quietly(channel: &str) -> bool {
    quiet_join().take().as_deref() == Some(channel)
}

/// [`QUIET_JOIN`], held even after a panic elsewhere while it was.
fn quiet_join() -> std::sync::MutexGuard<'static, Option<String>> {
    QUIET_JOIN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Where a sound of the server `guild` is from, none for Discord's own,
/// as far as this account knows without asking.
pub(crate) fn origin(snapshot: &Snapshot, guild: Option<&str>) -> crate::voice::Origin {
    use crate::voice::Origin;
    match guild {
        None => Origin::Discord,
        Some(guild) if snapshot.servers.iter().any(|server| server.id == guild) => {
            Origin::Server(guild.to_owned())
        }
        Some(guild) => Origin::Looking(guild.to_owned()),
    }
}

/// Where a sound of a server this account isn't in is from: Discord shows
/// a discoverable server's preview, and nothing of an invite-only one.
pub(crate) async fn look_up_origin(discord: &Discord, guild: &str) -> crate::voice::Origin {
    match discord.guild_preview(guild).await {
        Ok(preview) if preview.discoverable => crate::voice::Origin::Discoverable {
            guild: guild.to_owned(),
            name: preview.name,
        },
        _ => crate::voice::Origin::Private,
    }
}

/// Whether this account has Nitro, which plays any of its servers' sounds.
pub(crate) fn nitro(snapshot: &Snapshot) -> bool {
    snapshot
        .account
        .as_ref()
        .is_some_and(|account| account.premium_type > 0)
}

/// Which sounds this account may play in `channel`, or none where it may
/// play none: in a server's voice channel it needs Speak and Use Soundboard,
/// as Discord's client checks; a DM's call always has one.
fn allowed(snapshot: &Snapshot, me: &str, guild: &str, channel: &str) -> Option<Allowed> {
    let nitro = nitro(snapshot);
    let through_mic = crate::extras::soundboard_everywhere();
    if guild == PRIVATE {
        return Some(Allowed {
            everywhere: nitro,
            native: true,
            through_mic,
        });
    }
    let server = snapshot.servers.iter().find(|server| server.id == guild)?;
    let found = server
        .voice_channels
        .iter()
        .find(|found| found.id == channel)?;
    let permissions = server.channel_permissions(found, me, &server.marks.roles);
    let needed = permission::SPEAK | permission::USE_SOUNDBOARD;
    if permissions & needed == needed {
        return Some(Allowed {
            everywhere: nitro && permissions & permission::USE_EXTERNAL_SOUNDS != 0,
            native: true,
            through_mic,
        });
    }
    // Without Use Soundboard, all go through the microphone, which needs
    // only Speak.
    (through_mic && permissions & permission::SPEAK != 0).then_some(Allowed {
        everywhere: false,
        native: false,
        through_mic,
    })
}

/// What may be played once Discord `refused` a sound: with Soundboard
/// Everywhere, nothing but through the microphone.
fn after_refusal(allowed: Allowed, refused: bool) -> Allowed {
    Allowed {
        native: allowed.native && !(refused && allowed.through_mic),
        ..allowed
    }
}

/// Whether `sound` may play in a call in `guild`: Discord's own anywhere,
/// a server's in its own voice channels, and with Nitro anywhere; never
/// while the server lacks the boosts its slot needs.
fn playable(sound: &Sound, guild: &str, allowed: Allowed) -> bool {
    sound.available
        && (allowed.through_mic
            || (allowed.native
                && match &sound.guild {
                    None => true,
                    Some(own) => own == guild || allowed.everywhere,
                }))
}

/// Whether `sound` goes into a call in `guild` only through the microphone,
/// as Discord wouldn't play it for this account.
fn only_through_mic(sound: &Sound, guild: &str, allowed: Allowed) -> bool {
    let natively = Allowed {
        through_mic: false,
        ..allowed
    };
    allowed.through_mic && !playable(sound, guild, natively)
}

fn choice(sound: &Sound, favorite: bool) -> SoundChoice {
    let picture = sound
        .emoji_id
        .as_deref()
        .map(|id| ready::custom_emoji(id, false, 48));
    SoundChoice {
        id: sound.id.clone(),
        name: sound.name.clone(),
        // A custom emoji's name isn't a glyph.
        emoji: match picture {
            Some(_) => String::new(),
            None => sound.emoji_name.clone().unwrap_or_default(),
        },
        picture,
        favorite,
        guild: sound.guild.clone(),
        volume: (sound.volume * 100.0).round() as u8,
        added_by: sound.user.clone(),
    }
}

/// The files this call downloaded, the latest last.
struct Files {
    kept: VecDeque<(String, Arc<[u8]>)>,
    /// What each file on its way is waited for by, by its sound's id: held
    /// only by those who wait.
    coming: HashMap<String, Weak<Turn>>,
    size: usize,
    /// Tells what they take ([`crate::held`]).
    held: crate::held::Held,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            kept: VecDeque::new(),
            coming: HashMap::new(),
            size: 0,
            held: crate::held::SOUNDS.hold(0),
        }
    }
}

/// Who holds it downloads the file; the others wait for that.
/// If it couldn't come it says why, and those who waited don't ask again.
type Turn = tokio::sync::Mutex<Option<String>>;

impl Files {
    /// The turn to download the sound `id`, one for all who want it now.
    fn turn(&mut self, id: &str) -> Arc<Turn> {
        self.coming.retain(|_, turn| turn.strong_count() > 0);
        if let Some(turn) = self.coming.get(id).and_then(Weak::upgrade) {
            return turn;
        }
        let turn = Arc::new(Turn::default());
        self.coming.insert(id.to_owned(), Arc::downgrade(&turn));
        turn
    }

    fn get(&mut self, id: &str) -> Option<Arc<[u8]>> {
        let at = self.kept.iter().position(|(kept, _)| kept == id)?;
        let found = self.kept.remove(at)?;
        let data = found.1.clone();
        self.kept.push_back(found);
        Some(data)
    }

    fn keep(&mut self, id: &str, data: Arc<[u8]>) {
        if self.kept.iter().any(|(kept, _)| kept == id) {
            return;
        }
        self.size += data.len();
        self.kept.push_back((id.to_owned(), data));
        while self.size > KEPT_FILES
            && let Some((_, gone)) = self.kept.pop_front()
        {
            self.size -= gone.len();
        }
        self.held.set(self.size);
    }
}

/// The sound `id`'s samples: from the call's kept files, or downloaded
/// and kept there.
async fn load(discord: &Discord, files: &Mutex<Files>, id: &str) -> Result<Vec<i16>> {
    let data = file(files, id, discord.sound_file(id)).await?;
    tokio::task::spawn_blocking(move || decode(&data)).await?
}

/// The sound `id`'s file: kept, or as `download` gives it, which goes only if
/// it neither is nor comes for another who wanted it a moment before: who
/// waits for that one takes its failure too.
async fn file(
    files: &Mutex<Files>,
    id: &str,
    download: impl Future<Output = Result<Vec<u8>>>,
) -> Result<Arc<[u8]>> {
    let turn = {
        let mut files = files.lock().unwrap();
        if let Some(data) = files.get(id) {
            return Ok(data);
        }
        files.turn(id)
    };
    let mut failed = turn.lock().await;
    let came = files.lock().unwrap().get(id);
    if let Some(data) = came {
        return Ok(data);
    }
    if let Some(error) = &*failed {
        bail!("{error}");
    }
    let data: Arc<[u8]> = match download.await {
        Ok(data) => data.into(),
        Err(error) => {
            *failed = Some(format!("{error:#}"));
            return Err(error);
        }
    };
    files.lock().unwrap().keep(id, data.clone());
    Ok(data)
}

/// A sound's file, MP3 or Ogg, as 48 kHz interleaved stereo.
pub(crate) fn decode(data: &[u8]) -> Result<Vec<i16>> {
    decode_up_to(data, LONGEST_SECONDS)
}

/// [`decode`], keeping up to `seconds` of the sound.
pub(crate) fn decode_up_to(data: &[u8], seconds: usize) -> Result<Vec<i16>> {
    let mut file = Video::open_sound(Cursor::new(data)).context("not a sound BACKCORD can play")?;
    let (rate, channels) = file.sound.context("the file has no sound")?;
    let mut resampler = Resampler::new(rate, channels);
    let longest = seconds * crate::audio_io::RATE as usize * 2;
    let mut samples = Vec::new();
    while samples.len() < longest && file.decode_sound()?.is_some() {
        let sound = file.sound();
        resampler.follow(sound.rate, sound.channels);
        samples.extend(
            resampler
                .run(sound.samples)
                .into_iter()
                .map(|sample| (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16),
        );
    }
    if samples.is_empty() {
        bail!("the sound is empty");
    }
    samples.truncate(longest);
    samples.shrink_to_fit();
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../testing/fixtures")
                .join(name),
        )
        .unwrap()
    }

    #[test]
    fn decodes_view_extras_and_ogg_to_48_khz_stereo() {
        // A 44.1 kHz mono MP3 and a 48 kHz mono Ogg Opus file, as Discord's
        // sounds come.
        for (name, seconds) in [("soundboard-tone.mp3", 0.5), ("voice-tone.ogg", 2.0)] {
            let samples = decode(&fixture(name)).unwrap();
            let length = samples.len() as f32 / 2.0 / crate::audio_io::RATE as f32;
            assert!((length - seconds).abs() < 0.1, "{name} lasts {length} s");
            let loudest = samples
                .iter()
                .map(|sample| sample.unsigned_abs())
                .max()
                .unwrap();
            assert!(loudest > 3000, "{name} peaks at {loudest}");
        }
        assert!(decode(b"not a sound").is_err());
    }

    /// A small file that claims a sample a second would take gigabytes at
    /// 48 kHz, and BACKCORD with it.
    #[test]
    fn a_sound_of_an_absurdly_low_rate_is_refused() {
        // A WAV file of 4096 silent samples, 16-bit mono.
        let wav = |rate: u32| {
            let mut file = b"RIFF".to_vec();
            file.extend(8228u32.to_le_bytes());
            file.extend(b"WAVEfmt ");
            file.extend(16u32.to_le_bytes());
            file.extend([1, 0, 1, 0]);
            file.extend(rate.to_le_bytes());
            file.extend((rate * 2).to_le_bytes());
            file.extend([2, 0, 16, 0]);
            file.extend(b"data");
            file.extend(8192u32.to_le_bytes());
            file.resize(44 + 8192, 0);
            file
        };
        let half_a_second = decode(&wav(8_000)).unwrap().len();
        assert!(
            (40_000..=50_000).contains(&half_a_second),
            "{half_a_second}"
        );
        assert!(decode(&wav(1)).is_err());
    }

    #[test]
    fn keeps_the_latest_files_up_to_their_size() {
        let mut files = Files::default();
        let half: Arc<[u8]> = vec![0; KEPT_FILES / 2].into();
        files.keep("1", half.clone());
        files.keep("2", half.clone());
        // Played again, the first is the latest, and the second goes.
        assert!(files.get("1").is_some());
        files.keep("3", half);
        assert!(files.get("2").is_none());
        assert!(files.get("1").is_some() && files.get("3").is_some());
    }

    fn empty_board() -> Soundboard {
        Soundboard {
            defaults: Arc::from([]),
            servers: HashMap::new(),
            favorites: Vec::new(),
            favorites_came: false,
            played: Vec::new(),
            top: Vec::new(),
            shown: None,
            refused: false,
            files: Arc::default(),
        }
    }

    /// Clicked while muted, a sound that goes through the microphone doesn't
    /// play, and rose among the suggestions all the same.
    #[test]
    fn a_sound_the_mute_keeps_back_isnt_counted() {
        let mut board = empty_board();
        backcord_discord::soundpad::set_muted(true);
        let turn = board.begin("9", true);
        backcord_discord::soundpad::set_muted(false);
        assert_eq!((turn, board.played.len()), (None, 0));
        assert!(board.begin("9", true).is_some());
        assert_eq!(board.played.len(), 1);
        assert!(board.begin("8", false).is_some());
        assert_eq!(board.played.len(), 1, "counted at the click");
    }

    #[test]
    fn a_star_waits_for_the_accounts_favourite_sounds() {
        let mut board = empty_board();
        // It would be written as the whole list, in place of the account's.
        assert_eq!(board.favorite("9", true), None);
        board.set_favorites(vec!["1".into()]);
        assert_eq!(
            board.favorite("9", true),
            Some(vec!["1".to_owned(), "9".to_owned()])
        );
        // An account with none may star its first.
        board.set_favorites(vec![]);
        assert_eq!(board.favorite("9", true), Some(vec!["9".to_owned()]));
    }

    #[test]
    fn suggests_the_sounds_played_most_lately_first() {
        const DAY: u64 = 24 * 60 * 60 * 1000;
        let now = 100 * DAY;
        let uses = |total, recent: Vec<u64>| Uses { total, recent };
        let played = vec![
            ("old".to_owned(), uses(50, vec![now - 90 * DAY])),
            ("lately".to_owned(), uses(3, vec![now - DAY, now - DAY / 2])),
            ("often".to_owned(), uses(20, vec![now - 20 * DAY])),
            ("never".to_owned(), uses(0, vec![])),
        ];
        assert_eq!(ranked(&played, now), ["often", "lately", "old"]);
    }

    /// A sound wanted again while it's on its way is waited for, and asked for
    /// once, and so is one that couldn't come; a later try asks for it anew.
    #[tokio::test]
    async fn a_sound_on_its_way_isnt_asked_for_again() {
        let files = Mutex::new(Files::default());
        let asked = std::sync::atomic::AtomicU32::new(0);
        let wants = |id: &'static str, comes: bool| {
            let (files, asked) = (&files, &asked);
            file(files, id, async move {
                asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                for _ in 0..3 {
                    tokio::task::yield_now().await;
                }
                if !comes {
                    bail!("no such sound");
                }
                Ok(id.as_bytes().to_vec())
            })
        };
        let times = || asked.swap(0, std::sync::atomic::Ordering::SeqCst);
        // The press, then the click before it came.
        let (press, click) = tokio::join!(wants("1", true), wants("1", true));
        assert_eq!((&*press.unwrap(), &*click.unwrap()), (&b"1"[..], &b"1"[..]));
        assert_eq!(times(), 1);
        assert_eq!(&*wants("1", true).await.unwrap(), b"1");
        assert_eq!(times(), 0, "kept");
        let (press, click) = tokio::join!(wants("2", false), wants("2", true));
        assert!(press.is_err());
        assert_eq!(click.unwrap_err().to_string(), "no such sound");
        assert_eq!(times(), 1, "the click takes the press's failure");
        assert_eq!(&*wants("2", true).await.unwrap(), b"2");
        assert_eq!(times(), 1, "a new try");
        // Two sounds don't wait for each other, and nothing is left behind.
        let (one, other) = tokio::join!(wants("3", true), wants("4", true));
        assert!(one.is_ok() && other.is_ok());
        assert_eq!(times(), 2);
        let mut files = files.lock().unwrap();
        files.turn("5");
        assert_eq!(files.coming.len(), 1);
    }

    #[test]
    fn plays_discords_sounds_anywhere_and_a_servers_in_it() {
        let sound = |guild: Option<&str>, available| Sound {
            id: "1".into(),
            name: "quack".into(),
            guild: guild.map(str::to_owned),
            volume: 1.0,
            emoji_id: None,
            emoji_name: None,
            available,
            user: None,
        };
        let without = Allowed {
            everywhere: false,
            native: true,
            through_mic: false,
        };
        let with = Allowed {
            everywhere: true,
            ..without
        };
        let mic = Allowed {
            native: false,
            through_mic: true,
            ..without
        };
        assert!(playable(&sound(None, true), PRIVATE, without));
        assert!(playable(&sound(Some("10"), true), "10", without));
        assert!(!playable(&sound(Some("10"), true), "11", without));
        assert!(playable(&sound(Some("10"), true), "11", with));
        assert!(!playable(&sound(Some("10"), false), "10", with));
        // Soundboard Everywhere: any server's, through the microphone.
        assert!(playable(&sound(Some("10"), true), "11", mic));
        assert!(playable(&sound(None, true), "11", mic));
        assert!(!playable(&sound(Some("10"), false), "11", mic));
        // Only what Discord wouldn't play goes that way.
        let both = Allowed {
            native: true,
            ..mic
        };
        assert!(only_through_mic(&sound(Some("10"), true), "11", both));
        assert!(!only_through_mic(&sound(Some("10"), true), "10", both));
        assert!(!only_through_mic(&sound(None, true), "11", both));
        assert!(only_through_mic(&sound(None, true), "11", mic));
        assert!(!only_through_mic(&sound(Some("10"), true), "11", without));
        // Refused one, Discord isn't asked again: the popup shows them all
        // as the microphone's. Without Soundboard Everywhere it still is.
        let after = after_refusal(both, true);
        assert!(only_through_mic(&sound(Some("10"), true), "10", after));
        assert_ne!(after, both, "so the popup is told");
        assert_eq!(after_refusal(both, false), both);
        assert_eq!(after_refusal(without, true), without);
    }
}
