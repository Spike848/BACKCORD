//! Risky voice automations, in Plugins (Testcord 203, 205, 206, 210, 212,
//! 410): they act with this account in voice on their own, each off unless
//! turned on, which may get it banned. Ask Me To Mute mutes this account
//! when a server mutes it, and undoes the server mute where it may; Auto
//! Disconnect leaves as someone chosen joins; Auto Mute mutes after a
//! silence, or as someone outside its friends joins; Exit Sounds plays a
//! soundboard sound before leaving; Follow Majority moves where most of
//! the channel went; Status While Active wears a status while in voice.
//! Follow Me moves the people chosen along into each voice channel this
//! account joins, where it may move members; Anchor takes this account
//! back to the voice channel of the person chosen whenever it's elsewhere.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// How long Exit Sounds lets its sound play before leaving, in ms.
pub const EXIT_WAIT_MS: u64 = 1_500;
/// Follow Majority waits this long after a move before another, in ms, so
/// people coming and going don't bounce it between channels.
const MOVE_GAP_MS: u64 = 10_000;
/// Anchor waits this long after going to its person's channel before going
/// again, in ms, while the join is still on its way.
pub const ANCHOR_GAP_MS: u64 = 3_000;

/// The least between two looks at the voice automations' timers, in ms.
pub const LOOK_MS: u64 = 500;

/// What the voice automations are set to; each off, empty or none unless
/// turned on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceAutomations {
    /// Ask Me To Mute: a server mute mutes this account itself, and is
    /// undone where it may mute members.
    pub ask_to_mute: bool,
    /// Auto Disconnect: the people, by Discord user id, whose arrival in
    /// the voice channel this account is in makes it leave.
    pub leave_for: Vec<String>,
    /// Auto Mute: minutes without speaking before muting, 0 for never.
    pub mute_after: u64,
    /// Auto Mute: someone outside this account's friends joining mutes it.
    pub mute_for_strangers: bool,
    /// Exit Sounds: the soundboard sound played on leaving, by its id or
    /// its name.
    pub exit_sound: Option<String>,
    /// Follow Majority: moves to the voice channel most of the channel
    /// went to.
    pub follow_majority: bool,
    /// Status While Active: the status worn while in voice: dnd, idle or
    /// invisible.
    pub status_in_voice: Option<String>,
    /// Follow Me: the people, by Discord user id, moved along into each
    /// voice channel this account joins, where it may move members.
    pub follow_me: Vec<String>,
    /// Anchor: the person, by Discord user id, whose voice channel this
    /// account goes back to whenever it's in another one.
    pub anchor: Option<String>,
}

impl VoiceAutomations {
    /// Whether any is on.
    pub fn any(&self) -> bool {
        *self != Self::default()
    }
}

static CONFIG: RwLock<VoiceAutomations> = RwLock::new(VoiceAutomations {
    ask_to_mute: false,
    leave_for: Vec::new(),
    mute_after: 0,
    mute_for_strangers: false,
    exit_sound: None,
    follow_majority: false,
    status_in_voice: None,
    follow_me: Vec::new(),
    anchor: None,
});
/// Exit Sounds played its sound and waits to leave.
static LEAVING: AtomicBool = AtomicBool::new(false);

/// Sets the voice automations, as the window's Plugins have them.
pub fn set_voice_automations(config: VoiceAutomations) {
    *CONFIG
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = config;
}

/// The voice automations as set.
pub fn voice_automations() -> VoiceAutomations {
    CONFIG
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Exit Sounds waits to leave, once [`Application::voice_due`] comes.
pub fn leaving_soon() -> bool {
    LEAVING.load(Ordering::Relaxed)
}

/// What the voice automations remember between looks.
#[derive(Debug, Default)]
pub(super) struct VoiceAutoState {
    /// The voice channel this account was last seen in.
    room: Option<String>,
    /// The others last seen in it, by Discord user id.
    seen: HashSet<String>,
    /// Follow Majority: those who were in the channel with this account,
    /// while they stay in voice in the same server.
    companions: HashSet<String>,
    /// When Follow Majority last moved, in ms.
    moved_at: u64,
    /// Whether a server mute was last seen on this account.
    server_muted: bool,
    /// When this account last spoke, or was muted, in ms, and whether it
    /// still was when last seen: the silence starts as that ends.
    spoke_at: u64,
    quiet: bool,
    /// When Exit Sounds played its sound, while leaving waits.
    leaving_since: Option<u64>,
    /// Status While Active: the status worn before, and the one it put on
    /// (the option may change, or go, before this account leaves), while
    /// it wears its own.
    status_before: Option<(String, String)>,
    /// Follow Me: those already moved along, or looked for, in this
    /// channel; someone added to the list is looked for once.
    followed: HashSet<String>,
    /// When Anchor last went to its person's channel, in ms.
    anchored_at: Option<u64>,
    /// When the timers were last looked at, in ms, how often, and how the
    /// automations and Auto Unmute were set then.
    looked_at: u64,
    looks: u64,
    looked: Option<(VoiceAutomations, bool)>,
}

impl Application {
    /// Looks at voice as the lists and the call now show it, as the voice
    /// automations are set.
    pub(super) fn voice_automations(&mut self) -> Vec<Effect> {
        let config = voice_automations();
        if !config.any() && self.voice_auto.status_before.is_none() {
            self.voice_auto.room = None;
            self.voice_auto.quiet = false;
            return vec![];
        }
        self.run_voice_automations(&config, crate::clock::now_ms())
    }

    pub(super) fn run_voice_automations(
        &mut self,
        config: &VoiceAutomations,
        now: u64,
    ) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        self.note_speech(now);
        // Those last seen in the channel stand until Discord says who is in
        // it: they'd all pass for just arrived. A call joined since has its
        // own, there first.
        if self.voice_unknown() {
            if !self.state.voice.active() {
                self.voice_auto.room = None;
            }
            return vec![];
        }
        let Some(me) = self.state.discord_user.clone() else {
            return vec![];
        };
        let here = self
            .state
            .voice
            .room
            .clone()
            .filter(|_| self.state.voice.active())
            .filter(|room| Network::of(room) == Network::Discord);
        let mut effects: Vec<Effect> = self
            .status_in_voice(config, here.is_some())
            .into_iter()
            .collect();
        let Some(room) = here else {
            self.voice_auto.room = None;
            self.voice_auto.seen.clear();
            self.voice_auto.companions.clear();
            self.voice_auto.server_muted = false;
            return effects;
        };
        let people: Vec<chat::VoicePerson> = self
            .state
            .rooms
            .iter()
            .find(|known| known.id == room)
            .map(|known| known.people.clone())
            .unwrap_or_default();
        let others: HashSet<String> = people
            .iter()
            .map(|person| super::rooms::network_id(&person.id).to_owned())
            .filter(|id| *id != me)
            .collect();
        // A new channel: those in it already were there first.
        if self.voice_auto.room.as_ref() != Some(&room) {
            self.voice_auto.room = Some(room.clone());
            self.voice_auto.seen.clone_from(&others);
            self.voice_auto.companions.clone_from(&others);
            self.voice_auto.spoke_at = now;
            self.voice_auto.server_muted = false;
            self.voice_auto.followed.clear();
        }
        // Follow Me, before anything that may leave.
        effects.extend(self.follow_me(&room, &config.follow_me));
        let arrived: Vec<String> = others
            .iter()
            .filter(|id| !self.voice_auto.seen.contains(*id))
            .cloned()
            .collect();
        self.voice_auto.seen.clone_from(&others);
        // Ask Me To Mute.
        let mine = people
            .iter()
            .find(|person| super::rooms::network_id(&person.id) == me);
        let server_muted = mine.is_some_and(|person| person.server_muted)
            || self
                .state
                .voice
                .participants
                .iter()
                .any(|person| person.local && person.server_muted);
        let newly_muted = server_muted && !self.voice_auto.server_muted;
        self.voice_auto.server_muted = server_muted;
        if config.ask_to_mute && newly_muted {
            tracing::info!("Ask Me To Mute: muting this account, as a server muted it");
            if !self.state.voice.muted {
                effects.extend(self.voice_command(voice::Command::Mute(true)));
            }
            if let Some(person) = mine
                && self.may(&room, chat::Permission::MuteMembers)
            {
                let user = person.id.clone();
                effects.extend(self.change_member(
                    room.clone(),
                    user,
                    chat::MemberChange::ServerMute(false),
                ));
            }
        }
        // Auto Disconnect.
        if arrived
            .iter()
            .any(|id| config.leave_for.iter().any(|chosen| chosen == id))
        {
            tracing::info!("Auto Disconnect: leaving, as someone chosen joined");
            effects.extend(self.leave_call_by_itself());
            return effects;
        }
        // Auto Mute, for someone outside this account's friends.
        if config.mute_for_strangers
            && !self.state.voice.muted
            && arrived
                .iter()
                .any(|id| !self.state.friends.iter().any(|friend| friend.id == *id))
        {
            tracing::info!("Auto Mute: muting, as someone outside the friends joined");
            effects.extend(self.voice_command(voice::Command::Mute(true)));
        }
        if config.follow_majority {
            effects.extend(self.follow_majority(&room, &others, now));
        }
        if let Some(anchor) = &config.anchor {
            effects.extend(self.anchor(&room, anchor, now));
        }
        effects
    }

    /// Whether this account is muted or speaks, for Auto Mute.
    fn muted_or_speaking(&self) -> bool {
        let voice = &self.state.voice;
        voice.muted
            || voice
                .participants
                .iter()
                .any(|person| person.local && person.speaking.now())
    }

    /// When this account last spoke or was muted, in Unix ms: as it was seen
    /// ([`Self::note_speech`]), or as its light says of the words since,
    /// which nothing else tells.
    fn quiet_since(&self) -> u64 {
        let said = self
            .state
            .voice
            .participants
            .iter()
            .find(|person| person.local)
            .map_or(0, |person| person.speaking.ended());
        self.voice_auto.spoke_at.max(said)
    }

    /// Notes whether this account speaks, as each change of the call and
    /// each look finds it.
    fn note_speech(&mut self, now: u64) {
        let quiet = !self.muted_or_speaking();
        if !quiet || !self.voice_auto.quiet {
            self.voice_auto.spoke_at = now;
        }
        self.voice_auto.quiet = quiet;
    }

    /// The voice channel of a Discord server, or of any for none, someone
    /// is in, as the channel lists show it.
    fn voice_room_of(&self, user: &str, guild: Option<&str>) -> Option<String> {
        self.state
            .rooms
            .iter()
            .filter(|known| known.voice && known.network == Network::Discord)
            .filter(|known| {
                guild.is_none_or(|guild| {
                    crate::discord::parse_room(&known.id).is_some_and(|(server, _)| server == guild)
                })
            })
            .find(|known| {
                known
                    .people
                    .iter()
                    .any(|person| super::rooms::network_id(&person.id) == user)
            })
            .map(|known| known.id.clone())
    }

    /// Follow Me: each person chosen, in another voice channel of this
    /// one's server, is moved here once, as this account joins or as
    /// they're chosen; a move it may not make isn't asked for.
    fn follow_me(&mut self, room: &str, people: &[String]) -> Vec<Effect> {
        self.voice_auto
            .followed
            .retain(|id| people.iter().any(|chosen| chosen == id));
        let Some((guild, _)) = crate::discord::parse_room(room) else {
            return vec![];
        };
        let guild = guild.to_owned();
        let mut effects = Vec::new();
        for user in people {
            if !self.voice_auto.followed.insert(user.clone()) {
                continue;
            }
            let Some(there) = self
                .voice_room_of(user, Some(&guild))
                .filter(|there| there != room)
            else {
                continue;
            };
            tracing::info!("Follow Me: moving someone along into this account's channel");
            effects.extend(self.change_member(
                there,
                user.clone(),
                chat::MemberChange::Move(Some(room.to_owned())),
            ));
        }
        // Along with any being moved by hand.
        self.pace(effects)
    }

    /// Anchor: while its person is in another voice channel this account
    /// may join, it goes there, at most once every [`ANCHOR_GAP_MS`].
    fn anchor(&mut self, room: &str, anchor: &str, now: u64) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        let Some(there) = self
            .voice_room_of(anchor, None)
            .filter(|there| there != room)
        else {
            return vec![];
        };
        if self
            .voice_auto
            .anchored_at
            .is_some_and(|at| now.saturating_sub(at) < ANCHOR_GAP_MS)
            || !self.state.can_join_voice(&there)
            || self.state.voice_full(&there)
        {
            return vec![];
        }
        self.voice_auto.anchored_at = Some(now);
        tracing::info!("Anchor: going back to the anchored person's channel");
        let mut effects = self.voice_command_quietly(voice::Command::Leave);
        effects.extend(self.voice_command(voice::Command::Join(there)));
        effects
    }

    /// Follow Majority: those who were here with this account, and are
    /// still in voice in the server, mostly in another channel: it goes
    /// there too.
    fn follow_majority(&mut self, room: &str, others: &HashSet<String>, now: u64) -> Vec<Effect> {
        let Some((guild, _)) = crate::discord::parse_room(room) else {
            return vec![];
        };
        let mut where_now: HashMap<String, String> = HashMap::new();
        for known in self.state.rooms.iter().filter(|known| {
            known.voice
                && known.network == Network::Discord
                && crate::discord::parse_room(&known.id).is_some_and(|(server, _)| server == guild)
        }) {
            for person in &known.people {
                where_now.insert(
                    super::rooms::network_id(&person.id).to_owned(),
                    known.id.clone(),
                );
            }
        }
        let companions = &mut self.voice_auto.companions;
        companions.retain(|id| where_now.contains_key(id));
        companions.extend(others.iter().cloned());
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for id in companions.iter() {
            if let Some(there) = where_now.get(id).filter(|there| *there != room) {
                *counts.entry(there.as_str()).or_default() += 1;
            }
        }
        let total = companions.len();
        let Some((target, count)) = counts
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
        else {
            return vec![];
        };
        let target = target.to_owned();
        if total < 2
            || count * 2 <= total
            || now.saturating_sub(self.voice_auto.moved_at) < MOVE_GAP_MS
            || !self.state.can_join_voice(&target)
            || self.state.voice_full(&target)
        {
            return vec![];
        }
        self.voice_auto.moved_at = now;
        tracing::info!("Follow Majority: moving where most of the channel went");
        let mut effects = self.voice_command_quietly(voice::Command::Leave);
        effects.extend(self.voice_command(voice::Command::Join(target)));
        effects
    }

    /// Status While Active: its status as this account joins voice, and the
    /// one before back as it leaves, unless changed by hand meanwhile.
    fn status_in_voice(&mut self, config: &VoiceAutomations, in_voice: bool) -> Option<Effect> {
        if !self.state.discord_online {
            return None;
        }
        let presence = self.state.discord_presence.clone()?;
        let set = |status: &str| {
            Effect::Backend(Command::Discord(DiscordCommand::SetStatus(
                status.to_owned(),
                None,
            )))
        };
        match (self.voice_auto.status_before.take(), in_voice) {
            (None, true) => {
                let chosen = config.status_in_voice.as_deref()?;
                if presence == chosen || presence == "invisible" {
                    return None;
                }
                self.voice_auto.status_before = Some((presence, chosen.to_owned()));
                tracing::info!("Status While Active: wearing its status in voice");
                Some(set(chosen))
            }
            (Some((before, worn)), false) => (worn == presence).then(|| set(&before)),
            (before, _) => {
                self.voice_auto.status_before = before;
                None
            }
        }
    }

    /// Exit Sounds: leaving a Discord call plays its sound first, and leaves
    /// after [`EXIT_WAIT_MS`], as [`Self::voice_due`] says; none when it
    /// doesn't, and the leave goes now.
    pub(super) fn exit_sound(&mut self) -> Option<Vec<Effect>> {
        let sound = voice_automations().exit_sound?;
        self.play_exit_sound(sound, crate::clock::now_ms())
    }

    pub(super) fn play_exit_sound(&mut self, sound: String, now: u64) -> Option<Vec<Effect>> {
        let voice = &self.state.voice;
        let wanted = voice::search_fold(sound.trim());
        let sound = voice
            .soundboard
            .iter()
            .flat_map(|groups| groups.iter())
            .flat_map(|group| group.sounds.iter())
            .find(|choice| choice.id == sound.trim() || voice::search_fold(&choice.name) == wanted)?
            .id
            .clone();
        if self.state.preview
            || self.voice_auto.leaving_since.is_some()
            || voice.phase != Phase::Connected
            || voice.deafened
            || voice
                .room
                .as_deref()
                .is_none_or(|room| Network::of(room) != Network::Discord)
            || voice
                .participants
                .iter()
                .any(|person| person.local && person.server_muted)
        {
            return None;
        }
        tracing::info!("Exit Sounds: playing its sound before leaving");
        self.voice_auto.leaving_since = Some(now);
        LEAVING.store(true, Ordering::Relaxed);
        Some(vec![Effect::Backend(Command::Voice(
            voice::Command::Soundboard(sound),
        ))])
    }

    /// The call is left now: Exit Sounds' own leave is no longer due.
    /// Returns whether one was.
    pub(super) fn forget_exit_leave(&mut self) -> bool {
        let due = self.voice_auto.leaving_since.take().is_some();
        if due {
            LEAVING.store(false, Ordering::Relaxed);
        }
        due
    }

    /// When the voice automations' timers are next to be looked at with
    /// [`Action::VoiceAutomationsTick`], in Unix ms, and how many looks
    /// there were, so the same moment asked for after a look is another
    /// one. None while nothing waits: what the call and the lists say comes
    /// by itself.
    pub fn voice_due(&self) -> Option<(u64, u64)> {
        self.voice_due_with(&voice_automations())
    }

    fn voice_due_with(&self, config: &VoiceAutomations) -> Option<(u64, u64)> {
        let auto = &self.voice_auto;
        let voice = &self.state.voice;
        let mut times = Vec::new();
        if let Some(since) = auto.leaving_since {
            times.push(since.saturating_add(EXIT_WAIT_MS));
        }
        if self.state.rejoining.is_some() && !voice.active() {
            times.push(self.rejoined_at.saturating_add(calls::RETRY_MS));
        }
        if voice.active() {
            let unmute = self.state.auto_unmute;
            let same = auto
                .looked
                .as_ref()
                .is_some_and(|(looked, unmuted)| looked == config && *unmuted == unmute);
            // Set otherwise since: what's set may have to act at once.
            if (config.any() || unmute) && !same {
                times.push(0);
            }
            if unmute
                && self
                    .unmute_seen
                    .as_ref()
                    .is_some_and(|(_, muted, deafened)| *muted || *deafened)
            {
                let tried = self.unmuted_at.max(auto.looked_at);
                times.push(tried.saturating_add(calls::RETRY_MS + LOOK_MS));
            }
            if config.anchor.is_some()
                && let Some(at) = auto.anchored_at
                && auto.looked_at < at.saturating_add(ANCHOR_GAP_MS)
            {
                times.push(at.saturating_add(ANCHOR_GAP_MS + LOOK_MS));
            }
            if config.mute_after > 0 && voice.phase == Phase::Connected && !voice.muted {
                // Nothing says when they stop: while they speak, it's looked
                // at again a silence later.
                let from = if self.muted_or_speaking() {
                    auto.looked_at
                } else {
                    self.quiet_since()
                };
                times.push(from.saturating_add(config.mute_after.saturating_mul(60_000)));
            }
        }
        let first = times.into_iter().min()?;
        Some((
            first.max(auto.looked_at.saturating_add(LOOK_MS)),
            auto.looks,
        ))
    }

    /// A look at the timers, as [`Self::voice_due`] comes: Exit Sounds'
    /// leave, once its sound played, and Auto Mute's after a silence.
    pub(super) fn voice_automations_tick(&mut self) -> Vec<Effect> {
        let config = voice_automations();
        let now = crate::clock::now_ms();
        // Anti-Disconnect's and Auto Unmute's second tries.
        let mut effects = self.voice_retries(now);
        effects.extend(self.tick_voice_automations(&config, now));
        effects
    }

    pub(super) fn tick_voice_automations(
        &mut self,
        config: &VoiceAutomations,
        now: u64,
    ) -> Vec<Effect> {
        self.voice_auto.looked_at = now;
        self.voice_auto.looks += 1;
        self.voice_auto.looked = Some((config.clone(), self.state.auto_unmute));
        self.note_speech(now);
        if let Some(since) = self.voice_auto.leaving_since {
            if !self.state.voice.active() {
                self.voice_auto.leaving_since = None;
                LEAVING.store(false, Ordering::Relaxed);
            } else if now.saturating_sub(since) >= EXIT_WAIT_MS {
                self.voice_auto.leaving_since = None;
                LEAVING.store(false, Ordering::Relaxed);
                return self.voice_command_quietly(voice::Command::Leave);
            }
            return vec![];
        }
        // Anchor, between the lists' changes too.
        if let Some(anchor) = &config.anchor
            && self.state.voice.active()
            && let Some(room) = self.state.voice.room.clone()
            && Network::of(&room) == Network::Discord
        {
            let effects = self.anchor(&room, anchor, now);
            if !effects.is_empty() {
                return effects;
            }
        }
        if config.mute_after == 0
            || self.state.voice.phase != Phase::Connected
            || self.muted_or_speaking()
        {
            return vec![];
        }
        if now.saturating_sub(self.quiet_since()) < config.mute_after.saturating_mul(60_000) {
            return vec![];
        }
        self.voice_auto.spoke_at = now;
        tracing::info!("Auto Mute: muting after a silence");
        self.voice_command(voice::Command::Mute(true))
    }
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use super::super::preview::preview_room;
    use super::*;

    const ROOM: &str = "discord:g1:v1";
    const OTHER: &str = "discord:g1:v2";

    fn person(id: &str) -> chat::VoicePerson {
        chat::VoicePerson {
            id: id.into(),
            name: id.into(),
            ..Default::default()
        }
    }

    /// An account in the voice channel `ROOM`, with `v2` beside it.
    fn in_voice() -> Application {
        let mut app = Application::default();
        app.state.discord_user = Some("me".into());
        app.state.discord_online = true;
        for (id, name) in [(ROOM, "One"), (OTHER, "Two")] {
            app.state.rooms.push(Arc::new(ChatRoom {
                id: id.into(),
                network: Network::Discord,
                voice: true,
                ..preview_room(id, name, false, 3)
            }));
        }
        app.state.voice = voice::State {
            phase: Phase::Connected,
            room: Some(ROOM.into()),
            muted: false,
            ..Default::default()
        };
        app
    }

    fn put(app: &mut Application, room: &str, people: &[&str]) {
        let known = app
            .state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|known| known.id == room)
            .unwrap();
        known.people = people.iter().map(|id| person(id)).collect();
    }

    fn voice_commands(effects: &[Effect]) -> Vec<&voice::Command> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Voice(command)) => Some(command),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn nothing_happens_while_off() {
        let mut app = in_voice();
        let config = VoiceAutomations::default();
        put(&mut app, ROOM, &["me"]);
        app.run_voice_automations(&config, 0);
        put(&mut app, ROOM, &["me", "bad"]);
        assert!(app.run_voice_automations(&config, 1).is_empty());
        assert!(app.tick_voice_automations(&config, 99_999_999).is_empty());
        assert!(!config.any());
    }

    #[test]
    fn auto_disconnect_leaves_as_someone_chosen_joins() {
        let mut app = in_voice();
        let config = VoiceAutomations {
            leave_for: vec!["bad".into()],
            ..Default::default()
        };
        // There first: it stays.
        put(&mut app, ROOM, &["me", "bad"]);
        assert!(app.run_voice_automations(&config, 0).is_empty());
        put(&mut app, ROOM, &["me"]);
        app.run_voice_automations(&config, 1);
        put(&mut app, ROOM, &["me", "bad"]);
        let effects = app.run_voice_automations(&config, 2);
        assert!(matches!(
            voice_commands(&effects)[..],
            [voice::Command::Leave]
        ));
    }

    #[test]
    fn auto_mute_mutes_for_strangers_not_friends() {
        let mut app = in_voice();
        app.state.friends.push(chat::Friend {
            id: "pal".into(),
            name: "Pal".into(),
            nickname: None,
            avatar: None,
            decoration: None,
            presence: None,
            activity: None,
            activities: Default::default(),
            since: None,
        });
        let config = VoiceAutomations {
            mute_for_strangers: true,
            ..Default::default()
        };
        put(&mut app, ROOM, &["me"]);
        app.run_voice_automations(&config, 0);
        put(&mut app, ROOM, &["me", "pal"]);
        assert!(app.run_voice_automations(&config, 1).is_empty());
        put(&mut app, ROOM, &["me", "pal", "who"]);
        let effects = app.run_voice_automations(&config, 2);
        assert!(matches!(
            voice_commands(&effects)[..],
            [voice::Command::Mute(true)]
        ));
    }

    #[test]
    fn a_reconnection_passes_nobody_for_just_arrived() {
        let mut app = in_voice();
        let config = VoiceAutomations {
            mute_for_strangers: true,
            ..Default::default()
        };
        let known = |app: &mut Application, known: bool| {
            app.discord = Some(Arc::new(backcord_discord::service::Snapshot {
                voice_unknown: !known,
                ..Default::default()
            }));
        };
        known(&mut app, true);
        put(&mut app, ROOM, &["me", "who"]);
        assert!(app.run_voice_automations(&config, 0).is_empty());
        known(&mut app, false);
        put(&mut app, ROOM, &[]);
        assert!(app.run_voice_automations(&config, 1).is_empty());
        known(&mut app, true);
        put(&mut app, ROOM, &["me", "who"]);
        assert!(app.run_voice_automations(&config, 2).is_empty());
        // Someone who came meanwhile did arrive.
        known(&mut app, false);
        put(&mut app, ROOM, &[]);
        assert!(app.run_voice_automations(&config, 3).is_empty());
        known(&mut app, true);
        put(&mut app, ROOM, &["me", "who", "new"]);
        let effects = app.run_voice_automations(&config, 4);
        assert!(matches!(
            voice_commands(&effects)[..],
            [voice::Command::Mute(true)]
        ));
    }

    #[test]
    fn auto_mute_mutes_after_a_silence() {
        let mut app = in_voice();
        let config = VoiceAutomations {
            mute_after: 2,
            ..Default::default()
        };
        put(&mut app, ROOM, &["me"]);
        app.run_voice_automations(&config, 0);
        assert!(app.tick_voice_automations(&config, 60_000).is_empty());
        let effects = app.tick_voice_automations(&config, 120_000);
        assert!(matches!(
            voice_commands(&effects)[..],
            [voice::Command::Mute(true)]
        ));
    }

    /// The window looked twice a second for the whole call.
    #[test]
    fn the_timers_say_when_they_are_due_and_nothing_else_is_looked_at() {
        let mut app = in_voice();
        put(&mut app, ROOM, &["me"]);
        let off = VoiceAutomations::default();
        assert_eq!(app.voice_due_with(&off), None);

        // Set just now: one look, then nothing for what the lists tell.
        let told = VoiceAutomations {
            follow_majority: true,
            ..Default::default()
        };
        app.run_voice_automations(&told, 1_000);
        assert_eq!(app.voice_due_with(&told), Some((LOOK_MS, 0)));
        app.tick_voice_automations(&told, 1_000);
        assert_eq!(app.voice_due_with(&told), None);

        // Auto Mute: at the silence's end; while speaking, another later.
        let config = VoiceAutomations {
            mute_after: 2,
            ..Default::default()
        };
        app.tick_voice_automations(&config, 10_000);
        assert_eq!(app.voice_due_with(&config), Some((121_000, 2)));
        app.state.voice.participants = vec![voice::Participant {
            id: "me".into(),
            user: "me".into(),
            person: "me".into(),
            local: true,
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            speaking: true.into(),
            connected: true,
            problem: None,
            streaming: false,
            video: None,
            avatar: None,
            decoration: None,
            audience: false,
            requested_to_speak: None,
        }];
        app.run_voice_automations(&config, 60_000);
        assert_eq!(app.voice_due_with(&config), Some((130_000, 2)));
        // A long word, of which nothing says more until it ends.
        app.state.voice.participants[0].speaking = false.into();
        app.run_voice_automations(&config, 200_000);
        assert_eq!(app.voice_due_with(&config), Some((320_000, 2)));
        assert!(app.tick_voice_automations(&config, 319_999).is_empty());
        // A look that did nothing is followed by another, never at once.
        assert_eq!(app.voice_due_with(&config), Some((320_499, 3)));
        assert!(!app.tick_voice_automations(&config, 320_499).is_empty());

        // Exit Sounds and Anti-Disconnect.
        app.voice_auto.leaving_since = Some(400_000);
        assert_eq!(
            app.voice_due_with(&config).map(|(at, _)| at),
            Some(400_000 + EXIT_WAIT_MS)
        );
        app.voice_auto.leaving_since = None;
        app.state.voice = voice::State::default();
        assert_eq!(app.voice_due_with(&config), None, "out of voice");
        app.state.rejoining = Some(ROOM.into());
        app.rejoined_at = 500_000;
        assert_eq!(
            app.voice_due_with(&config).map(|(at, _)| at),
            Some(500_000 + calls::RETRY_MS)
        );
    }

    /// Words said between two looks, of which nothing told, put the mute
    /// off: only the light knows of them.
    #[test]
    fn words_nothing_told_of_put_auto_mute_off() {
        let mut app = in_voice();
        put(&mut app, ROOM, &["me"]);
        let config = VoiceAutomations {
            mute_after: 2,
            ..Default::default()
        };
        let light = voice::Light::default();
        app.state.voice.participants = vec![voice::Participant {
            id: "me".into(),
            user: "me".into(),
            person: "me".into(),
            local: true,
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            speaking: light.clone(),
            connected: true,
            problem: None,
            streaming: false,
            video: None,
            avatar: None,
            decoration: None,
            audience: false,
            requested_to_speak: None,
        }];
        let start = crate::clock::now_ms();
        app.tick_voice_automations(&config, start - 120_000);
        voice::turn([(&light, true)]);
        voice::turn([(&light, false)]);
        assert!(app.tick_voice_automations(&config, start).is_empty());
        let (due, _) = app.voice_due_with(&config).expect("a silence goes on");
        assert!(due >= start + 120_000, "from the last word");
        assert!(!app.tick_voice_automations(&config, due).is_empty());
    }

    #[test]
    fn ask_me_to_mute_mutes_once_as_a_server_mutes() {
        let mut app = in_voice();
        let config = VoiceAutomations {
            ask_to_mute: true,
            ..Default::default()
        };
        put(&mut app, ROOM, &["me"]);
        assert!(app.run_voice_automations(&config, 0).is_empty());
        let known = app
            .state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|known| known.id == ROOM)
            .unwrap();
        known.people[0].server_muted = true;
        let effects = app.run_voice_automations(&config, 1);
        assert!(matches!(
            voice_commands(&effects)[..],
            [voice::Command::Mute(true)]
        ));
        assert!(app.run_voice_automations(&config, 2).is_empty(), "once");
    }

    #[test]
    fn follow_majority_moves_where_most_went() {
        let mut app = in_voice();
        let config = VoiceAutomations {
            follow_majority: true,
            ..Default::default()
        };
        put(&mut app, ROOM, &["me", "a", "b", "c"]);
        assert!(app.run_voice_automations(&config, 0).is_empty());
        // One by one they go: one of three is no majority.
        put(&mut app, ROOM, &["me", "b", "c"]);
        put(&mut app, OTHER, &["a"]);
        assert!(app.run_voice_automations(&config, 20_000).is_empty());
        put(&mut app, ROOM, &["me", "c"]);
        put(&mut app, OTHER, &["a", "b"]);
        let effects = app.run_voice_automations(&config, 30_000);
        let commands = voice_commands(&effects);
        assert!(
            matches!(&commands[..], [voice::Command::Leave, voice::Command::Join(room)] if room == OTHER),
            "it moves to the other channel"
        );
    }

    /// Alice, who may move members as Staff, in Den; Dave in the Lounge.
    fn alice_in_den(roles: &[&str]) -> Application {
        let mut app = super::super::member_server(roles);
        app.state.voice = voice::State {
            phase: Phase::Connected,
            room: Some("discord:10:13".into()),
            ..Default::default()
        };
        app
    }

    #[test]
    fn follow_me_moves_the_chosen_along_where_it_may() {
        let config = VoiceAutomations {
            follow_me: vec!["4".into()],
            ..Default::default()
        };
        assert!(config.any());
        let mut app = alice_in_den(&["30"]);
        let effects = app.run_voice_automations(&config, 0);
        assert!(
            matches!(
                &effects[..],
                [Effect::Backend(Command::Discord(DiscordCommand::Paced { steps, .. }))]
                    if matches!(
                        &steps[..],
                        [chat::PacedStep::Member {
                            user,
                            change: chat::MemberChange::Move(Some(to)),
                            ..
                        }] if user == "4" && to == "discord:10:13"
                    )
            ),
            "Dave is moved into Den"
        );
        assert!(
            app.run_voice_automations(&config, 1).is_empty(),
            "once in this channel"
        );
        // Taken off the list and chosen again, he's looked for again.
        app.run_voice_automations(&VoiceAutomations::default(), 2);
        assert_eq!(app.run_voice_automations(&config, 3).len(), 1);
        // Without Move Members, nothing is asked.
        let mut app = alice_in_den(&["20"]);
        assert!(app.run_voice_automations(&config, 0).is_empty());
    }

    #[test]
    fn anchor_goes_back_to_its_persons_channel() {
        let config = VoiceAutomations {
            anchor: Some("4".into()),
            ..Default::default()
        };
        let mut app = alice_in_den(&[]);
        let effects = app.run_voice_automations(&config, 0);
        assert!(
            matches!(
                &voice_commands(&effects)[..],
                [voice::Command::Leave, voice::Command::Join(room)] if room == "discord:10:12"
            ),
            "to the Lounge, where Dave is"
        );
        assert!(
            app.tick_voice_automations(&config, ANCHOR_GAP_MS - 1)
                .is_empty(),
            "not again while the join is on its way"
        );
        // Someone not in voice anchors nowhere.
        let config = VoiceAutomations {
            anchor: Some("3".into()),
            ..Default::default()
        };
        let mut app = alice_in_den(&[]);
        assert!(app.run_voice_automations(&config, 0).is_empty());
    }

    #[test]
    fn exit_sounds_play_then_leave() {
        let mut app = in_voice();
        assert!(
            app.play_exit_sound("Bye".into(), 0).is_none(),
            "no soundboard"
        );
        app.state.voice.soundboard = Some(Arc::from(vec![voice::SoundGroup {
            through_mic: Vec::new(),
            name: "Ours".into(),
            server: None,
            sounds: vec![voice::SoundChoice {
                id: "42".into(),
                name: "Bye Bye".into(),
                emoji: String::new(),
                picture: None,
                favorite: false,
                guild: None,
                volume: 100,
                added_by: None,
            }],
        }]));
        assert!(app.play_exit_sound("nope".into(), 0).is_none(), "not there");
        let effects = app.play_exit_sound("bye bye".into(), 0).expect("it plays");
        assert!(
            matches!(&voice_commands(&effects)[..], [voice::Command::Soundboard(id)] if id == "42")
        );
        assert!(app.play_exit_sound("42".into(), 10).is_none(), "once");
        let config = VoiceAutomations::default();
        assert!(app.tick_voice_automations(&config, 1_000).is_empty());
        let effects = app.tick_voice_automations(&config, EXIT_WAIT_MS);
        assert!(matches!(
            voice_commands(&effects)[..],
            [voice::Command::Leave]
        ));
        assert!(!leaving_soon());
        // Moved to another call while it waits: that one isn't left.
        assert!(app.play_exit_sound("42".into(), 0).is_some());
        let _ = app.voice_command_quietly(voice::Command::Leave);
        assert!(!leaving_soon());
        assert!(app.tick_voice_automations(&config, EXIT_WAIT_MS).is_empty());
    }

    #[test]
    fn a_call_that_drops_while_its_exit_sound_plays_stays_left() {
        let mut app = in_voice();
        app.state.anti_disconnect = true;
        app.voice_was_connected = true;
        let dropped = || {
            Event::Voice(voice::State {
                error: Some("Discord voice disconnected. Join again to reconnect.".into()),
                ..Default::default()
            })
        };
        let joins = |effects: &[Effect]| {
            voice_commands(effects)
                .iter()
                .any(|command| matches!(command, voice::Command::Join(_)))
        };
        app.voice_auto.leaving_since = Some(0);
        let effects = app.apply(dropped());
        assert!(!joins(&effects), "leaving was asked for");
        assert!(app.state.rejoining.is_none());
        // Another call joined before the sound's time isn't left for it.
        app.state.voice = in_voice().state.voice;
        let config = VoiceAutomations::default();
        let effects = app.tick_voice_automations(&config, EXIT_WAIT_MS);
        assert!(voice_commands(&effects).is_empty());
        // Without a leave waiting, the call is joined again.
        app.voice_was_connected = true;
        assert!(joins(&app.apply(dropped())));
    }

    #[test]
    fn status_while_active_wears_its_status_and_gives_it_back() {
        let mut app = in_voice();
        app.state.discord_presence = Some("online".into());
        let config = VoiceAutomations {
            status_in_voice: Some("dnd".into()),
            ..Default::default()
        };
        let statuses = |effects: &[Effect]| -> Vec<String> {
            effects
                .iter()
                .filter_map(|effect| match effect {
                    Effect::Backend(Command::Discord(DiscordCommand::SetStatus(status, _))) => {
                        Some(status.clone())
                    }
                    _ => None,
                })
                .collect()
        };
        assert_eq!(statuses(&app.run_voice_automations(&config, 0)), ["dnd"]);
        app.state.discord_presence = Some("dnd".into());
        assert!(statuses(&app.run_voice_automations(&config, 1)).is_empty());
        app.state.voice = voice::State::default();
        assert_eq!(statuses(&app.run_voice_automations(&config, 2)), ["online"]);
        // Turned off in voice: the one it wore still goes back.
        app.state.discord_presence = Some("online".into());
        app.state.voice = in_voice().state.voice;
        assert_eq!(statuses(&app.run_voice_automations(&config, 3)), ["dnd"]);
        app.state.discord_presence = Some("dnd".into());
        app.state.voice = voice::State::default();
        let off = VoiceAutomations::default();
        assert_eq!(statuses(&app.run_voice_automations(&off, 4)), ["online"]);
    }
}
