//! Undo Send and Confirm Mass Mentions, in Plugins.
//!
//! Undo Send: Enter holds the message for a few seconds, out of the
//! composer, and the window's bar over the composer counts them down with
//! Undo, which puts the text, the reply and the files back, and Send Now.
//! The message is made when Enter is pressed, as [`Action::Send`] makes it,
//! so the commands, Word Guard, the signature and the rest have done their
//! part; only its going waits. The backend sends in the channel on screen
//! alone, so what's held goes at once when another room shows.
//!
//! Confirm Mass Mentions: whether a text mentions everyone, and how many
//! people that would notify, for the window to ask before it goes.
//!
//! See "Undo Send" and "Confirm Mass Mentions" in docs/client/writing.md.

use std::time::SystemTime;

use super::*;

/// What the window asks of Undo Send.
#[derive(Clone, Debug)]
pub enum SendguardAct {
    /// Enter: what the selected room's composer holds is held until then,
    /// if it's a message; anything else goes as [`Action::Send`] has it.
    Hold(SystemTime),
    /// The same for the composer of the thread beside.
    HoldAside(SystemTime),
    /// Undo: back in its room's composer.
    Undo(u64),
    /// Its time came, or Send Now: it goes; with Send Queue during a
    /// slowmode, not before the time given.
    Release {
        id: u64,
        not_before: Option<SystemTime>,
    },
    /// All of them go now, as when BACKCORD quits.
    Flush,
}

/// A message Undo Send holds.
pub struct HeldSend {
    pub id: u64,
    pub room: String,
    /// When it goes by itself.
    pub until: SystemTime,
    /// The composer's text it was made from, which Undo gives back.
    pub text: String,
    /// How many files go with it.
    pub files: usize,
    /// Timed Messages' clock was lit: how long after it goes it's deleted,
    /// in ms.
    pub timed: Option<u64>,
    compose: Option<Compose>,
    staged: Vec<chat::Staged>,
    /// The parts it goes in, made already; none in the preview, which
    /// sends when the time comes.
    sends: Vec<Effect>,
}

/// What Undo Send holds, and what it let go that the backend hasn't
/// answered for yet.
#[derive(Default)]
pub(super) struct Sendguard {
    next: u64,
    held: Vec<HeldSend>,
    /// Sent, oldest first: each with the answers still to come, one a
    /// part, and when it went. One the backend refuses goes back in its
    /// composer.
    sent: Vec<(HeldSend, usize, std::time::Instant)>,
}

/// How long an answer is waited for: the backend gives it at once, and one
/// that never came mustn't take the next message's.
const ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(20);

impl Sendguard {
    /// Whether the backend's answer about a message sent in `room` is for
    /// one of these.
    pub(super) fn awaits(&self, room: &str) -> bool {
        self.sent
            .iter()
            .any(|(held, _, since)| held.room == room && since.elapsed() < ANSWER_WITHIN)
    }

    fn went(&mut self, held: HeldSend, parts: usize, not_before: Option<SystemTime>) {
        #[cfg(feature = "discord")]
        let wait = not_before
            .and_then(|at| at.duration_since(SystemTime::now()).ok())
            .unwrap_or_default();
        #[cfg(not(feature = "discord"))]
        let _ = not_before;
        // Armed however it goes: its time, Send Now, another room or Quit.
        #[cfg(feature = "discord")]
        if let Some(after) = held.timed
            && let Some((_, channel)) = crate::discord::parse_room(&held.room)
        {
            for _ in 0..parts {
                crate::extras::arm_timed(channel, after, wait);
            }
        }
        self.sent
            .retain(|(_, _, since)| since.elapsed() < ANSWER_WITHIN);
        self.sent.push((held, parts, std::time::Instant::now()));
    }
}

/// A role a text mentions: its name, and how many of the members BACKCORD
/// has loaded for the room hold it. With `partial`, not every member is
/// loaded, so at least that many do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MassRole {
    pub name: String,
    pub loaded: u64,
    pub partial: bool,
}

/// Who a text would call on, for Confirm Mass Mentions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MassMentions {
    pub everyone: bool,
    pub here: bool,
    /// The roles it mentions.
    pub roles: Vec<MassRole>,
    /// Whether this account's @everyone and @here notify in the room, as
    /// its permissions say; none where that isn't known.
    pub may_ping: Option<bool>,
    /// How many people the room has, and how many of them are online,
    /// where known.
    pub members: Option<u64>,
    pub online: Option<u64>,
}

impl MassMentions {
    /// Whether it mentions everyone, here or a role.
    pub fn any(&self) -> bool {
        self.everyone || self.here || !self.roles.is_empty()
    }

    /// How many people it would notify, where that's known: the room's for
    /// @everyone, those online for @here alone. A role's are its own
    /// ([`MassRole::loaded`]).
    pub fn notified(&self) -> Option<u64> {
        if self.everyone {
            self.members
        } else if self.here {
            self.online
        } else {
            None
        }
    }
}

/// `text` without its code, which mentions nobody. What follows a backtick
/// never closed isn't code.
fn outside_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut code = false;
    let mut parts = text.split('`').peekable();
    while let Some(part) = parts.next() {
        if !code || parts.peek().is_none() {
            out.push_str(part);
        }
        out.push(' ');
        code = !code;
    }
    out
}

impl Application {
    /// The messages Undo Send holds, oldest first.
    pub fn sendguard_held(&self) -> &[HeldSend] {
        &self.sendguard.held
    }

    /// Timed Messages' clock was lit as the message held as `id` was
    /// written: it's deleted `after` ms after it goes.
    pub fn sendguard_timed(&mut self, id: u64, after: u64) {
        if let Some(held) = self.sendguard.held.iter_mut().find(|held| held.id == id) {
            held.timed = Some(after);
        }
    }

    /// How many parts of the message sent last the backend hasn't answered
    /// for yet.
    pub fn parts_going(&self) -> usize {
        self.sent_parts
    }

    /// Who `text`, written in `room`, would call on: nobody in a room where
    /// mentioning everyone means nothing, as a one-to-one DM.
    pub fn sendguard_mentions(&self, room: &str, text: &str) -> MassMentions {
        let Some(listed) = self.state.rooms.iter().find(|listed| listed.id == room) else {
            return MassMentions::default();
        };
        if listed.network != Network::Discord || listed.person.is_some() {
            return MassMentions::default();
        }
        let plain = outside_code(text);
        let mut found = MassMentions {
            everyone: plain.contains("@everyone"),
            here: plain.contains("@here"),
            members: Some(listed.members).filter(|members| *members > 0),
            online: listed.online,
            ..MassMentions::default()
        };
        // The roles the room's suggestions offer, as the message will
        // carry them.
        let mut roles = Vec::new();
        if plain.contains('@') {
            let wired = mention::wire(text, &self.state.mention_candidates());
            roles = self
                .state
                .mention_groups
                .iter()
                .filter(|group| group.mention.starts_with("<@&") && wired.contains(&group.mention))
                .collect();
            found.roles = roles
                .iter()
                .map(|group| MassRole {
                    name: group.name.clone(),
                    ..MassRole::default()
                })
                .collect();
        }
        if !found.any() {
            return found;
        }
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), me)) = self.discord_place(room) {
            use backcord_discord::ready::permission::MENTION_EVERYONE;
            found.may_ping = server.server.channel(channel).map(|channel| {
                server.channel_permissions(channel, me, &server.marks.roles) & MENTION_EVERYONE != 0
            });
            if found.members.is_none() {
                found.members = server.member_count;
            }
        } else if listed.direct {
            // A group DM, where everyone may.
            found.may_ping = Some(true);
        }
        // How many of the members already here hold each role: those the
        // member list has and those found by name, nobody asked for anew.
        if !roles.is_empty() {
            let mut seen = HashSet::new();
            let loaded: Vec<&ChatMember> = self
                .state
                .members
                .iter()
                .flatten()
                .flat_map(|members| members.iter())
                .chain(&self.state.found_members)
                .filter(|member| seen.insert(member.id.as_str()))
                .collect();
            let partial = found
                .members
                .is_none_or(|members| (loaded.len() as u64) < members);
            for (role, group) in found.roles.iter_mut().zip(&roles) {
                let id = group
                    .mention
                    .trim_start_matches("<@&")
                    .trim_end_matches('>');
                role.loaded = loaded
                    .iter()
                    .filter(|member| member.roles.iter().any(|held| held == id))
                    .count() as u64;
                role.partial = partial;
            }
        }
        found
    }

    /// Whether anything is held for `room`.
    pub(super) fn sendguard_holds(&self, room: &str) -> bool {
        self.sendguard.held.iter().any(|held| held.room == room)
    }

    /// The reply and the files of each message held for a room, oldest
    /// first, kept on disk beside its draft.
    pub(super) fn sendguard_beside(
        &self,
        room: &str,
    ) -> impl Iterator<Item = (Option<&Compose>, &[chat::Staged])> {
        self.sendguard
            .held
            .iter()
            .filter(move |held| held.room == room)
            .map(|held| (held.compose.as_ref(), held.staged.as_slice()))
    }

    /// Has what's held for a room kept on disk with its draft, before what's
    /// written there since, until it goes: BACKCORD ending meanwhile without
    /// closing loses neither.
    pub(super) fn sendguard_keep(&self, effects: &mut [Effect]) {
        if self.sendguard.held.is_empty() {
            return;
        }
        for effect in effects {
            let Effect::Backend(Command::SaveDraft { room, body }) = effect else {
                continue;
            };
            let held: Vec<&str> = self
                .sendguard
                .held
                .iter()
                .filter(|held| held.room == *room && !held.text.trim().is_empty())
                .map(|held| held.text.as_str())
                .collect();
            let held = held.join("\n");
            // One it was put before already comes by here again.
            if held.is_empty() || body.starts_with(&held) {
                continue;
            }
            *body = if body.trim().is_empty() {
                held
            } else {
                format!("{held}\n{body}")
            };
        }
    }

    /// Keeps `room`'s draft without what was held and goes.
    fn sendguard_let_go(&self, room: &str) -> Effect {
        Effect::Backend(Command::SaveDraft {
            room: room.to_owned(),
            body: self.state.drafts.get(room).cloned().unwrap_or_default(),
        })
    }

    pub(super) fn sendguard_act(&mut self, act: SendguardAct) -> Vec<Effect> {
        match act {
            SendguardAct::Hold(until) => self.sendguard_hold(false, until),
            SendguardAct::HoldAside(until) => self.sendguard_hold(true, until),
            SendguardAct::Undo(id) => {
                match self.sendguard.held.iter().position(|held| held.id == id) {
                    Some(at) => {
                        let held = self.sendguard.held.remove(at);
                        self.sendguard_restore(held)
                    }
                    None => vec![],
                }
            }
            SendguardAct::Release { id, not_before } => self.sendguard_release(id, not_before),
            SendguardAct::Flush => self.sendguard_flush(),
        }
    }

    fn sendguard_hold(&mut self, aside: bool, until: SystemTime) -> Vec<Effect> {
        let room = if aside {
            self.state.aside.as_ref().map(|aside| aside.room.clone())
        } else {
            self.state.selected.clone()
        };
        let Some(room) = room else {
            return vec![];
        };
        // A command isn't a message: it runs as ever.
        if !aside && (self.state.command_draft().is_some() || self.state.slash_query().is_some()) {
            return self.send();
        }
        if aside && let Some(effects) = self.holds_beside(&room) {
            return effects;
        }
        if !self.state.can_send_in(&room) {
            return vec![];
        }
        let text = self.state.drafts.get(&room).cloned().unwrap_or_default();
        let compose = self.state.compose.get(&room).cloned();
        self.sendguard.next += 1;
        let id = self.sendguard.next;
        if self.state.preview {
            // The preview's messages are made as they're sent.
            self.state.drafts.remove(&room);
            self.state.compose.remove(&room);
            self.sendguard.held.push(HeldSend {
                id,
                room,
                until,
                text,
                files: 0,
                timed: None,
                compose,
                staged: Vec::new(),
                sends: Vec::new(),
            });
            return vec![];
        }
        let burst = self.burst_from.clone();
        let effects = self.send_in(room.clone());
        let is_send = |effect: &Effect| matches!(effect, Effect::Backend(Command::Send { .. }));
        // Something else than a message came of it, as Plus Reacts' or
        // Message Burst's edit, or nothing did: that isn't held.
        if self.state.sending.as_deref() != Some(room.as_str()) || !effects.iter().any(is_send) {
            return effects;
        }
        // Made, and not sent yet.
        self.state.sending = None;
        self.burst_from = burst;
        self.sent_draft = None;
        self.sent_reply = None;
        self.sent_parts = 0;
        let paths = std::mem::take(&mut self.sent_files);
        let (sends, mut effects): (Vec<Effect>, Vec<Effect>) =
            effects.into_iter().partition(is_send);
        // Out of the composer, where the next message is written.
        self.state.compose.remove(&room);
        let mut staged = Vec::new();
        if let Some(waiting) = self.state.staged.get_mut(&room) {
            let (gone, stay) = std::mem::take(waiting)
                .into_iter()
                .partition(|file| paths.contains(&file.path));
            staged = gone;
            *waiting = stay;
        }
        self.state.drafts.remove(&room);
        effects.push(Effect::Backend(Command::Typing {
            room: room.clone(),
            typing: false,
        }));
        effects.push(Effect::Backend(Command::SaveDraft {
            room: room.clone(),
            body: String::new(),
        }));
        self.sendguard.held.push(HeldSend {
            id,
            room,
            until,
            text,
            files: staged.len(),
            timed: None,
            compose,
            staged,
            sends,
        });
        effects
    }

    /// Back in its room's composer: its text before what was written
    /// since, its reply unless another is open, its files before those
    /// added since: all of them, sending saying when they're too many.
    fn sendguard_restore(&mut self, held: HeldSend) -> Vec<Effect> {
        let HeldSend {
            room,
            text,
            compose,
            staged,
            ..
        } = held;
        if let Some(compose) = compose {
            self.state.compose.entry(room.clone()).or_insert(compose);
        }
        if !staged.is_empty() {
            let waiting = self.state.staged.entry(room.clone()).or_default();
            let added = std::mem::replace(waiting, staged);
            waiting.extend(added);
        }
        self.leave_command(&room);
        let text = match self.state.drafts.get(&room) {
            Some(written) if !written.trim().is_empty() => format!("{text}\n{written}"),
            _ => text,
        };
        self.set_draft_in(room, text)
    }

    fn sendguard_release(&mut self, id: u64, not_before: Option<SystemTime>) -> Vec<Effect> {
        let Some(at) = self.sendguard.held.iter().position(|held| held.id == id) else {
            return vec![];
        };
        // One message at a time: it goes on the window's next beat.
        if self.state.sending.is_some() {
            return vec![];
        }
        let room = self.sendguard.held[at].room.clone();
        if self.state.preview {
            if !self.state.can_write_in(&room) {
                return vec![];
            }
            let held = self.sendguard.held.remove(at);
            return self.sendguard_send_preview(held);
        }
        let mut held = self.sendguard.held.remove(at);
        // Its room no longer takes messages: nothing is lost.
        let writable = self
            .state
            .rooms
            .iter()
            .any(|listed| listed.id == room && self.state.writable(listed));
        if !writable {
            return self.sendguard_restore(held);
        }
        for effect in &mut held.sends {
            if let Effect::Backend(Command::Send { options, .. }) = effect {
                options.not_before = not_before;
            }
        }
        self.state.sending = Some(room.clone());
        self.state.notice = None;
        self.burst_from = Some((room.clone(), std::time::Instant::now()));
        let mut effects = if self.state.selected.as_deref() == Some(room.as_str()) {
            self.jump_to_present()
        } else {
            vec![]
        };
        let sends = std::mem::take(&mut held.sends);
        let parts = sends.len();
        effects.extend(sends);
        // On its way, it's the backend's to keep.
        effects.push(self.sendguard_let_go(&room));
        self.sendguard.went(held, parts, not_before);
        effects
    }

    /// The preview's message, sent as the composer's while what's written
    /// there since waits aside.
    fn sendguard_send_preview(&mut self, held: HeldSend) -> Vec<Effect> {
        let room = held.room;
        let written = self.state.drafts.insert(room.clone(), held.text);
        let open = match held.compose {
            Some(compose) => self.state.compose.insert(room.clone(), compose),
            None => self.state.compose.remove(&room),
        };
        let effects = self.send_in(room.clone());
        if let Some(written) = written {
            self.state.drafts.insert(room.clone(), written);
        }
        if let Some(open) = open {
            self.state.compose.insert(room, open);
        }
        effects
    }

    /// Everything held goes now: before another room shows, since the
    /// backend sends only in those on screen, and as BACKCORD quits.
    pub(super) fn sendguard_flush(&mut self) -> Vec<Effect> {
        self.sendguard_flush_where(|_| true)
    }

    /// What's held for `room` goes now: the thread beside, as it closes.
    pub(super) fn sendguard_flush_in(&mut self, room: &str) -> Vec<Effect> {
        self.sendguard_flush_where(|held| held.room == room)
    }

    fn sendguard_flush_where(&mut self, goes: impl Fn(&HeldSend) -> bool) -> Vec<Effect> {
        let mut effects = Vec::new();
        let (going, staying): (Vec<HeldSend>, Vec<HeldSend>) =
            std::mem::take(&mut self.sendguard.held)
                .into_iter()
                .partition(goes);
        self.sendguard.held = staying;
        for mut held in going {
            if self.state.preview {
                effects.extend(self.sendguard_send_preview(held));
                continue;
            }
            let sends = std::mem::take(&mut held.sends);
            let parts = sends.len();
            effects.extend(sends);
            effects.push(self.sendguard_let_go(&held.room));
            self.sendguard.went(held, parts, None);
        }
        effects
    }

    /// Everything held goes back in its room's composer, its text saved as
    /// the room's draft, as the account changes: switched or signed out.
    /// Starting over used to take what was held with everything else, and
    /// those messages were neither sent nor kept. Their files can't stay
    /// across the change, as no composer's files do; their text does.
    pub(super) fn sendguard_put_back(&mut self) -> Vec<Effect> {
        let held = std::mem::take(&mut self.sendguard.held);
        let mut effects = Vec::new();
        for held in held {
            effects.extend(self.sendguard_restore(held));
        }
        // Nobody is typing: the account is going.
        effects.retain(|effect| !matches!(effect, Effect::Backend(Command::Typing { .. })));
        effects
    }

    /// What's held for Discord's rooms goes, as its account was unlinked:
    /// it would go as the next account linked.
    pub(super) fn sendguard_forget_discord(&mut self) {
        let other = |held: &HeldSend| Network::of(&held.room) != Network::Discord;
        self.sendguard.held.retain(other);
        self.sendguard.sent.retain(|(held, ..)| other(held));
    }

    /// The backend's answer about a message of these sent in `room`: one
    /// it took is done with once each part is answered for, and one it
    /// refused goes back in its composer, under why.
    pub(super) fn sendguard_result(&mut self, room: &str, error: Option<String>) -> Vec<Effect> {
        let Some(at) = self
            .sendguard
            .sent
            .iter()
            .position(|(held, _, since)| held.room == room && since.elapsed() < ANSWER_WITHIN)
        else {
            return vec![];
        };
        let left = &mut self.sendguard.sent[at].1;
        *left = left.saturating_sub(1);
        if error.is_none() && *left > 0 {
            return vec![];
        }
        let (held, ..) = self.sendguard.sent.remove(at);
        if self.state.sending.as_deref() == Some(room) {
            self.state.sending = None;
        }
        match error {
            Some(error) => {
                #[cfg(feature = "discord")]
                crate::extras::disarm_timed(room);
                self.state.notice = Some(error);
                self.sendguard_restore(held)
            }
            None => vec![],
        }
    }
}
