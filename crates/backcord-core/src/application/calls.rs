//! Joining and switching calls, and answering them, and the sounds they make.

use super::*;
use crate::chat::MemberChange;
use crate::sounds::Sound;

/// Anti-Disconnect's join that failed, and Auto Unmute's server mute that
/// stayed, are tried again this often, in ms, for as long as it takes.
pub(super) const RETRY_MS: u64 = 3_000;

/// How long Anti-Disconnect waits for Discord's own connection to come back,
/// in ms: after that nobody expects to find themselves in a call again.
pub(super) const REJOIN_WAIT_MS: u64 = 10 * 60_000;

/// The sound a change in the call makes: this account joining or leaving it,
/// being moved or cut off, or, while it's there, someone else connecting or
/// going, this account's camera, or someone starting or stopping a stream.
/// People arriving together make one sound. Reconnecting makes none, and nor
/// do those a DM call is still ringing, until they answer.
pub(super) fn call_sounds(before: &voice::State, after: &voice::State) -> Vec<Effect> {
    let here = |state: &voice::State| matches!(state.phase, Phase::Connected | Phase::Reconnecting);
    let others = |state: &voice::State| -> HashSet<String> {
        state
            .participants
            .iter()
            .filter(|person| !person.local && person.connected)
            .map(|person| person.id.clone())
            .collect()
    };
    let sound = if after.phase == Phase::Connected && !here(before) {
        Some(Sound::Join)
    } else if after.phase == Phase::Connected && before.room != after.room {
        Some(Sound::Moved)
    } else if here(before) && !here(after) {
        // Why it ended is said as it does, unless this account left.
        let lost = after.error.is_some() && after.error != before.error;
        Some(if lost {
            Sound::Disconnected
        } else {
            Sound::Leave
        })
    } else if before.phase == Phase::Connected && after.phase == Phase::Connected {
        let (before, after) = (others(before), others(after));
        if !after.is_subset(&before) {
            Some(Sound::Join)
        } else if !before.is_subset(&after) {
            Some(Sound::Leave)
        } else {
            None
        }
    } else {
        None
    }
    .or_else(|| own_camera_sound(before, after))
    .or_else(|| stream_sound(before, after))
    .or_else(|| viewer_sound(before, after))
    .or_else(|| {
        crate::extras::camera_sounds()
            .then(|| camera_sound(before, after))
            .flatten()
    });
    let mut effects: Vec<Effect> = sound.map(Effect::Sound).into_iter().collect();
    if crate::extras::screen_share_alert() {
        effects.extend(
            screen_share_alerts(before, after)
                .into_iter()
                .map(Effect::Notify),
        );
    }
    effects
}

/// Whether this account is connected to the same call in `before` and
/// `after`, where those already in it changing is what the sounds and
/// alerts below follow.
fn same_call(before: &voice::State, after: &voice::State) -> bool {
    before.phase == Phase::Connected && after.phase == Phase::Connected && before.room == after.room
}

/// Voice Narrator: who arrived in the call and who went since `before`,
/// while this account stays in the same one.
pub(super) fn narration(before: &voice::State, after: &voice::State) -> Vec<String> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    /// When this account last got into a call or changed room: its list
    /// fills in over the next moments, which nobody joining is.
    static SETTLING: Mutex<Option<Instant>> = Mutex::new(None);
    const SETTLE: Duration = Duration::from_secs(3);
    let mut settling = SETTLING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !same_call(before, after) {
        *settling = Some(Instant::now());
        return vec![];
    }
    if settling.is_some_and(|since| since.elapsed() < SETTLE) {
        return vec![];
    }
    drop(settling);
    let names = |state: &voice::State| -> Vec<(String, String)> {
        state
            .participants
            .iter()
            .filter(|person| !person.local && person.connected)
            .map(|person| {
                // The nickname without its symbols; the username when no
                // letters are left of it.
                #[cfg(feature = "discord")]
                let username = backcord_discord::voice_names::username(&person.person);
                #[cfg(not(feature = "discord"))]
                let username: Option<String> = None;
                let said = crate::narrator::readable(&person.user)
                    .or_else(|| username.as_deref().and_then(crate::narrator::readable))
                    .or(username)
                    .unwrap_or_else(|| person.user.clone());
                (person.id.clone(), said)
            })
            .collect()
    };
    let (was, now) = (names(before), names(after));
    let joined: Vec<String> = now
        .iter()
        .filter(|(id, _)| !was.iter().any(|(old, _)| old == id))
        .map(|(_, name)| name.clone())
        .collect();
    let left: Vec<String> = was
        .iter()
        .filter(|(id, _)| !now.iter().any(|(new, _)| new == id))
        .map(|(_, name)| name.clone())
        .collect();
    // More than a few at once is the list loading again, not people.
    if joined.len() + left.len() > 3 {
        return vec![];
    }
    crate::narrator::sentences(&joined, &left)
}

/// Screen Share Alert: a notification for each other person in the call
/// who started sharing their screen since `before`.
fn screen_share_alerts(before: &voice::State, after: &voice::State) -> Vec<chat::Alert> {
    if !same_call(before, after) {
        return vec![];
    }
    let was = |id: &str| {
        before
            .participants
            .iter()
            .any(|person| person.id == id && person.streaming)
    };
    after
        .participants
        .iter()
        .filter(|person| !person.local && person.connected && person.streaming && !was(&person.id))
        .map(|person| chat::Alert {
            room: after.room.clone().unwrap_or_default(),
            title: person.user.clone(),
            body: format!("{} started sharing their screen.", person.user),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: None,
            english_body: true,
        })
        .collect()
}

/// Someone else already in the call going live, or ending their stream.
/// Those streaming as this account arrives, or as they arrive, make only the
/// sound of joining, and those leaving mid-stream the sound of leaving, which
/// come first.
fn stream_sound(before: &voice::State, after: &voice::State) -> Option<Sound> {
    if !same_call(before, after) {
        return None;
    }
    fn streaming(state: &voice::State) -> HashSet<&str> {
        state
            .participants
            .iter()
            .filter(|person| !person.local && person.connected && person.streaming)
            .map(|person| person.id.as_str())
            .collect()
    }
    let (before, after) = (streaming(before), streaming(after));
    if !after.is_subset(&before) {
        Some(Sound::StreamStart)
    } else if !before.is_subset(&after) {
        Some(Sound::StreamStop)
    } else {
        None
    }
}

/// This account's camera going on, or off, during the call.
fn own_camera_sound(before: &voice::State, after: &voice::State) -> Option<Sound> {
    let films = |state: &voice::State| state.camera_phase == voice::CameraPhase::On;
    match (films(before), films(after)) {
        _ if !same_call(before, after) => None,
        (false, true) => Some(Sound::CameraOn),
        (true, false) => Some(Sound::CameraOff),
        _ => None,
    }
}

/// Camera Sounds: someone else already in the call turning their camera on,
/// as a stream starting sounds, or off, as one stopping.
fn camera_sound(before: &voice::State, after: &voice::State) -> Option<Sound> {
    if !same_call(before, after) {
        return None;
    }
    fn filming(state: &voice::State) -> HashSet<&str> {
        state
            .participants
            .iter()
            .filter(|person| !person.local && person.connected && person.video.is_some())
            .map(|person| person.id.as_str())
            .collect()
    }
    let present = |state: &voice::State, id: &str| {
        state
            .participants
            .iter()
            .any(|person| person.id == id && !person.local && person.connected)
    };
    let (was, now) = (filming(before), filming(after));
    // Only those in the call before and after: arriving or going sounds
    // as that.
    if now.difference(&was).any(|id| present(before, id)) {
        Some(Sound::StreamStart)
    } else if was.difference(&now).any(|id| present(after, id)) {
        Some(Sound::StreamStop)
    } else {
        None
    }
}

/// Someone else starting or stopping watching this account's stream, or the
/// one it watches, while that stream goes on.
fn viewer_sound(before: &voice::State, after: &voice::State) -> Option<Sound> {
    let me = after
        .participants
        .iter()
        .find(|person| person.local)
        .map(|person| person.id.as_str());
    // Each viewer by the stream they watch: this account's, as none, or the
    // streamer's id.
    let viewers = |state: &voice::State| -> HashSet<(Option<String>, String)> {
        let mine = state
            .sharing
            .iter()
            .flat_map(|sharing| sharing.viewers.iter().map(|viewer| (None, viewer)));
        let watched = state.watching.iter().flat_map(|watching| {
            watching
                .viewers
                .iter()
                .map(|viewer| (Some(watching.user.clone()), viewer))
        });
        mine.chain(watched)
            .filter(|(_, viewer)| Some(viewer.as_str()) != me)
            .map(|(stream, viewer)| (stream, viewer.clone()))
            .collect()
    };
    let streams = |state: &voice::State| -> HashSet<Option<String>> {
        let mine = state.sharing.as_ref().map(|_| None);
        let watched = state
            .watching
            .iter()
            .map(|watching| Some(watching.user.clone()));
        mine.into_iter().chain(watched).collect()
    };
    let lasting = streams(before);
    let lasting: HashSet<_> = lasting.intersection(&streams(after)).cloned().collect();
    let (before, after) = (viewers(before), viewers(after));
    let changed = |from: &HashSet<(Option<String>, String)>, to: &HashSet<_>| {
        from.difference(to)
            .any(|(stream, _)| lasting.contains(stream))
    };
    if changed(&after, &before) {
        Some(Sound::ViewerJoin)
    } else if changed(&before, &after) {
        Some(Sound::ViewerLeave)
    } else {
        None
    }
}

/// What a join refused for a full channel says.
pub const FULL_VOICE_NOTICE: &str = "This voice channel is full.";

/// A spot waited for in a full Discord voice channel: once one frees up,
/// a notification tells of it, and the channel is joined when `join`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotWait {
    pub room: String,
    pub join: bool,
}

impl Application {
    /// Wait for a spot, from a full voice channel's menu or the notice a
    /// join refused for it raised; none stops waiting. A new wait takes
    /// the place of the one before.
    pub(super) fn wait_for_spot(&mut self, wait: Option<SpotWait>) -> Vec<Effect> {
        let Some(wait) = wait else {
            self.state.spot_wait = None;
            return vec![];
        };
        let choice = if wait.join {
            MenuChoice::JoinWhenFree
        } else {
            MenuChoice::NotifyWhenFree
        };
        if !self.state.menu_choices(&wait.room).contains(&choice) {
            return vec![];
        }
        if self.state.full_voice.as_ref() == Some(&wait.room) {
            self.state.full_voice = None;
            self.state.notice = None;
        }
        tracing::info!(
            join = wait.join,
            "Waiting for a spot in a full voice channel"
        );
        self.state.spot_wait = Some(wait);
        vec![]
    }

    /// Whether Discord has yet to say who is in voice, as while its
    /// connection comes back: someone the lists miss hasn't left.
    pub(super) fn voice_unknown(&self) -> bool {
        #[cfg(feature = "discord")]
        {
            self.discord
                .as_ref()
                .is_some_and(|snapshot| snapshot.voice_unknown)
        }
        #[cfg(not(feature = "discord"))]
        {
            false
        }
    }

    /// The spot waited for: once its channel has room, a notification with
    /// its sound tells of it, and the channel is joined if asked. Waiting
    /// stops then, or as the channel goes, or as this account joins it
    /// some other way; a join waits while another is under way.
    pub(super) fn watch_spot(&mut self) -> Vec<Effect> {
        let Some(wait) = &self.state.spot_wait else {
            return vec![];
        };
        let state = &self.state;
        let here = state.voice.active() && state.voice.room.as_ref() == Some(&wait.room);
        let Some(room) = state
            .rooms
            .iter()
            .find(|room| room.id == wait.room && room.voice)
            .filter(|_| !here)
        else {
            self.state.spot_wait = None;
            return vec![];
        };
        if self.voice_unknown() || state.voice_full(&room.id) || (wait.join && state.voice_busy()) {
            return vec![];
        }
        let alert = Effect::Notify(chat::Alert {
            room: room.id.clone(),
            title: "A spot opened up".into(),
            body: room.name.clone(),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: Some(chat::OwnNotice::Spot),
            english_body: false,
        });
        let Some(wait) = self.state.spot_wait.take() else {
            return vec![];
        };
        tracing::info!("A spot opened up in the voice channel waited on");
        let mut effects = vec![alert];
        if wait.join {
            effects.extend(self.request_join_voice(wait.room));
        }
        effects
    }

    pub(super) fn request_join_voice(&mut self, id: String) -> Vec<Effect> {
        if !self.state.can_join_voice(&id) {
            return vec![];
        }
        // Hardening's Allow microphone: the call is joined without it.
        if let Some(why) = crate::hardening::refusal(crate::hardening::Device::Microphone) {
            self.state.notice = Some(why.to_owned());
        }
        if self.state.voice.active() && self.state.voice.room.as_ref() == Some(&id) {
            return vec![];
        }
        if self.state.voice_full(&id) {
            // A video call refused doesn't turn the camera on at a later
            // join of the room.
            self.state.pending_camera = None;
            self.state.notice = Some(FULL_VOICE_NOTICE.into());
            self.state.full_voice = Some(id);
            return vec![];
        }
        if self.state.voice.active() {
            self.state.switch_voice = Some(id);
            if self.state.skip_switch_prompt {
                return self.confirm_voice_switch();
            }
            vec![]
        } else {
            let mut effects = self.voice_command(voice::Command::Join(id.clone()));
            effects.extend(self.peek_channel_server(&id));
            effects
        }
    }

    /// Joins a room's call and, once it is connected, turns the camera on,
    /// as Discord's video call button does; in a call already, only the
    /// camera goes on.
    pub(super) fn request_video_call(&mut self, id: String) -> Vec<Effect> {
        if !self.state.can_join_voice(&id) {
            return vec![];
        }
        if self.state.voice.active() && self.state.voice.room.as_ref() == Some(&id) {
            if self.state.voice.camera_phase == voice::CameraPhase::Off {
                return self.voice_command(voice::Command::Video(true));
            }
            return vec![];
        }
        self.state.pending_camera = Some(id.clone());
        self.request_join_voice(id)
    }

    /// Turns the camera on for the call [`AppState::pending_camera`] waits
    /// for, once it connects.
    pub(super) fn film_when_connected(&mut self) -> Vec<Effect> {
        let voice = &self.state.voice;
        let ready = self.state.pending_camera.as_ref().is_some_and(|room| {
            voice.phase == Phase::Connected && voice.room.as_ref() == Some(room)
        });
        if ready {
            self.state.pending_camera = None;
            return self.voice_command(voice::Command::Video(true));
        }
        vec![]
    }

    /// Answers the call ringing in `id`, with the camera on for `video`.
    pub(super) fn accept_call(&mut self, id: String, video: bool) -> Vec<Effect> {
        if !self.state.can_join_voice(&id) {
            return vec![];
        }
        // What's on screen stays, as in Discord's client: the call shows in
        // the voice dock, and the DM opens from there or from its row.
        let mut effects = vec![];
        if self.state.voice.room.as_ref() != Some(&id) || !self.state.voice.active() {
            // Leaving for another call goes at once: Exit Sounds' leave, a
            // moment later, would come after the join, and the worker
            // refuses a join while in a call.
            if self.state.voice.active() {
                effects.extend(self.voice_command_quietly(voice::Command::Leave));
            }
            // Never one an earlier video call left behind.
            self.state.pending_camera = video.then(|| id.clone());
            effects.extend(self.voice_command(voice::Command::Join(id)));
        } else if video {
            effects.extend(self.request_video_call(id));
        }
        effects
    }

    /// Anti-Disconnect: joins the Discord server voice channel `room` again,
    /// which the call in it just ended in, while it's still there and this
    /// account may join it, as many times as it's disconnected; a join that
    /// fails is tried again every [`RETRY_MS`] (see [`Self::voice_retries`]).
    pub(super) fn rejoin_voice(&mut self, room: String) -> Vec<Effect> {
        self.rejoin_voice_at(room, crate::clock::now_ms())
    }

    pub(super) fn rejoin_voice_at(&mut self, room: String, now: u64) -> Vec<Effect> {
        // Only a Discord server's channel is joined again, which its id tells
        // also while nothing is listed: any other call would only look as if
        // it were about to be.
        let server_channel =
            discord::parse_room(&room).is_some_and(|(guild, _)| guild != discord::DM_GUILD);
        if !self.state.anti_disconnect || !server_channel {
            return vec![];
        }
        self.state.rejoining = Some(room.clone());
        self.rejoin_waits = None;
        // Dropped again straight after the last join (another client of
        // this account taking the call back, say): the next join waits
        // [`RETRY_MS`], as [`Self::voice_due`] says, so the two never trade
        // the call many times a second.
        if now.saturating_sub(self.rejoined_at) < RETRY_MS {
            return vec![];
        }
        self.join_again(room, now)
    }

    /// Anti-Disconnect is done with its channel: back in it, or the person
    /// asked for something else. Returns whether it was at it.
    pub(super) fn stop_rejoining(&mut self) -> bool {
        self.rejoin_waits = None;
        self.state.rejoining.take().is_some()
    }

    /// Whether the lists show this account in a voice channel other than
    /// `room`: it went there with another client meanwhile.
    fn in_voice_beside(&self, room: &str) -> bool {
        let Some(me) = self.state.discord_user.as_deref() else {
            return false;
        };
        self.state.rooms.iter().any(|known| {
            known.id != room
                && known.voice
                && !known.direct
                && known.network == Network::Discord
                && known
                    .people
                    .iter()
                    .any(|person| super::rooms::network_id(&person.id) == me)
        })
    }

    fn join_again(&mut self, room: String, now: u64) -> Vec<Effect> {
        // The network took Discord's connection along with the call: nothing
        // can be joined until it's back, which isn't the channel being gone.
        if self.state.anti_disconnect
            && !self.state.discord_online
            && now.saturating_sub(*self.rejoin_waits.get_or_insert(now)) < REJOIN_WAIT_MS
        {
            self.rejoined_at = now;
            return vec![];
        }
        self.rejoin_waits = None;
        let server_channel = self.state.rooms.iter().any(|known| {
            known.id == room && known.voice && !known.direct && known.network == Network::Discord
        });
        // The channel gone, not joinable, or full, or this account in another
        // by now: Anti-Disconnect is done with it, rather than ticking on and
        // joining hours later.
        if !self.state.anti_disconnect
            || !server_channel
            || !self.state.can_join_voice(&room)
            || self.state.voice_full(&room)
            || self.in_voice_beside(&room)
        {
            self.state.rejoining = None;
            return vec![];
        }
        self.rejoined_at = now;
        tracing::info!("Anti-Disconnect: joining the voice channel again");
        self.state.voice.error = None;
        self.voice_command(voice::Command::Join(room))
    }

    /// Anti-Disconnect's and Auto Unmute's second tries, as
    /// [`Self::voice_due`] comes: a join again that failed, and a server mute
    /// or deafen still there, each again every [`RETRY_MS`] until it's done.
    pub(super) fn voice_retries(&mut self, now: u64) -> Vec<Effect> {
        let mut effects = self.unmute_myself_at(now);
        if let Some(room) = self.state.rejoining.clone()
            && !self.state.voice.active()
            && now.saturating_sub(self.rejoined_at) >= RETRY_MS
        {
            effects.extend(self.join_again(room, now));
        }
        effects
    }

    /// Auto Unmute: undoes a server mute or deafen of this account in the
    /// Discord server voice channel the lists show it in, where it may mute
    /// or deafen members, at once each time it changes, and again every
    /// [`RETRY_MS`] while it stays; it never gives up.
    pub(super) fn unmute_myself(&mut self) -> Vec<Effect> {
        self.unmute_myself_at(crate::clock::now_ms())
    }

    pub(super) fn unmute_myself_at(&mut self, now: u64) -> Vec<Effect> {
        if !self.state.auto_unmute {
            return vec![];
        }
        let Some(me) = self.state.discord_user.as_deref() else {
            return vec![];
        };
        let seen = self
            .state
            .rooms
            .iter()
            .filter(|room| room.voice && !room.direct && room.network == Network::Discord)
            .find_map(|room| {
                let person = room
                    .people
                    .iter()
                    .find(|person| super::rooms::network_id(&person.id) == me)?;
                Some((
                    room.id.clone(),
                    person.id.clone(),
                    person.server_muted,
                    person.server_deafened,
                ))
            });
        let Some((room, user, muted, deafened)) = seen else {
            self.unmute_seen = None;
            return vec![];
        };
        let now_seen = (room.clone(), muted, deafened);
        let changed = self.unmute_seen.as_ref() != Some(&now_seen);
        self.unmute_seen = Some(now_seen);
        if !muted && !deafened {
            return vec![];
        }
        if !changed && now.saturating_sub(self.unmuted_at) < RETRY_MS {
            return vec![];
        }
        let mut effects = vec![];
        if muted {
            effects.extend(self.change_member(
                room.clone(),
                user.clone(),
                MemberChange::ServerMute(false),
            ));
        }
        if deafened {
            effects.extend(self.change_member(room, user, MemberChange::ServerDeafen(false)));
        }
        if !effects.is_empty() {
            self.unmuted_at = now;
            tracing::info!("Auto Unmute: undoing a server mute or deafen");
        }
        effects
    }

    /// Auto Voice Status: the Discord server voice channel this account is
    /// connected to, where it may set the channel's status, gets the status
    /// chosen whenever it's found empty or another; once on each change, and
    /// not after the fifth time in a minute, so someone changing it back
    /// doesn't start a fight. Statuses are compared as the lists show them,
    /// custom emoji by their `:name:`. A channel left alone gets none; one
    /// where other servers' emoji may not be used gets the status without
    /// them; and in Learn Mode a status set there is copied instead.
    pub(super) fn keep_voice_status(&mut self) -> Vec<Effect> {
        const TIMES: usize = 5;
        const MINUTE: u64 = 60_000;
        let Some(chosen) = self.state.auto_voice_status.clone() else {
            return vec![];
        };
        let connected = self
            .state
            .voice
            .active()
            .then(|| self.state.voice.room.clone())
            .flatten();
        let seen = connected.and_then(|id| {
            let room = self.state.rooms.iter().find(|room| {
                room.id == id && room.voice && !room.direct && room.network == Network::Discord
            })?;
            Some((
                room.id.clone(),
                room.voice_status.clone(),
                room.voice_status_emoji.clone(),
            ))
        });
        let Some((room, status, emoji)) = seen else {
            self.status_seen = None;
            return vec![];
        };
        let now_seen = (room.clone(), status.clone());
        if self.status_seen.as_ref() == Some(&now_seen) {
            return vec![];
        }
        let changed_here = self
            .status_seen
            .as_ref()
            .is_some_and(|(seen, _)| *seen == room);
        self.status_seen = Some(now_seen);
        if chosen.learn {
            // A status set while learning, not the one found on joining.
            if let Some(learned) = status.filter(|_| changed_here) {
                let mut learned = learned.to_string();
                for (shown, picture, animated) in &emoji {
                    let Some(linked) = crate::fake_nitro::linked_emoji(picture) else {
                        continue;
                    };
                    let name = shown.trim_matches(|c| c == ':' || c == '\u{200b}');
                    let animated = if *animated { "a" } else { "" };
                    learned = learned.replace(shown, &format!("<{animated}:{name}:{}>", linked.id));
                }
                self.state.voice_status_learned = Some(learned);
            }
            return vec![];
        }
        let channel = crate::discord::parse_room(&room).map_or(room.as_str(), |(_, id)| id);
        if chosen.excluded.iter().any(|id| id == channel) {
            return vec![];
        }
        let external = self.may(&room, crate::chat::Permission::UseExternalEmojis);
        let wanted = if !chosen.plain.is_empty() && (chosen.status.is_empty() || !external) {
            chosen.plain
        } else if !chosen.status.is_empty() {
            chosen.status
        } else {
            return vec![];
        };
        let shown = crate::chat::named_emoji(&wanted).0;
        // Two emoji of one name show apart by invisible spaces.
        let status = status.map(|status| status.replace('\u{200b}', ""));
        if status.as_deref().map(str::trim) == Some(shown.trim())
            || !self.may(&room, crate::chat::Permission::SetVoiceStatus)
        {
            return vec![];
        }
        let now = crate::clock::now_ms();
        self.status_sets
            .retain(|at| now.saturating_sub(*at) < MINUTE);
        if self.status_sets.len() >= TIMES {
            return vec![];
        }
        self.status_sets.push(now);
        tracing::info!("Auto Voice Status: setting the voice channel's status");
        // Its `:name:`s go out as Discord has custom emoji, as a message's.
        let known: Vec<crate::chat::CustomEmoji> = self
            .emoji_sets()
            .into_iter()
            .flat_map(|set| set.emoji)
            .collect();
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SetVoiceStatus {
                room,
                status: crate::chat::wire_emoji(&wanted, &known),
            },
        ))]
    }

    /// Anti Group Call: a Discord group DM with a call going on, which a
    /// ringing call is too, is left at once: its call, if this account is in
    /// it here, then the group itself, silently, as Leave Group's dialog can.
    /// Each group once; a ring doesn't show, as `discord.rs` leaves it out.
    pub(super) fn leave_group_calls(&mut self) -> Vec<Effect> {
        if !self.state.anti_group_call || !self.state.discord_online {
            return vec![];
        }
        let groups: Vec<String> = self
            .state
            .rooms
            .iter()
            .filter(|room| {
                room.network == Network::Discord
                    && room.direct
                    && room.person.is_none()
                    && !room.request
                    && !room.people.is_empty()
                    && !self.groups_left.contains(&room.id)
            })
            .map(|room| room.id.clone())
            .collect();
        let mut effects = vec![];
        for room in groups {
            if self.state.voice.active() && self.state.voice.room.as_ref() == Some(&room) {
                effects.extend(self.voice_command(voice::Command::Leave));
            }
            tracing::info!("Anti Group Call: leaving a group DM with a call");
            self.groups_left.insert(room.clone());
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::LeaveGroup { room, silent: true },
            )));
        }
        effects
    }

    /// Follows `user` into voice, or stops with none; joins where they are
    /// now at once.
    pub(super) fn follow_voice(&mut self, user: Option<String>) -> Vec<Effect> {
        self.state.following = user;
        self.follow_seen = None;
        self.follow_into_voice()
    }

    /// Follow: joins the voice channel the person followed went to, once each
    /// time they go to another: leaving theirs by hand stays left until they
    /// move. Only Discord servers' channels this account may join, which
    /// are those of servers it shares with them.
    pub(super) fn follow_into_voice(&mut self) -> Vec<Effect> {
        // Where they were last seen stands until Discord says otherwise.
        if self.voice_unknown() {
            return vec![];
        }
        let Some(user) = self.state.following.as_deref() else {
            return vec![];
        };
        let user = super::rooms::network_id(user);
        let found = self
            .state
            .rooms
            .iter()
            .find(|room| {
                room.voice
                    && !room.direct
                    && room.network == Network::Discord
                    && room
                        .people
                        .iter()
                        .any(|person| super::rooms::network_id(&person.id) == user)
            })
            .map(|room| room.id.clone());
        if found == self.follow_seen {
            return vec![];
        }
        let Some(room) = found else {
            self.follow_seen = None;
            return vec![];
        };
        let here = self.state.voice.active() && self.state.voice.room.as_ref() == Some(&room);
        if here {
            self.follow_seen = Some(room);
            return vec![];
        }
        // Tried again with the next list while a call starts or ends.
        if self.state.voice_busy()
            || !self.state.can_join_voice(&room)
            || self.state.voice_full(&room)
        {
            return vec![];
        }
        self.follow_seen = Some(room.clone());
        tracing::info!("Follow: joining the voice channel of the person followed");
        // At once, as in `accept_call`.
        let mut effects = if self.state.voice.active() {
            self.voice_command_quietly(voice::Command::Leave)
        } else {
            vec![]
        };
        effects.extend(self.voice_command(voice::Command::Join(room)));
        effects
    }

    pub(super) fn confirm_voice_switch(&mut self) -> Vec<Effect> {
        let Some(id) = self.state.switch_voice.take() else {
            return vec![];
        };
        if !self.state.can_join_voice(&id) {
            self.state.pending_watch = None;
            self.state.pending_camera = None;
            return vec![];
        }
        if self.state.voice_full(&id) {
            self.state.pending_watch = None;
            self.state.pending_camera = None;
            self.state.notice = Some(FULL_VOICE_NOTICE.into());
            self.state.full_voice = Some(id);
            return vec![];
        }
        // Leaving the call it's in keeps the stream it switches to watch,
        // and the camera of a video call.
        // At once, as in `accept_call`.
        let watch = self.state.pending_watch.take();
        let camera = self.state.pending_camera.take_if(|room| *room == id);
        let mut effects = if self.state.voice.active() {
            self.voice_command_quietly(voice::Command::Leave)
        } else {
            vec![]
        };
        self.state.pending_watch = watch;
        self.state.pending_camera = camera;
        effects.extend(self.voice_command(voice::Command::Join(id)));
        effects.extend(self.watch_when_connected());
        effects
    }

    /// Someone in a voice channel's list was clicked: shows the channel,
    /// and watches them if they share their screen. Watching from outside
    /// the call joins it once asked, as [`AppState::switch_voice`] does, and
    /// [`Self::watch_when_connected`] then watches.
    pub(super) fn show_voice_person(&mut self, room: String, user: String) -> Vec<Effect> {
        let voice = &self.state.voice;
        let here = voice.active() && voice.room.as_ref() == Some(&room);
        let call = voice
            .participants
            .iter()
            .find(|person| here && person.id == user);
        let listed = self
            .state
            .rooms
            .iter()
            .find(|listed| listed.id == room)
            .and_then(|listed| listed.people.iter().find(|person| person.id == user));
        let me = call.is_some_and(|person| person.local)
            || self.state.discord_user.as_ref() == Some(&user);
        let streaming = call.is_some_and(|person| person.streaming)
            || listed.is_some_and(|person| person.streaming);
        let mut effects = self.dispatch(Action::Open(room.clone()));
        if me || !streaming || self.state.selected.as_ref() != Some(&room) {
            return effects;
        }
        if here {
            self.state.pending_watch = Some((room, user));
            effects.extend(self.watch_when_connected());
        } else if self.state.can_join_voice(&room) {
            self.state.switch_voice = Some(room.clone());
            self.state.pending_watch = Some((room, user));
            // From another call, a switch that no longer asks goes at once.
            if self.state.skip_switch_prompt && self.state.voice.active() {
                effects.extend(self.confirm_voice_switch());
            }
        }
        effects
    }

    /// Watches the stream [`AppState::pending_watch`] waits for, once its
    /// call is connected and they show sharing in it.
    pub(super) fn watch_when_connected(&mut self) -> Vec<Effect> {
        let voice = &self.state.voice;
        let ready = self
            .state
            .pending_watch
            .as_ref()
            .is_some_and(|(room, user)| {
                voice.phase == Phase::Connected
                    && voice.room.as_ref() == Some(room)
                    && voice
                        .participants
                        .iter()
                        .any(|person| &person.id == user && person.streaming)
            });
        match self.state.pending_watch.take_if(|_| ready) {
            Some((_, user)) => self.voice_command(voice::Command::Watch(user)),
            None => vec![],
        }
    }

    /// A call command, with the sound of muting or deafening in a call.
    pub(super) fn voice_command(&mut self, command: voice::Command) -> Vec<Effect> {
        // Hardening: a device turned off isn't opened, and the notice says why.
        if let Some(why) = refused_device(&command, &self.state.voice) {
            self.state.notice = Some(why.to_owned());
            return vec![];
        }
        // Nor a camera or a stream started where a stage takes none.
        if matches!(
            command,
            voice::Command::Video(true) | voice::Command::GoLive(..) | voice::Command::GoLiveBlank
        ) && let Some(why) = self.stage_video_refused()
        {
            self.state.notice = Some(why.to_owned());
            return vec![];
        }
        let connected = matches!(
            self.state.voice.phase,
            Phase::Connected | Phase::Reconnecting
        );
        if !connected {
            match command {
                voice::Command::Mute(false) => self.silenced_joining = (false, false),
                voice::Command::Mute(true) => self.silenced_joining.0 = true,
                voice::Command::Deafen(deafen) => self.silenced_joining.1 = deafen,
                voice::Command::DeafenUnmuted => self.silenced_joining = (false, true),
                _ => {}
            }
        }
        let sound = match &command {
            _ if !connected => None,
            voice::Command::Deafen(true) | voice::Command::DeafenUnmuted => Some(Sound::Deafen),
            // Unmuting undeafens too.
            voice::Command::Deafen(false) | voice::Command::Mute(false)
                if self.state.voice.deafened =>
            {
                Some(Sound::Undeafen)
            }
            voice::Command::Mute(true) => Some(Sound::Mute),
            voice::Command::Mute(false) => Some(Sound::Unmute),
            _ => None,
        };
        // Leaving the channel of one's own event under way asks first.
        if matches!(command, voice::Command::Leave) && self.ask_end_event() {
            return vec![];
        }
        if matches!(command, voice::Command::Leave) {
            return self.leave_call();
        }
        let mut effects = self.voice_command_quietly(command);
        effects.extend(sound.map(Effect::Sound));
        effects
    }

    /// Leaves the call; with Exit Sounds, its sound first and the leave a
    /// moment later.
    fn leave_call(&mut self) -> Vec<Effect> {
        match self.exit_sound() {
            Some(effects) => effects,
            None => self.voice_command_quietly(voice::Command::Leave),
        }
    }

    /// Leaves the call by itself, as [`Action::LeaveCallByItself`] says.
    pub(super) fn leave_call_by_itself(&mut self) -> Vec<Effect> {
        self.state.end_event = None;
        self.leave_call()
    }

    pub(super) fn voice_command_quietly(&mut self, command: voice::Command) -> Vec<Effect> {
        if let voice::Command::ReceiveLimit(limit) = command {
            voice::set_receive_limit(limit);
        }
        if let voice::Command::Join(room) = &command {
            self.silenced_joining = (false, false);
            // Joining another channel, the one before is no longer wanted.
            if self.state.rejoining.as_ref() != Some(room) {
                self.stop_rejoining();
            }
        }
        if matches!(command, voice::Command::Leave) {
            self.left_on_purpose = true;
            if self.stop_rejoining() && !self.state.voice.active() {
                self.state.voice.error = None;
            }
            self.state.switch_voice = None;
            self.state.pending_watch = None;
            self.state.pending_camera = None;
            // An Exit Sounds leave still waiting would end the next call.
            self.forget_exit_leave();
        }
        if !self.state.preview {
            return vec![Effect::Backend(Command::Voice(command))];
        }
        let before = self.state.voice.clone();
        match command {
            voice::Command::Join(id) => {
                if let Some(room) = self
                    .state
                    .rooms
                    .iter()
                    .find(|room| room.id == id && room.voice)
                {
                    self.state.voice = voice::State {
                        phase: Phase::Connected,
                        room: Some(id),
                        name: room.name.clone(),
                        participants: vec![voice::Participant {
                            id: "preview-you".into(),
                            user: "You".into(),
                            person: "preview-you".into(),
                            local: true,
                            muted: true,
                            deafened: false,
                            server_muted: false,
                            server_deafened: false,
                            speaking: false.into(),
                            connected: true,
                            problem: None,
                            avatar: None,
                            decoration: None,
                            streaming: false,
                            video: None,
                            audience: false,
                            requested_to_speak: None,
                        }],
                        can_film: true,
                        ..self.preview_voice()
                    };
                }
            }
            voice::Command::Leave => {
                let filming = self.state.voice.camera_phase != voice::CameraPhase::Off;
                self.state.voice = self.preview_voice();
                if filming {
                    let mut effects = call_sounds(&before, &self.state.voice);
                    effects.push(Effect::PreviewCamera(None));
                    return effects;
                }
            }
            voice::Command::Video(on) if self.state.voice.active() => {
                let feed = on.then(crate::picture::Feed::new);
                for person in &mut self.state.voice.participants {
                    if person.local {
                        person.video.clone_from(&feed);
                    }
                }
                self.state.voice.camera_phase = if on {
                    voice::CameraPhase::On
                } else {
                    voice::CameraPhase::Off
                };
                let camera = self.state.voice.camera.clone();
                return vec![Effect::PreviewCamera(feed.map(|feed| (camera, feed)))];
            }
            voice::Command::Devices => return vec![Effect::ListDevices],
            voice::Command::Microphone(id) => self.state.voice.microphone = Some(id),
            voice::Command::Speaker(id) => self.state.voice.speaker = Some(id),
            voice::Command::SoundboardSpeaker(id) => self.state.voice.soundboard_speaker = id,
            voice::Command::Camera(id) => self.state.voice.camera = Some(id),
            voice::Command::CameraQuality(quality) => self.state.voice.camera_quality = quality,
            // As the voice thread will have it, so a menu's tick or a
            // switch flips at once.
            voice::Command::StreamQuality(quality) => self.state.voice.quality = quality,
            voice::Command::Mute(muted) => {
                if !muted {
                    self.state.voice.deafened = false;
                }
                self.state.voice.muted = muted;
                self.state.voice.unmute_on_undeafen = false;
            }
            voice::Command::Deafen(false) => {
                let voice = &mut self.state.voice;
                voice.deafened = false;
                // The user's own mute is as it was before deafening.
                if std::mem::take(&mut voice.unmute_on_undeafen) {
                    voice.muted = false;
                }
            }
            command @ (voice::Command::Deafen(true) | voice::Command::DeafenUnmuted) => {
                let voice = &mut self.state.voice;
                voice.unmute_on_undeafen |=
                    !voice.muted || matches!(command, voice::Command::DeafenUnmuted);
                voice.deafened = true;
                voice.muted = true;
            }
            _ => {}
        }
        for participant in &mut self.state.voice.participants {
            participant.muted = self.state.voice.muted;
        }
        call_sounds(&before, &self.state.voice)
    }
}

/// Why Security's Hardening keeps `command` from opening a device, if it
/// does: the camera going on, Go Live, or unmuting while the microphone is
/// turned off.
fn refused_device(command: &voice::Command, voice: &voice::State) -> Option<&'static str> {
    use crate::hardening::{Device, refusal};
    match command {
        voice::Command::Video(true) => refusal(Device::Camera),
        voice::Command::GoLive(..) | voice::Command::SwitchLive => {
            // The worker that opens a shared camera doesn't know of this.
            refusal(Device::Screen).or_else(|| {
                #[cfg(feature = "discord")]
                {
                    crate::stream_worker::picked_camera()
                        .then(|| refusal(Device::Camera))
                        .flatten()
                }
                #[cfg(not(feature = "discord"))]
                None
            })
        }
        voice::Command::Mute(false) if voice.muted => refusal(Device::Microphone),
        _ => None,
    }
}
