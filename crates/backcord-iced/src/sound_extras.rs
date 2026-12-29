//! What the plug-ins of `settings/pages/sound_extras_page.rs` do: Stream Crop
//! says what shape a watched stream is cut to; Place Sounds keeps a
//! notification sound for a person, a server or a channel, plays it and
//! shares them as a pack, and one for a word a message says; Trophies counts
//! what's done in BACKCORD; and Taskbar Call Buttons tells the desktop what
//! its buttons show. Camera Image is the core's (`backcord_core::camera_image`).

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use backcord_core::{application::Action, sounds::Sound};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::Task;

use crate::app::{App, Message};
use crate::desktop::{Thumbar, ThumbarButton};
use crate::layout::Prefs;
use crate::menus::{MenuAct, MenuRow};
use crate::settings::sound_extras_page::{self as plugins, SoundExtras};

/// What Place Sounds' dialog says of the last pack: for the moment only.
pub const PACK_SAID: &str = "~pack_said";
/// What a place's sound is kept under, before its id: the file's name in
/// the data folder's sounds, a bar, and the name it was chosen by.
pub const SOUND: &str = "sound:";
/// Where the words with a sound are kept: a line for each, the word, a tab,
/// and what a place's sound keeps. The key's name has them sealed in
/// `layout.json` (`kept_secrets`), as they may say what's private.
pub const WORD_SOUNDS: &str = "word_sounds_secret";
/// The word being written in the dialog: for the moment only.
pub const WORD: &str = "~sound_word";
/// The most words with a sound, and how long one may be.
const MOST_WORDS: usize = 100;
const LONGEST_WORD: usize = 60;
/// A person's id under this is the place of their join sound: what plays
/// as they come into the call this account is in.
const JOIN: &str = "join:";
/// What a join sound of BACKCORD's own starts with, in place of a file's
/// name; one of [`JOIN_SOUNDS`]' keys follows.
const OWN: char = '=';
/// The sounds of BACKCORD's that may tell someone's joining: how each is
/// kept, and what it announces elsewhere.
const JOIN_SOUNDS: [(&str, Sound, &str); 8] = [
    (
        "viewer_join",
        Sound::ViewerJoin,
        "Someone starts watching a stream",
    ),
    (
        "stream_start",
        Sound::StreamStart,
        "Someone starts streaming",
    ),
    ("camera_on", Sound::CameraOn, "Turning your camera on"),
    (
        "activity_start",
        Sound::ActivityStart,
        "An Activity starting",
    ),
    ("moved", Sound::Moved, "Being moved to another channel"),
    ("message", Sound::Message, "A message"),
    ("mention", Sound::Mention, "A mention"),
    ("unmute", Sound::Unmute, "Unmuting"),
];
/// A pack's mark, what it says of whose sounds they are (this plug-in's
/// places', or a sound preset's of Notifications), and the most one may
/// weigh.
pub(crate) const PACK_MARK: &str = "backcord_sound_pack";
const PLACES_PACK: u64 = 1;
pub(crate) const PRESET_PACK: u64 = 2;
pub(crate) const PACK_LARGEST: u64 = 96 * 1024 * 1024;
/// The most sounds a pack of each kind may have: one for each of BACKCORD's
/// in a preset's.
const PLACES_MOST: usize = 2000;
pub(crate) const PRESET_MOST: usize = Sound::ALL.len();
const TOO_MANY: &str = "That pack has too many sounds.";
/// Trophies' counts are kept under this and each one's name; the run of
/// days going now, and the last day counted (days since the year 1).
const TROPHY: &str = "trophy:";
pub const STREAK: &str = "trophy:streak";
const LAST_DAY: &str = "trophy:last";
/// How often Trophies looks at the day, the servers and the friends.
const LOOK_EVERY: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub enum Event {
    /// Camera Image: the camera in use as it films again.
    CameraReset,
    /// Place Sounds: choose a file for the place; the file copied in; play
    /// the place's sound; take it away.
    SoundPick(String),
    SoundCopied(String, Option<Result<crate::layout::ChosenSound, String>>),
    SoundPlay(String),
    SoundClear(String),
    /// The same for a word: a file chosen for the one written, copied in,
    /// played, taken away.
    WordPick,
    WordCopied(String, Option<Result<crate::layout::ChosenSound, String>>),
    WordPlay(String),
    WordClear(String),
    /// Someone's join sound is one of BACKCORD's, by its key in
    /// [`JOIN_SOUNDS`].
    SoundUse(String, String),
    /// Its pack: write one, read one, what was read (each place and what
    /// it keeps), and what to say of either.
    PackExport,
    PackImport,
    PackRead(Option<Result<Vec<(String, String)>, String>>),
    PackSaid(Option<String>),
    /// Words to the clipboard.
    Copy(String),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Trophies: since when the call's time is uncounted, on the clock of
    /// the time awake (a night asleep in a call isn't time in it), the part
    /// of a minute left over, and when the day is looked at next.
    voice_since: Option<Duration>,
    voice_left: Duration,
    look_due: Option<Instant>,
    /// Taskbar Call Buttons: what the desktop was last told.
    thumbar: Option<Option<Thumbar>>,
    /// Place Sounds: the call and the others in it, while someone has a
    /// join sound.
    in_call: Option<(String, Vec<String>)>,
}

fn on(prefs: &Prefs, plugin: SoundExtras) -> bool {
    plugins::is_on(prefs, plugin)
}

/// Writes a setting and keeps it; empty takes it away.
fn put(app: &mut App, key: &str, written: String) {
    if written.is_empty() {
        app.layout.prefs.mq7_text.remove(key);
    } else {
        app.layout.prefs.mq7_text.insert(key.to_owned(), written);
    }
    if !key.starts_with('~') {
        plugins::keep_text(app.client.root(), &app.layout.prefs);
    }
}

// Stream Crop.

/// A shape as written, `4:3`, as width over height; 0, the tile's own,
/// for anything else.
pub fn shape(written: &str) -> f32 {
    written
        .split_once(':')
        .and_then(|(width, height)| {
            let (width, height): (f32, f32) = (width.parse().ok()?, height.parse().ok()?);
            (width > 0.0 && height > 0.0).then_some(width / height)
        })
        .unwrap_or(0.0)
}

/// What a video is cut to: a stream watched while Stream Crop is on, and
/// a camera too where that's chosen.
pub fn crop(prefs: &Prefs, stream: bool, camera: bool) -> Option<f32> {
    let cut = on(prefs, SoundExtras::StreamCrop)
        && (stream || camera && plugins::text_of(prefs, plugins::CROP_CAMERAS) == "on");
    cut.then(|| shape(plugins::text_of(prefs, plugins::CROP_SHAPE)))
}

// Place Sounds.

/// The sound of BACKCORD's kept as `file`, and its name; none for a
/// file's.
fn own_sound(file: &str) -> Option<(Sound, &'static str)> {
    let key = file.strip_prefix(OWN)?;
    JOIN_SOUNDS
        .iter()
        .find(|(kept, ..)| *kept == key)
        .map(|(_, sound, name)| (*sound, tr(name)))
}

/// The sounds chosen: each place's id, its file and the name it had.
pub fn place_sounds(prefs: &Prefs) -> Vec<(&str, &str, &str)> {
    prefs
        .mq7_text
        .iter()
        .filter_map(|(key, kept)| {
            let (file, name) = kept.split_once('|')?;
            let name = own_sound(file).map_or(name, |(_, name)| name);
            Some((key.strip_prefix(SOUND)?, file, name))
        })
        .collect()
}

/// The file of the place `id`'s sound, in the data folder `root`.
fn sound_file(prefs: &Prefs, root: &Path, id: &str) -> Option<PathBuf> {
    let kept = prefs.mq7_text.get(&format!("{SOUND}{id}"))?;
    let (file, _) = kept.split_once('|')?;
    in_folder(root, file)
}

/// The sound kept as `file`, in the data folder `root`.
fn in_folder(root: &Path, file: &str) -> Option<PathBuf> {
    // A name only: nothing outside the sounds' folder.
    (!file.is_empty() && !file.starts_with(OWN) && !file.contains(['/', '\\']) && file != "..")
        .then(|| root.join(backcord_core::sounds::FOLDER).join(file))
}

/// Whether the words with a sound didn't open: they're neither known nor
/// written over.
pub fn words_locked(prefs: &Prefs) -> bool {
    backcord_core::backcord_discord::kept_secrets::is_sealed(plugins::text_of(prefs, WORD_SOUNDS))
}

/// The words with a sound: each one, its file and the name it had.
pub fn word_sounds(prefs: &Prefs) -> Vec<(&str, &str, &str)> {
    if words_locked(prefs) {
        return Vec::new();
    }
    plugins::text_of(prefs, WORD_SOUNDS)
        .lines()
        .filter_map(|line| {
            let (word, kept) = line.split_once('\t')?;
            let (file, name) = kept.split_once('|')?;
            Some((word, file, name))
        })
        .collect()
}

/// A word as it's kept: on one line, its spaces one each.
fn tidy(word: &str) -> String {
    let word: String = word.split_whitespace().collect::<Vec<_>>().join(" ");
    word.chars().take(LONGEST_WORD).collect()
}

/// The sound of the first word `body` says, whole and in any case.
pub fn word_sound(prefs: &Prefs, root: &Path, body: &str) -> Option<PathBuf> {
    use backcord_core::backcord_discord::notify_rules::whole_word;
    if !on(prefs, SoundExtras::PlaceSounds) {
        return None;
    }
    let words = word_sounds(prefs);
    if words.is_empty() {
        return None;
    }
    let body = body.to_lowercase();
    words
        .into_iter()
        .find(|(word, ..)| !word.is_empty() && whole_word(&body, &word.to_lowercase()))
        .and_then(|(_, file, _)| in_folder(root, file))
}

/// Plays the sound of a word the message `alert` tells of says, as loud as
/// `sound` would be; false when none has one. Under App Lock its words
/// aren't known, and the usual sound plays.
pub fn play_word(app: &App, alert: &backcord_core::chat::Alert, sound: Sound) -> bool {
    if app.lock.locked || alert.english_body || !crate::alert_extras::is_message(alert) {
        return false;
    }
    let root = app.client.root();
    let Some(file) = word_sound(&app.layout.prefs, root, &alert.body) else {
        return false;
    };
    if crate::call::audible(app, sound) {
        play_file(app, file, sound);
    }
    true
}

/// Plays `file` as loud as `sound`, which plays in place of one that won't.
fn play_file(app: &App, file: PathBuf, sound: Sound) {
    backcord_core::sounds::play(
        app.client.root(),
        Some(file),
        sound,
        app.layout.voice.sound_gain(sound),
        app.client.state().voice.speaker.as_deref(),
    );
}

/// Keeps `word`'s sound, or takes it away with none; its file before goes.
fn put_word(app: &mut App, word: &str, sound: Option<String>) {
    let prefs = &app.layout.prefs;
    let same = |other: &str| other.to_lowercase() == word.to_lowercase();
    let mut lines = Vec::new();
    for (kept, file, name) in word_sounds(prefs) {
        if !same(kept) {
            lines.push(format!("{kept}\t{file}|{name}"));
        } else if let Some(file) = in_folder(app.client.root(), file) {
            std::fs::remove_file(file).ok();
        }
    }
    lines.extend(sound.map(|sound| format!("{word}\t{sound}")));
    put(app, WORD_SOUNDS, lines.join("\n"));
}

/// Asks for a sound file and copies it into the data folder `root`; none
/// when none was chosen.
async fn pick(root: PathBuf) -> Option<Result<crate::layout::ChosenSound, String>> {
    let file = crate::file_dialog::new()
        .set_title(tr("Choose a sound"))
        .add_filter("MP3, Ogg, WAV", &["mp3", "ogg", "wav"])
        .pick_file()
        .await?;
    let path = file.path().to_owned();
    let copied =
        tokio::task::spawn_blocking(move || crate::settings::copy_sound(&root, &path)).await;
    Some(copied.unwrap_or_else(|error| Err(error.to_string())))
}

/// The sound for a notification in `room` by `author`, in `server`:
/// the person's, else the channel's, else the server's.
pub fn sound_for(
    prefs: &Prefs,
    root: &Path,
    author: Option<&str>,
    room: &str,
    server: Option<&str>,
) -> Option<PathBuf> {
    if !on(prefs, SoundExtras::PlaceSounds) {
        return None;
    }
    [author, Some(room), server]
        .into_iter()
        .flatten()
        .find_map(|id| sound_file(prefs, root, id))
}

/// Plays the sound of its own that a notification in `room` has, as loud
/// as `sound` would be; false when it has none, and the usual one plays.
pub fn play_for(app: &App, room: &str, sound: Sound) -> bool {
    let prefs = &app.layout.prefs;
    if !on(prefs, SoundExtras::PlaceSounds) {
        return false;
    }
    let state = app.client.state();
    let server = state
        .servers
        .iter()
        .find(|server| server.channels.iter().any(|channel| channel == room));
    let author = backcord_core::last_notified::author(room);
    let root = app.client.root();
    let Some(file) = sound_for(
        prefs,
        root,
        author.as_deref(),
        room,
        server.map(|server| server.id.as_str()),
    ) else {
        return false;
    };
    if crate::call::audible(app, sound) {
        backcord_core::sounds::play(
            root,
            Some(file),
            sound,
            app.layout.voice.sound_gain(sound),
            state.voice.speaker.as_deref(),
        );
    }
    true
}

/// Whether anyone has a join sound of their own.
fn has_joins(prefs: &Prefs) -> bool {
    on(prefs, SoundExtras::PlaceSounds)
        && prefs.mq7_text.keys().any(|key| {
            key.strip_prefix(SOUND)
                .is_some_and(|id| id.starts_with(JOIN))
        })
}

/// Follows who's in the call, and gives the one who came into it since the
/// last look and has a join sound; those there as this account joined
/// didn't. Nothing is followed while nobody has one.
pub fn joined(app: &mut App) -> Option<String> {
    if !has_joins(&app.layout.prefs) {
        app.sound_extras.in_call = None;
        return None;
    }
    let voice = &app.client.state().voice;
    let Some(room) = voice.room.as_ref().filter(|_| voice.active()) else {
        app.sound_extras.in_call = None;
        return None;
    };
    let here: Vec<String> = voice
        .participants
        .iter()
        .filter(|one| !one.local && one.connected)
        .map(|one| one.person.clone())
        .collect();
    let before = app
        .sound_extras
        .in_call
        .replace((room.clone(), here.clone()))
        .filter(|(before, _)| before == room);
    let (_, before) = before?;
    here.into_iter().find(|person| {
        !before.contains(person)
            && app
                .layout
                .prefs
                .mq7_text
                .contains_key(&format!("{SOUND}{JOIN}{person}"))
    })
}

/// Plays `person`'s join sound, as loud as the usual one and only when that
/// one would be heard.
pub fn play_join(app: &App, person: &str) {
    if crate::call::audible(app, Sound::Join) {
        play_place(app, &format!("{JOIN}{person}"), Sound::Join);
    }
}

/// Plays what the place `id` keeps, as loud as `like`, which plays in place
/// of a file that won't.
fn play_place(app: &App, id: &str, like: Sound) {
    let prefs = &app.layout.prefs;
    let root = app.client.root();
    let own = prefs
        .mq7_text
        .get(&format!("{SOUND}{id}"))
        .and_then(|kept| own_sound(kept.split_once('|')?.0));
    let (file, sound) = match own {
        Some((sound, _)) => (app.layout.voice.sound_file(root, sound), sound),
        None => match sound_file(prefs, root, id) {
            Some(file) => (Some(file), like),
            None => return,
        },
    };
    backcord_core::sounds::play(
        root,
        file,
        sound,
        app.layout.voice.sound_gain(like),
        app.client.state().voice.speaker.as_deref(),
    );
}

/// What the place `id` is called: a server's or a channel's name, a
/// friend's, else the id; someone's join sound says so.
pub fn place_name(state: &backcord_core::application::AppState, id: &str) -> String {
    if let Some(person) = id.strip_prefix(JOIN) {
        return tf("{} (joining a call)", &[place_name(state, person)]);
    }
    if let Some(server) = state.servers.iter().find(|server| server.id == id) {
        return server.name.clone();
    }
    if let Some(room) = state.rooms.iter().find(|room| room.id == id) {
        return if room.direct {
            room.name.clone()
        } else {
            format!("#{}", room.name)
        };
    }
    state
        .friends
        .iter()
        .find(|friend| friend.id == id)
        .map_or_else(|| id.to_owned(), |friend| friend.name.clone())
}

/// Place Sounds' row in the menu of the person, server, channel or DM
/// `id`: choose a file, hear it, or go back to the usual sound.
pub fn sound_rows(prefs: &Prefs, id: &str) -> Vec<MenuRow> {
    if !on(prefs, SoundExtras::PlaceSounds) || id.is_empty() || id.contains('|') {
        return Vec::new();
    }
    let chosen = prefs
        .mq7_text
        .get(&format!("{SOUND}{id}"))
        .and_then(|kept| kept.split_once('|'))
        .map(|(_, name)| name.to_owned());
    let has = chosen.is_some();
    let submenu = vec![
        MenuRow::plain(MenuAct::SoundExtrasSound, tr("Choose a File…")).key(format!("{id}|pick")),
        MenuRow {
            disabled: !has,
            ..MenuRow::plain(MenuAct::SoundExtrasSound, tr("Play")).key(format!("{id}|play"))
        },
        MenuRow {
            disabled: !has,
            ..MenuRow::plain(MenuAct::SoundExtrasSound, tr("Usual Sound"))
                .key(format!("{id}|clear"))
        },
    ];
    vec![MenuRow {
        separated: true,
        subtitle: chosen.map(Into::into),
        submenu,
        ..MenuRow::new(
            MenuAct::SoundExtrasSound,
            tr("Notification Sound"),
            crate::pictures::Icon::Bell,
        )
    }]
}

/// The row for `person`'s join sound in their menu: a file, one of
/// BACKCORD's sounds, hear it, or go back to the usual one.
pub fn join_rows(prefs: &Prefs, person: &str) -> Vec<MenuRow> {
    if !on(prefs, SoundExtras::PlaceSounds) || person.is_empty() || person.contains('|') {
        return Vec::new();
    }
    let id = format!("{JOIN}{person}");
    let kept = prefs
        .mq7_text
        .get(&format!("{SOUND}{id}"))
        .and_then(|kept| kept.split_once('|'));
    let own = kept.and_then(|(file, _)| own_sound(file));
    let row = |label: &'static str, act: &str| {
        MenuRow::plain(MenuAct::SoundExtrasSound, label).key(format!("{id}|{act}"))
    };
    let mut submenu = vec![row(tr("Choose a File…"), "pick")];
    submenu.extend(
        JOIN_SOUNDS
            .iter()
            .enumerate()
            .map(|(index, (key, sound, name))| MenuRow {
                separated: index == 0,
                check: if own.is_some_and(|(own, _)| own == *sound) {
                    crate::controls::Check::Current
                } else {
                    crate::controls::Check::None
                },
                ..row(tr(name), &format!("{OWN}{key}"))
            }),
    );
    submenu.push(MenuRow {
        separated: true,
        disabled: kept.is_none(),
        ..row(tr("Play"), "play")
    });
    submenu.push(MenuRow {
        disabled: kept.is_none(),
        ..row(tr("Usual Sound"), "clear")
    });
    vec![MenuRow {
        subtitle: kept
            .map(|(_, name)| own.map_or_else(|| name.to_owned().into(), |own| own.1.into())),
        submenu,
        ..MenuRow::new(
            MenuAct::SoundExtrasSound,
            tr("Join Sound"),
            crate::pictures::Icon::Music,
        )
    }]
}

/// A row of that submenu was chosen: `key` is the place's id, a bar and
/// what to do.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    let Some((id, act)) = key.rsplit_once('|') else {
        return focus;
    };
    let event = match act {
        "pick" => Event::SoundPick(id.to_owned()),
        "play" => Event::SoundPlay(id.to_owned()),
        "clear" => Event::SoundClear(id.to_owned()),
        act if act.starts_with(OWN) => Event::SoundUse(id.to_owned(), act[1..].to_owned()),
        _ => return focus,
    };
    Task::batch([focus, update(app, event)])
}

/// Takes the sound of the place `id` away, and its file.
fn clear_sound(app: &mut App, id: &str) {
    if let Some(file) = sound_file(&app.layout.prefs, app.client.root(), id) {
        std::fs::remove_file(file).ok();
    }
    put(app, &format!("{SOUND}{id}"), String::new());
}

/// A pack of `sounds` (each place's id, its file and its name), as its
/// file's text.
fn pack(sounds: &[(String, PathBuf, String)]) -> Result<String, String> {
    let sounds = sounds
        .iter()
        .map(|(id, file, name)| packed(id, file, name))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::json!({ PACK_MARK: PLACES_PACK, "sounds": sounds }).to_string())
}

/// A sound as a pack holds it: what it's for, its name and its `file`.
pub(crate) fn packed(id: &str, file: &Path, name: &str) -> Result<serde_json::Value, String> {
    let data = std::fs::read(file).map_err(|error| format!("{name}: {error}"))?;
    Ok(serde_json::json!({
        "id": id,
        "name": name,
        "data": crate::backdrop::base64(&data),
    }))
}

/// A sound read from a pack; anything else it has is passed over.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub(crate) struct PackedSound {
    pub id: String,
    name: Option<String>,
    data: String,
    /// The grid it was made on, in a preset's.
    pub made: Option<backcord_core::sound_maker::Notes>,
}

/// A pack's sounds, `MOST` at most: one with more is refused as the next
/// comes, so a file made to fill the memory doesn't.
struct PackedSounds<const MOST: usize>(Vec<PackedSound>);

impl<'de, const MOST: usize> serde::Deserialize<'de> for PackedSounds<MOST> {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct UpTo<const MOST: usize>;

        impl<'de, const MOST: usize> serde::de::Visitor<'de> for UpTo<MOST> {
            type Value = Vec<PackedSound>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a list of sounds")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut sounds = Vec::new();
                while let Some(sound) = seq.next_element()? {
                    if sounds.len() == MOST {
                        return Err(serde::de::Error::custom(TOO_MANY));
                    }
                    sounds.push(sound);
                }
                Ok(sounds)
            }
        }

        from.deserialize_seq(UpTo::<MOST>).map(Self)
    }
}

/// A pack's `text` read: its name, if it has one, and its sounds, once
/// it's of the kind `wanted` and has `MOST` at most.
pub(crate) fn pack_json<const MOST: usize>(
    text: &[u8],
    wanted: u64,
) -> Result<(String, Vec<PackedSound>), String> {
    #[derive(serde::Deserialize)]
    struct Kind {
        #[serde(rename = "backcord_sound_pack")]
        kind: Option<u64>,
    }
    #[derive(serde::Deserialize)]
    struct Pack<const MOST: usize> {
        name: Option<String>,
        sounds: PackedSounds<MOST>,
    }
    let not_one = || tr("That file isn't a sound pack.").to_owned();
    let Kind { kind } = serde_json::from_slice(text).map_err(|_| not_one())?;
    if kind != Some(wanted) {
        return Err(match kind {
            Some(PLACES_PACK) => {
                tr("That pack is Place Sounds': import it in that plug-in's settings.").to_owned()
            }
            Some(PRESET_PACK) => {
                tr("That pack is a sound preset: import it in Settings › Notifications.").to_owned()
            }
            _ => not_one(),
        });
    }
    let pack: Pack<MOST> = serde_json::from_slice(text).map_err(|error| {
        if error.to_string().starts_with(TOO_MANY) {
            tr(TOO_MANY).to_owned()
        } else {
            not_one()
        }
    })?;
    Ok((pack.name.unwrap_or_default(), pack.sounds.0))
}

/// Copies what a pack's `sound` holds into `folder`, as `stem` and its
/// name's extension: the file and the name. None for one that can't be
/// played, or is too large.
pub(crate) fn unpacked(
    folder: &Path,
    sound: &PackedSound,
    stem: &str,
) -> Result<Option<(String, String)>, String> {
    let Some(data) = crate::backdrop::unbase64(&sound.data) else {
        return Ok(None);
    };
    if data.len() > backcord_core::sounds::LARGEST_FILE
        || backcord_core::sounds::check(&data).is_err()
    {
        return Ok(None);
    }
    let name: String = sound
        .name
        .as_deref()
        .unwrap_or("sound")
        .chars()
        .filter(|c| *c != '|' && !c.is_control())
        .take(80)
        .collect();
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .filter(|extension| {
            !extension.is_empty()
                && extension.len() <= 4
                && extension.chars().all(|c| c.is_ascii_alphanumeric())
        })
        .unwrap_or_else(|| "mp3".to_owned());
    let file = format!("{stem}.{extension}");
    crate::small_tools::write_whole(&folder.join(&file), &data)
        .map_err(|error| error.to_string())?;
    Ok(Some((file, name)))
}

/// Reads a pack's text and copies its sounds into the data folder
/// `root`: each place's id and what's kept for it. A sound that can't
/// be played, or is too large, is left out.
fn unpack(root: &Path, text: &[u8]) -> Result<Vec<(String, String)>, String> {
    let (_, sounds) = pack_json::<PLACES_MOST>(text, PLACES_PACK)?;
    let folder = root.join(backcord_core::sounds::FOLDER);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut read = Vec::new();
    for (index, sound) in sounds.iter().enumerate() {
        let id = &sound.id;
        if id.is_empty() || id.len() > 96 || id.contains(['|', '\n']) {
            continue;
        }
        let Some((file, name)) = unpacked(&folder, sound, &format!("mq7-{stamp}-{index}"))? else {
            continue;
        };
        read.push((id.clone(), format!("{file}|{name}")));
    }
    Ok(read)
}

// Trophies.

/// A trophy: its name, what earns it, what its count is kept under, and
/// the counts that earn Bronze, Silver, Gold and Platinum.
pub struct Trophy {
    pub name: &'static str,
    pub about: &'static str,
    counter: &'static str,
    letter: char,
    pub steps: [u64; 4],
}

pub const TROPHIES: [Trophy; 6] = [
    Trophy {
        name: "Chatterbox",
        about: "Messages sent",
        counter: "messages",
        letter: 'm',
        steps: [10, 100, 1000, 10000],
    },
    Trophy {
        name: "Voice Regular",
        about: "Minutes spent in calls",
        counter: "voice",
        letter: 'v',
        steps: [60, 600, 6000, 60000],
    },
    Trophy {
        name: "Loyal",
        about: "Days BACKCORD was used",
        counter: "days",
        letter: 'd',
        steps: [7, 30, 100, 365],
    },
    Trophy {
        name: "On a Roll",
        about: "Longest run of days in a row",
        counter: "best",
        letter: 'b',
        steps: [3, 7, 30, 100],
    },
    Trophy {
        name: "Explorer",
        about: "Servers joined at once",
        counter: "servers",
        letter: 's',
        steps: [5, 20, 50, 100],
    },
    Trophy {
        name: "Sociable",
        about: "Friends at once",
        counter: "friends",
        letter: 'f',
        steps: [5, 25, 50, 100],
    },
];
const MESSAGES: usize = 0;
const VOICE: usize = 1;
const DAYS: usize = 2;
const BEST: usize = 3;
const SERVERS: usize = 4;
const FRIENDS: usize = 5;

const TIERS: [&str; 5] = ["No trophy yet", "Bronze", "Silver", "Gold", "Platinum"];

/// A count as kept under `key`.
pub fn count(prefs: &Prefs, key: &str) -> u64 {
    plugins::text_of(prefs, key).parse().unwrap_or(0)
}

/// Every trophy's count, in their order.
pub fn counts(prefs: &Prefs) -> [u64; 6] {
    std::array::from_fn(|index| count(prefs, &format!("{TROPHY}{}", TROPHIES[index].counter)))
}

/// The tier `value` earns: 0 for none, up to 4 for Platinum.
pub fn tier(trophy: &Trophy, value: u64) -> usize {
    trophy.steps.iter().filter(|step| value >= **step).count()
}

/// A trophy's tier and how far it is to the next, in words.
pub fn progress(trophy: &Trophy, value: u64) -> String {
    let tier = tier(trophy, value);
    match trophy.steps.get(tier) {
        Some(next) => format!("{} ({value} / {next})", tr(TIERS[tier])),
        None => format!("{} ({value})", tr(TIERS[tier])),
    }
}

/// The counts as a code to give a friend.
pub fn code(counts: &[u64; 6]) -> String {
    use std::fmt::Write;
    let mut code = String::from("BCT1");
    for (trophy, value) in TROPHIES.iter().zip(counts) {
        write!(code, " {}{value}", trophy.letter).ok();
    }
    code
}

/// A friend's code as its counts; none while it isn't one.
pub fn read_code(code: &str) -> Option<[u64; 6]> {
    let mut parts = code.split_whitespace();
    if parts.next()? != "BCT1" {
        return None;
    }
    let mut counts = [0; 6];
    for part in parts {
        let mut letters = part.chars();
        let letter = letters.next()?;
        if let Some(index) = TROPHIES.iter().position(|trophy| trophy.letter == letter) {
            counts[index] = letters.as_str().parse().ok()?;
        }
    }
    Some(counts)
}

/// A trophy's count becomes `value`, if that's more: kept, and a tier
/// newly earned is told.
fn raise(app: &mut App, index: usize, value: u64) {
    let trophy = &TROPHIES[index];
    let key = format!("{TROPHY}{}", trophy.counter);
    let was = count(&app.layout.prefs, &key);
    if value <= was {
        return;
    }
    put(app, &key, value.to_string());
    let earned = tier(trophy, value);
    if earned > tier(trophy, was) {
        app.client.dispatch(Action::Notice(t(format!(
            "Trophy earned: {} ({})",
            tr(trophy.name),
            tr(TIERS[earned])
        ))));
    }
}

fn add(app: &mut App, index: usize, by: u64) {
    let now = counts(&app.layout.prefs)[index];
    raise(app, index, now + by);
}

/// A day begins: the run of days after `last` (the last day counted)
/// with `streak` days in it, as `today` makes it; none on the same day.
pub fn day_run(last: u64, streak: u64, today: u64) -> Option<u64> {
    match today.checked_sub(last) {
        Some(0) => None,
        Some(1) => Some(streak + 1),
        _ => Some(1),
    }
}

/// A message was sent from the composer.
pub fn sent(app: &mut App) {
    if on(&app.layout.prefs, SoundExtras::Trophies) {
        add(app, MESSAGES, 1);
    }
}

/// After each change, in the main window: the taskbar's buttons, and
/// Trophies' time in calls, days, servers and friends.
pub fn synced(app: &mut App) {
    if crate::chatwin::is_child() {
        return;
    }
    thumbar_sync(app);
    if !on(&app.layout.prefs, SoundExtras::Trophies) {
        app.sound_extras.voice_since = None;
        return;
    }
    let awake = backcord_core::clock::awake();
    // The time since the last look counts as the call ends, too.
    let since = app.sound_extras.voice_since.take();
    if app.client.state().voice.active() {
        app.sound_extras.voice_since = Some(awake);
    }
    if let Some(since) = since {
        app.sound_extras.voice_left += awake.saturating_sub(since);
        let minutes = app.sound_extras.voice_left.as_secs() / 60;
        if minutes > 0 {
            app.sound_extras.voice_left -= Duration::from_secs(minutes * 60);
            add(app, VOICE, minutes);
        }
    }
    let now = Instant::now();
    if app.sound_extras.look_due.is_some_and(|due| now < due) {
        return;
    }
    app.sound_extras.look_due = Some(now + LOOK_EVERY);
    use chrono::Datelike;
    let today = u64::try_from(chrono::Local::now().date_naive().num_days_from_ce()).unwrap_or(0);
    let prefs = &app.layout.prefs;
    if let Some(run) = day_run(count(prefs, LAST_DAY), count(prefs, STREAK), today) {
        put(app, LAST_DAY, today.to_string());
        put(app, STREAK, run.to_string());
        add(app, DAYS, 1);
        raise(app, BEST, run);
    }
    let state = app.client.state();
    let (servers, friends) = (state.servers.len() as u64, state.friends.len() as u64);
    raise(app, SERVERS, servers);
    raise(app, FRIENDS, friends);
}

// Taskbar Call Buttons.

/// What the taskbar's buttons show now: none outside a call, or off.
pub fn thumbar(app: &App) -> Option<Thumbar> {
    let voice = &app.client.state().voice;
    let (muted, deafened) = crate::account::silenced(app);
    (on(&app.layout.prefs, SoundExtras::Thumbar) && voice.active()).then(|| Thumbar {
        muted,
        deafened,
        camera: voice
            .can_film
            .then(|| voice.camera_phase != backcord_core::voice::CameraPhase::Off),
    })
}

/// Tells the desktop when what they show changed.
fn thumbar_sync(app: &mut App) {
    let shown = thumbar(app);
    if app.sound_extras.thumbar != Some(shown) {
        // Never told and nothing to show: the desktop has no buttons yet.
        if app.sound_extras.thumbar.is_some() || shown.is_some() {
            crate::desktop::desktop().thumbar(shown);
        }
        app.sound_extras.thumbar = Some(shown);
    }
}

/// One of the taskbar's buttons was clicked.
pub fn thumbar_clicked(app: &mut App, button: ThumbarButton) -> Task<Message> {
    if !app.client.state().voice.active() {
        return Task::none();
    }
    let done = match button {
        ThumbarButton::Mute => crate::account::update(app, crate::account::Event::Mute),
        ThumbarButton::Deafen => crate::account::update(app, crate::account::Event::Deafen),
        ThumbarButton::Camera => crate::call::update(app, crate::call::Event::Camera),
        ThumbarButton::Disconnect => {
            app.client
                .dispatch(Action::Voice(backcord_core::voice::Command::Leave));
            Task::none()
        }
    };
    Task::batch([done, app.sync()])
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::CameraReset => {
            crate::settings::backup::copies::before_reset(app.client.root());
            // The camera in use alone: the others keep theirs.
            let camera = plugins::camera(app.client.state()).map(|camera| camera.id.clone());
            if let Some(id) = camera {
                let rest = backcord_core::camera_image::Look::default().written();
                put(app, &format!("{}{id}", plugins::CAMERA), rest);
            } else {
                put(app, plugins::EXPOSURE, String::new());
                put(app, plugins::SATURATION, String::new());
            }
            plugins::apply(&app.layout.prefs);
            Task::none()
        }
        Event::SoundPick(id) => {
            let root = app.client.root().to_owned();
            Task::perform(pick(root), move |copied| {
                Message::SoundExtras(Event::SoundCopied(id, copied))
            })
        }
        Event::SoundCopied(_, None) => Task::none(),
        Event::SoundCopied(id, Some(copied)) => {
            match copied {
                Ok(chosen) => {
                    clear_sound(app, &id);
                    let name = chosen.name.replace('|', " ");
                    put(
                        app,
                        &format!("{SOUND}{id}"),
                        format!("{}|{name}", chosen.file),
                    );
                }
                Err(error) => app.client.dispatch(Action::Notice(error)),
            }
            app.sync()
        }
        Event::SoundPlay(id) => {
            let like = if id.starts_with(JOIN) {
                Sound::Join
            } else {
                Sound::Message
            };
            if crate::call::audible(app, like) {
                play_place(app, &id, like);
            }
            Task::none()
        }
        Event::SoundUse(id, key) => {
            if let Some((_, _, name)) = JOIN_SOUNDS.iter().find(|(kept, ..)| *kept == key) {
                clear_sound(app, &id);
                put(app, &format!("{SOUND}{id}"), format!("{OWN}{key}|{name}"));
            }
            Task::none()
        }
        Event::SoundClear(id) => {
            clear_sound(app, &id);
            Task::none()
        }
        Event::WordPick => {
            let word = tidy(plugins::text_of(&app.layout.prefs, WORD));
            if word.is_empty() {
                return Task::none();
            }
            let there = app.layout.prefs.mq7_text.get_mut(WORD_SOUNDS);
            if !crate::layout::reads(app.client.root(), WORD_SOUNDS, there) {
                let why = tr(crate::layout::SEALED).to_owned();
                app.client.dispatch(Action::Notice(why));
                return app.sync();
            }
            let root = app.client.root().to_owned();
            Task::perform(pick(root), move |copied| {
                Message::SoundExtras(Event::WordCopied(word, copied))
            })
        }
        Event::WordCopied(_, None) => Task::none(),
        Event::WordCopied(word, Some(copied)) => {
            let words = word_sounds(&app.layout.prefs);
            let full = words.len() >= MOST_WORDS && !words.iter().any(|(kept, ..)| *kept == word);
            match copied {
                Ok(chosen) if full || words_locked(&app.layout.prefs) => {
                    if let Some(file) = in_folder(app.client.root(), &chosen.file) {
                        std::fs::remove_file(file).ok();
                    }
                    let why = tr("No more words can have a sound: take one away first.");
                    app.client.dispatch(Action::Notice(why.to_owned()));
                }
                Ok(chosen) => {
                    let name = chosen.name.replace(['|', '\t', '\n', '\r'], " ");
                    put_word(app, &word, Some(format!("{}|{name}", chosen.file)));
                    put(app, WORD, String::new());
                }
                Err(error) => app.client.dispatch(Action::Notice(error)),
            }
            app.sync()
        }
        Event::WordPlay(word) => {
            let file = word_sounds(&app.layout.prefs)
                .into_iter()
                .find(|(kept, ..)| *kept == word)
                .and_then(|(_, file, _)| in_folder(app.client.root(), file));
            if let Some(file) = file
                && crate::call::audible(app, Sound::Message)
            {
                play_file(app, file, Sound::Message);
            }
            Task::none()
        }
        Event::WordClear(word) => {
            put_word(app, &word, None);
            Task::none()
        }
        Event::PackExport => {
            let root = app.client.root();
            let sounds: Vec<(String, PathBuf, String)> = place_sounds(&app.layout.prefs)
                .into_iter()
                .filter_map(|(id, _, name)| {
                    let file = sound_file(&app.layout.prefs, root, id)?;
                    Some((id.to_owned(), file, name.to_owned()))
                })
                .collect();
            if sounds.is_empty() {
                put(
                    app,
                    PACK_SAID,
                    tr("There's no sound to export yet.").to_owned(),
                );
                return Task::none();
            }
            Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(tr("Export Pack"))
                        .set_file_name("backcord-sounds.json")
                        .save_file()
                        .await?;
                    let path = file.path().to_owned();
                    let count = sounds.len();
                    let written = tokio::task::spawn_blocking(move || {
                        let text = pack(&sounds)?;
                        if text.len() as u64 > PACK_LARGEST {
                            return Err(tr(
                                "These sounds are too large for one pack: take some away first.",
                            )
                            .to_owned());
                        }
                        crate::small_tools::write_whole(&path, text)
                            .map_err(|error| error.to_string())
                    })
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()));
                    Some(match written {
                        Ok(()) => t(format!("{count} sounds exported.")),
                        Err(error) => error,
                    })
                },
                |said| Message::SoundExtras(Event::PackSaid(said)),
            )
        }
        Event::PackImport => {
            let root = app.client.root().to_owned();
            Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(tr("Import Pack"))
                        .add_filter("JSON", &["json"])
                        .pick_file()
                        .await?;
                    let path = file.path().to_owned();
                    Some(
                        tokio::task::spawn_blocking(move || {
                            let large = std::fs::metadata(&path)
                                .map_err(|error| error.to_string())?
                                .len();
                            if large > PACK_LARGEST {
                                return Err("That file isn't a sound pack.".to_owned());
                            }
                            let text = std::fs::read(&path).map_err(|error| error.to_string())?;
                            unpack(&root, &text)
                        })
                        .await
                        .unwrap_or_else(|error| Err(error.to_string())),
                    )
                },
                |read| Message::SoundExtras(Event::PackRead(read)),
            )
        }
        Event::PackRead(None) | Event::PackSaid(None) => Task::none(),
        Event::PackRead(Some(read)) => {
            let said = match read {
                Ok(sounds) => {
                    let count = sounds.len();
                    for (id, kept) in sounds {
                        clear_sound(app, &id);
                        put(app, &format!("{SOUND}{id}"), kept);
                    }
                    t(format!("{count} sounds imported."))
                }
                Err(error) => t(error),
            };
            put(app, PACK_SAID, said);
            Task::none()
        }
        Event::PackSaid(Some(said)) => {
            put(app, PACK_SAID, said);
            Task::none()
        }
        Event::Copy(words) => iced::clipboard::write(words),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_is_read_as_width_over_height() {
        assert_eq!(shape("4:3"), 4.0 / 3.0);
        assert_eq!(shape("1:1"), 1.0);
        assert_eq!(shape(""), 0.0);
        assert_eq!(shape("0:3"), 0.0);
        let mut prefs = Prefs::default();
        assert_eq!(crop(&prefs, true, false), None, "off");
        prefs
            .mq7_on
            .insert(SoundExtras::StreamCrop.key().into(), true);
        assert_eq!(crop(&prefs, true, false), Some(0.0));
        assert_eq!(crop(&prefs, false, true), None, "cameras stay whole");
        prefs
            .mq7_text
            .insert(plugins::CROP_CAMERAS.into(), "on".into());
        prefs
            .mq7_text
            .insert(plugins::CROP_SHAPE.into(), "21:9".into());
        assert_eq!(crop(&prefs, false, true), Some(21.0 / 9.0));
        assert_eq!(crop(&prefs, false, false), None, "nor a clip");
    }

    #[test]
    fn a_persons_sound_comes_before_the_channels_and_the_servers() {
        let root = Path::new("/data");
        let mut prefs = Prefs::default();
        for (id, file) in [("p1", "a.mp3"), ("c1", "b.mp3"), ("s1", "c.mp3")] {
            prefs
                .mq7_text
                .insert(format!("{SOUND}{id}"), format!("{file}|{file}"));
        }
        prefs
            .mq7_text
            .insert(format!("{SOUND}bad"), "../x.mp3|x".into());
        assert_eq!(sound_for(&prefs, root, Some("p1"), "c1", Some("s1")), None);
        assert!(sound_rows(&prefs, "p1").is_empty());
        prefs
            .mq7_on
            .insert(SoundExtras::PlaceSounds.key().into(), true);
        let of = |author, room, server| {
            sound_for(&prefs, root, author, room, server)
                .map(|file| file.file_name().unwrap().to_string_lossy().into_owned())
        };
        assert_eq!(of(Some("p1"), "c1", Some("s1")).as_deref(), Some("a.mp3"));
        assert_eq!(of(Some("p2"), "c1", Some("s1")).as_deref(), Some("b.mp3"));
        assert_eq!(of(None, "c2", Some("s1")).as_deref(), Some("c.mp3"));
        assert_eq!(of(None, "c2", None), None);
        assert_eq!(of(None, "bad", None), None, "nothing outside the folder");
        assert_eq!(place_sounds(&prefs).len(), 4);
        // The menu's row says the file chosen, and offers the three.
        let rows = sound_rows(&prefs, "p1");
        assert_eq!(rows[0].subtitle.as_deref(), Some("a.mp3"));
        assert_eq!(rows[0].submenu.len(), 3);
        assert!(sound_rows(&prefs, "p9")[0].submenu[1].disabled);
    }

    /// Someone's join sound is kept beside their notification sound: a file,
    /// or one of BACKCORD's, which is no file of the sounds' folder.
    #[test]
    fn a_join_sound_is_a_file_or_one_of_backcords() {
        let root = Path::new("/data");
        let mut prefs = Prefs::default();
        assert!(join_rows(&prefs, "7").is_empty(), "off");
        prefs
            .mq7_on
            .insert(SoundExtras::PlaceSounds.key().into(), true);
        assert!(!has_joins(&prefs));
        prefs
            .mq7_text
            .insert(format!("{SOUND}{JOIN}7"), "=mention|A mention".into());
        assert!(has_joins(&prefs));
        assert_eq!(sound_for(&prefs, root, Some("7"), "c", None), None);
        assert_eq!(sound_file(&prefs, root, "join:7"), None);
        assert_eq!(own_sound("=mention").map(|own| own.0), Some(Sound::Mention));
        assert!(own_sound("=nothing").is_none() && own_sound("a.mp3").is_none());
        let rows = join_rows(&prefs, "7");
        assert_eq!(rows[0].subtitle.as_deref(), Some("A mention"));
        let current: Vec<&str> = rows[0]
            .submenu
            .iter()
            .filter(|row| row.check == crate::controls::Check::Current)
            .map(|row| row.key.as_str())
            .collect();
        assert_eq!(current, ["join:7|=mention"]);
        prefs
            .mq7_text
            .insert(format!("{SOUND}{JOIN}7"), "chosen-1.mp3|hi.mp3".into());
        assert!(sound_file(&prefs, root, "join:7").is_some());
        assert_eq!(
            join_rows(&prefs, "7")[0].subtitle.as_deref(),
            Some("hi.mp3")
        );
        // Each is kept as the core names it, and named as in Notifications.
        for (key, sound, _) in JOIN_SOUNDS {
            assert_eq!(serde_json::json!(sound), key);
        }
    }

    #[test]
    fn a_pack_that_isnt_one_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        assert!(unpack(folder.path(), b"{}").is_err());
        assert!(unpack(folder.path(), b"nope").is_err());
        // What isn't a sound is left out.
        let pack = serde_json::json!({PACK_MARK: 1, "sounds": [
            {"id": "p1", "name": "x.mp3", "data": crate::backdrop::base64(b"not a sound")},
            {"id": "a|b", "name": "x.mp3", "data": ""},
        ]});
        assert_eq!(
            unpack(folder.path(), pack.to_string().as_bytes()),
            Ok(vec![])
        );
        let many = |count: usize| {
            let sounds = vec![serde_json::json!({}); count];
            serde_json::json!({PACK_MARK: PLACES_PACK, "sounds": sounds}).to_string()
        };
        assert_eq!(
            unpack(folder.path(), many(PLACES_MOST).as_bytes()),
            Ok(vec![])
        );
        let refused = unpack(folder.path(), many(PLACES_MOST + 1).as_bytes());
        assert_eq!(refused.unwrap_err(), tr(TOO_MANY));
    }

    #[test]
    fn trophies_go_from_bronze_to_platinum() {
        let chatter = &TROPHIES[MESSAGES];
        assert_eq!(tier(chatter, 9), 0);
        assert_eq!(tier(chatter, 10), 1);
        assert_eq!(tier(chatter, 10_000), 4);
        assert_eq!(progress(chatter, 120), "Silver (120 / 1000)");
        assert_eq!(progress(chatter, 20_000), "Platinum (20000)");
        let counts = [120, 61, 8, 3, 0, 5];
        let code = code(&counts);
        assert_eq!(code, "BCT1 m120 v61 d8 b3 s0 f5");
        assert_eq!(read_code(&code), Some(counts));
        assert_eq!(read_code("hello"), None);
        assert_eq!(read_code("BCT1 mx"), None);
        // A later version's trophy is skipped.
        assert_eq!(read_code("BCT1 m1 z9"), Some([1, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn a_run_of_days_goes_on_the_day_after_and_starts_again_later() {
        assert_eq!(day_run(100, 4, 100), None);
        assert_eq!(day_run(100, 4, 101), Some(5));
        assert_eq!(day_run(100, 4, 103), Some(1));
        assert_eq!(day_run(0, 0, 739_000), Some(1), "the first day");
        assert_eq!(day_run(100, 4, 99), Some(1), "the clock went back");
    }
}
