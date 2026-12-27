//! Undo Moderation Actions, a plug-in: what this account did to a server's
//! members and channels' permissions in BACKCORD, once Discord took it, with
//! what puts it back. Only its own clicks count, not what the voice
//! plug-ins do by themselves or for others, nor what's done in other apps;
//! a kick, a prune and a disconnect can't be undone, so they aren't here.
//! The last [`KEPT`] are kept while BACKCORD runs, for the account that did
//! them, and written nowhere. See "Undo Moderation Actions" in
//! docs/discord/server-settings.md.

use std::collections::{HashSet, VecDeque};

use super::*;
#[cfg(feature = "discord")]
use crate::chat::Permission;
use crate::chat::{BulkAction, MemberChange, OverwriteChange, PacedKind, PacedStep, RoleAction};

/// The most actions kept to undo.
const KEPT: usize = 20;
/// The most changes waited on for Discord's answer.
const WAITING: usize = 5000;
/// Changes asked for this close together, all the same, are one action, as
/// those of everyone picked.
const TOGETHER_MS: u64 = 1500;
/// How far apart two ends of a timeout may be and still be the same.
#[cfg(feature = "discord")]
const SAME_END_MS: u64 = 5000;

/// What Undo Moderation Actions is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModUndoInput {
    /// The plug-in turned on or off.
    On(bool),
    /// Undo this one, by its [`ModDone::id`].
    Undo(u64),
}

/// What was done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModWhat {
    /// A role given, by its name, or taken away.
    RoleGiven(String),
    RoleTaken(String),
    Nickname,
    TimedOut,
    TimeoutEnded,
    /// Server muted in voice, or no longer; the same for deafened.
    Muted(bool),
    Deafened(bool),
    /// Moved to a voice channel, by its name.
    Moved(String),
    Banned,
    /// A channel's permissions changed.
    Rights,
    /// More than one of these at once.
    Several,
}

/// Something done, which can be undone.
#[derive(Clone, Debug)]
pub struct ModDone {
    pub id: u64,
    /// The server's id.
    pub server: String,
    pub what: ModWhat,
    /// The members or channels it was done to.
    pub names: Vec<String>,
    account: String,
    /// The action its changes were asked for with.
    group: u64,
    changes: Vec<Change>,
}

impl ModDone {
    /// Whether its undo goes on: it isn't offered meanwhile.
    fn going(&self) -> bool {
        self.changes.iter().any(|change| change.going.is_some())
    }

    /// Whom or what its changes are to, each once.
    fn name(&mut self) {
        let mut seen = HashSet::new();
        self.names = self
            .changes
            .iter()
            .filter(|change| seen.insert(change.name.as_str()))
            .map(|change| change.name.clone())
            .collect();
    }
}

/// One change, and the one that puts it back.
#[derive(Clone, Debug)]
struct Change {
    /// The member or channel.
    name: String,
    did: PacedStep,
    undo: PacedStep,
    /// What was sent to undo it, until Discord answers.
    going: Option<PacedStep>,
    /// Discord took that.
    undone: bool,
}

/// What carries a change out, and so what tells how it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    /// A request of its own, or one for several members.
    Alone,
    /// A paced job, which may be stopped before it.
    Job,
    /// Channel Permissions, which hears of it by its channel.
    Permissions,
}

/// A change Discord hasn't answered yet.
struct Asked {
    group: u64,
    server: String,
    what: ModWhat,
    by: By,
    change: Change,
}

/// What the plug-in keeps.
#[derive(Default)]
pub(super) struct ModUndo {
    on: bool,
    /// The last number given to an action, asked for or done.
    last: u64,
    /// When the latest action was asked for, in which server, what, and its
    /// group.
    latest: Option<(u64, String, ModWhat, u64)>,
    asked: VecDeque<Asked>,
    done: Vec<ModDone>,
}

/// Before one of this account's own actions goes: when the timeout it ends
/// would have ended.
pub(super) struct Before(
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord's timeouts are undone")
    )]
    Option<u64>,
);

/// Why something can't be undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord's members and channels are changed")
)]
enum Refusal {
    Changed,
    NotAllowed,
    NotInVoice,
    Over,
}

impl Refusal {
    fn words(self) -> &'static str {
        match self {
            Self::Changed => "Not undone: it was changed again since.",
            Self::NotAllowed => "Not undone: you may not change that any more.",
            Self::NotInVoice => "Not undone: they left voice.",
            Self::Over => "Not undone: that timeout would be over by now.",
        }
    }
}

/// The changes a bulk action makes to one member.
fn bulk_changes(action: &BulkAction) -> Vec<MemberChange> {
    let role = |add: bool| {
        move |role: &String| MemberChange::Role {
            role: role.clone(),
            add,
        }
    };
    match action {
        BulkAction::Ban {
            delete_seconds,
            reason,
        } => vec![MemberChange::Ban {
            delete_seconds: *delete_seconds,
            reason: reason.clone(),
        }],
        BulkAction::Kick { .. } => vec![],
        BulkAction::Timeout { until_ms, reason } => vec![MemberChange::Timeout {
            until_ms: Some(*until_ms),
            reason: reason.clone(),
        }],
        BulkAction::RemoveTimeout => vec![MemberChange::Timeout {
            until_ms: None,
            reason: String::new(),
        }],
        BulkAction::Roles { add, remove } => add
            .iter()
            .map(role(true))
            .chain(remove.iter().map(role(false)))
            .collect(),
    }
}

fn member_step(server: &str, user: &str, change: MemberChange) -> PacedStep {
    PacedStep::Member {
        server: server.to_owned(),
        user: user.to_owned(),
        change,
    }
}

/// A timeout to undo one with, which needs no reason.
#[cfg(feature = "discord")]
fn timeout(until_ms: Option<u64>) -> MemberChange {
    MemberChange::Timeout {
        until_ms,
        reason: String::new(),
    }
}

/// Whether a timeout until then is over.
fn past(until_ms: Option<u64>) -> bool {
    until_ms.is_some_and(|end| end <= crate::clock::now_ms())
}

/// Whether two ends of a timeout are the same.
#[cfg(feature = "discord")]
fn same_end(a: Option<u64>, b: Option<u64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.abs_diff(b) <= SAME_END_MS,
        (None, None) => true,
        _ => false,
    }
}

/// Where `is` holds among `many`, looked for from `from` on, then before it:
/// answers come in about the order the changes were asked for.
fn from_there(many: usize, from: usize, is: impl Fn(usize) -> bool) -> Option<usize> {
    let from = from.min(many);
    (from..many).chain(0..from).find(|at| is(*at))
}

/// Whether `step` bans one of these users, each with their server.
fn bans(step: &PacedStep, users: &[(&str, &str)]) -> bool {
    matches!(
        step,
        PacedStep::Member {
            server,
            user,
            change: MemberChange::Ban { .. },
        } if users.contains(&(server.as_str(), user.as_str()))
    )
}

impl ModUndo {
    /// The plug-in was turned off.
    pub(super) fn forget(&mut self) {
        self.unanswered();
        self.done.clear();
    }

    /// The connection ended: no answer comes any more.
    pub(super) fn unanswered(&mut self) {
        self.latest = None;
        self.asked.clear();
        self.undos_over();
    }

    /// No undo goes on any more: what one stopped or refused didn't put back
    /// can be undone again.
    fn undos_over(&mut self) {
        for change in self.done.iter_mut().flat_map(|done| &mut done.changes) {
            change.going = None;
        }
    }

    /// Forgets the changes that `gone` names.
    fn drop_changes(&mut self, gone: impl Fn(&Change) -> bool) {
        for done in &mut self.done {
            let had = done.changes.len();
            done.changes.retain(|change| !gone(change));
            if done.changes.len() != had {
                done.name();
            }
        }
        self.done.retain(|done| !done.changes.is_empty());
    }

    /// The bans of these users were lifted, by anyone: what they were banned
    /// with later isn't this account's to undo.
    fn lifted(&mut self, users: &[(&str, &str)]) {
        self.asked.retain(|asked| !bans(&asked.change.did, users));
        self.drop_changes(|change| bans(&change.did, users));
    }

    /// These steps go as a paced job after all, which may be stopped before
    /// them.
    pub(super) fn in_a_job(&mut self, steps: &[PacedStep]) {
        let asked = &mut self.asked;
        if asked.is_empty() {
            return;
        }
        let mut from = 0;
        for step in steps {
            let at = from_there(asked.len(), from, |at| {
                asked[at].by == By::Alone && asked[at].change.did == *step
            });
            if let Some(at) = at {
                asked[at].by = By::Job;
                from = at + 1;
            }
        }
    }

    /// The group a change is in: the latest action's, asked for just now in
    /// the same server and the same change, or one of its own.
    fn group(&mut self, server: &str, what: &ModWhat, now: u64) -> u64 {
        let goes_on = self
            .latest
            .as_ref()
            .filter(|(at, of, did, _)| {
                now.saturating_sub(*at) <= TOGETHER_MS && of == server && did == what
            })
            .map(|(.., group)| *group);
        let group = goes_on.unwrap_or_else(|| {
            self.last += 1;
            self.last
        });
        self.latest = Some((now, server.to_owned(), what.clone(), group));
        group
    }

    /// Discord took a change waited on: it joins the others of its action,
    /// or once those are being undone, is one done anew, which the bar tells
    /// of too.
    fn took(&mut self, asked: Asked, account: &str) {
        self.done.retain(|done| done.account == account);
        let theirs = self
            .done
            .iter_mut()
            .find(|done| done.group == asked.group && !done.going());
        match theirs {
            Some(done) => {
                if done.what != asked.what {
                    done.what = ModWhat::Several;
                }
                if !done.names.contains(&asked.change.name) {
                    done.names.push(asked.change.name.clone());
                }
                done.changes.push(asked.change);
            }
            None => {
                self.last += 1;
                self.done.push(ModDone {
                    id: self.last,
                    server: asked.server,
                    what: asked.what,
                    names: vec![asked.change.name.clone()],
                    account: account.to_owned(),
                    group: asked.group,
                    changes: vec![asked.change],
                });
                if self.done.len() > KEPT {
                    self.done.remove(0);
                }
            }
        }
    }
}

impl Application {
    /// The last thing this account did that can be undone, in `server` or in
    /// any, but for those being undone now.
    pub fn last_mod_done(&self, server: Option<&str>) -> Option<&ModDone> {
        let me = self.state.discord_user.as_deref()?;
        self.mod_undo
            .done
            .iter()
            .rev()
            .filter(|done| done.account == me && !done.going())
            .find(|done| server.is_none_or(|server| done.server == server))
    }

    pub(super) fn mod_undo_input(&mut self, input: ModUndoInput) -> Vec<Effect> {
        match input {
            ModUndoInput::On(on) => {
                self.mod_undo.on = on;
                if !on {
                    self.mod_undo.forget();
                }
                vec![]
            }
            ModUndoInput::Undo(id) => self.undo_mod(id),
        }
    }

    /// Looks at an action about to be carried out: something if it's one of
    /// this account's own that may change members or a channel's permissions.
    pub(super) fn mod_undo_before(&self, action: &Action) -> Option<Before> {
        if !self.mod_undo.on {
            return None;
        }
        match action {
            Action::ChangeMember {
                place,
                user,
                change: MemberChange::Timeout { until_ms: None, .. },
            } => Some(Before(self.timed_out_until(place, user))),
            Action::ChangeMember { .. }
            | Action::MovePeople { .. }
            | Action::MoveEach(_)
            | Action::AnswerPerson(_)
            | Action::Members(_)
            | Action::Roles(_)
            | Action::ChannelSettings(_) => Some(Before(None)),
            _ => None,
        }
    }

    /// Keeps what puts back the changes `effects` ask Discord for, until it
    /// answers.
    pub(super) fn mod_undo_note(&mut self, before: &Before, effects: &[Effect]) {
        let mut steps: Vec<(PacedStep, By)> = Vec::new();
        for effect in effects {
            let Effect::Backend(Command::Discord(command)) = effect else {
                continue;
            };
            match command {
                DiscordCommand::Member {
                    server,
                    user,
                    change,
                } => steps.push((member_step(server, user, change.clone()), By::Alone)),
                DiscordCommand::Paced { steps: sent, .. } => {
                    steps.extend(sent.iter().map(|step| (step.clone(), By::Job)));
                }
                DiscordCommand::MembersBulk {
                    server,
                    users,
                    action,
                } => {
                    let changes = bulk_changes(action);
                    steps.extend(users.iter().flat_map(|user| {
                        changes
                            .iter()
                            .map(|change| (member_step(server, user, change.clone()), By::Alone))
                    }));
                }
                DiscordCommand::RoleAction {
                    server,
                    action: RoleAction::AddMembers { role, members },
                } => steps.extend(members.iter().map(|user| {
                    let role = role.clone();
                    let change = MemberChange::Role { role, add: true };
                    (member_step(server, user, change), By::Alone)
                })),
                DiscordCommand::RoleAction {
                    server,
                    action: RoleAction::RemoveMember { role, member },
                } => {
                    let role = role.clone();
                    let change = MemberChange::Role { role, add: false };
                    steps.push((member_step(server, member, change), By::Alone));
                }
                DiscordCommand::ChangeOverwrites { room, change } => {
                    let Some(was) = self.snapshot_overwrites(room) else {
                        continue;
                    };
                    let rights = match change {
                        OverwriteChange::Put(put) => copied_rights(&was, put, false),
                        OverwriteChange::Delete(id) => {
                            was.into_iter().filter(|known| known.id != *id).collect()
                        }
                        OverwriteChange::Sync(all) => all.clone(),
                    };
                    let step = PacedStep::Overwrites {
                        room: room.clone(),
                        rights,
                        replace: true,
                        expects: None,
                    };
                    steps.push((step, By::Permissions));
                }
                _ => {}
            }
        }
        let now = crate::clock::now_ms();
        let mut group = None;
        for (did, by) in steps {
            let Some((server, what, name, undo)) = self.undo_of(&did, before) else {
                continue;
            };
            let waiting = &mut self.mod_undo;
            // All of one action's changes are undone together.
            let group = *group.get_or_insert_with(|| waiting.group(&server, &what, now));
            // The same one asked for before: its answer never came, or it was
            // noted already.
            waiting.asked.retain(|asked| asked.change.did != did);
            if waiting.asked.len() >= WAITING {
                waiting.asked.pop_front();
            }
            waiting.asked.push_back(Asked {
                group,
                server,
                what,
                by,
                change: Change {
                    name,
                    did,
                    undo,
                    going: None,
                    undone: false,
                },
            });
        }
    }

    /// Discord took the changes in `went` and refused those in `failed`.
    pub(super) fn changes_made(&mut self, went: &[PacedStep], failed: &[PacedStep]) {
        let Some(me) = self.state.discord_user.clone() else {
            return;
        };
        let waiting = &mut self.mod_undo;
        let mut answers: Vec<(&PacedStep, bool)> = went
            .iter()
            .map(|step| (step, true))
            .chain(failed.iter().map(|step| (step, false)))
            .collect();
        // What undoes something first: what it put back is forgotten, what
        // it didn't can be undone again.
        for done in waiting.done.iter_mut().filter(|done| done.going()) {
            let changes = &mut done.changes;
            let mut from = 0;
            answers.retain(|(step, ok)| {
                let at = from_there(changes.len(), from, |at| {
                    changes[at].going.as_ref() == Some(*step)
                });
                let Some(at) = at else {
                    return true;
                };
                changes[at].going = None;
                changes[at].undone = *ok;
                from = at + 1;
                false
            });
        }
        waiting.drop_changes(|change| change.undone);
        for (step, ok) in answers {
            let at = waiting
                .asked
                .iter()
                .position(|asked| asked.by != By::Permissions && asked.change.did == *step);
            if let Some(asked) = at.and_then(|at| waiting.asked.remove(at))
                && ok
            {
                waiting.took(asked, &me);
            }
        }
    }

    /// Someone's ban was lifted, here or anywhere.
    pub(super) fn ban_lifted(&mut self, server: &str, user: &str) {
        self.mod_undo.lifted(&[(server, user)]);
    }

    /// Discord answered a bulk action on a server's members.
    pub(super) fn bulk_changes_made(
        &mut self,
        server: &str,
        action: &BulkAction,
        failed: &[String],
    ) {
        if self.mod_undo.asked.is_empty() {
            return;
        }
        let changes = bulk_changes(action);
        let (mut went, mut refused) = (Vec::new(), Vec::new());
        for asked in &self.mod_undo.asked {
            if let PacedStep::Member {
                server: of,
                user,
                change,
            } = &asked.change.did
                && of == server
                && changes.contains(change)
            {
                let to = if failed.contains(user) {
                    &mut refused
                } else {
                    &mut went
                };
                to.push(asked.change.did.clone());
            }
        }
        self.changes_made(&went, &refused);
    }

    /// Discord answered a change to a channel's permissions made in its
    /// settings.
    pub(super) fn rights_changed(&mut self, room: &str, took: bool) {
        let Some(me) = self.state.discord_user.clone() else {
            return;
        };
        let waiting = &mut self.mod_undo;
        let at = waiting.asked.iter().position(|asked| {
            asked.by == By::Permissions
                && matches!(&asked.change.did, PacedStep::Overwrites { room: of, .. } if of == room)
        });
        if let Some(asked) = at.and_then(|at| waiting.asked.remove(at))
            && took
        {
            waiting.took(asked, &me);
        }
    }

    /// No paced job goes on any more: what one stopped hadn't sent yet never
    /// goes, nor does what a later one took the place of.
    pub(super) fn jobs_over(&mut self) {
        self.mod_undo.asked.retain(|asked| asked.by != By::Job);
        self.mod_undo.undos_over();
    }

    /// Undoes one of them, with one change each for those that are still as
    /// it left them; the notice says why any other isn't, which is forgotten.
    /// Each is kept until Discord took its undo.
    fn undo_mod(&mut self, id: u64) -> Vec<Effect> {
        if !self.state.discord_online {
            self.state.notice = Some("Not undone: Discord isn't connected.".into());
            return vec![];
        }
        let me = self.state.discord_user.clone();
        let Some(at) =
            self.mod_undo.done.iter().position(|done| {
                done.id == id && Some(&done.account) == me.as_ref() && !done.going()
            })
        else {
            return vec![];
        };
        let changes = std::mem::take(&mut self.mod_undo.done[at].changes);
        // Asked for again just now, it's another action.
        self.mod_undo.latest = None;
        let (mut moves, mut members, mut channels) = (Vec::new(), Vec::new(), Vec::new());
        let mut refusal = None;
        let mut kept = Vec::with_capacity(changes.len());
        for mut change in changes {
            if let Err(why) = self.undoable(&change) {
                refusal = Some(why);
                continue;
            }
            let step = match &change.undo {
                // The timeout there was before is over by now too.
                PacedStep::Member {
                    server,
                    user,
                    change: MemberChange::Timeout { until_ms, reason },
                } if past(*until_ms) => {
                    let (until_ms, reason) = (None, reason.clone());
                    let end = MemberChange::Timeout { until_ms, reason };
                    member_step(server, user, end)
                }
                step => step.clone(),
            };
            change.going = Some(step.clone());
            kept.push(change);
            match step {
                PacedStep::Member {
                    server,
                    user,
                    change: change @ MemberChange::Move(_),
                } => moves.push(Effect::Backend(Command::Discord(DiscordCommand::Member {
                    server,
                    user,
                    change,
                }))),
                step @ PacedStep::Member { .. } => members.push(step),
                step => channels.push(step),
            }
        }
        if kept.is_empty() {
            self.mod_undo.done.remove(at);
        } else {
            let done = &mut self.mod_undo.done[at];
            done.changes = kept;
            done.name();
        }
        if let Some(why) = refusal {
            self.state.notice = Some(why.words().into());
        }
        let mut effects = if moves.is_empty() {
            vec![]
        } else {
            self.pace(moves)
        };
        if !members.is_empty() {
            effects.push(self.paced_job(PacedKind::Members, members));
        }
        if !channels.is_empty() {
            effects.push(self.paced_job(PacedKind::Channels, channels));
        }
        effects
    }

    /// What someone is called in the bar.
    #[cfg(feature = "discord")]
    fn undo_name(&self, guild: &str, user: &str) -> String {
        self.discord
            .as_ref()
            .and_then(|snapshot| snapshot.names.read().name(guild, user).map(str::to_owned))
            .or_else(|| self.state.person(user).map(|person| person.name))
            .unwrap_or_else(|| user.to_owned())
    }

    /// Someone's nickname as Discord has it, whatever this PC shows; none
    /// for someone it isn't known of.
    #[cfg(feature = "discord")]
    fn known_nickname(&self, guild: &str, user: &str) -> Option<String> {
        let names = self.discord.as_ref()?.names.read();
        names.shared_roles(guild, user)?;
        Some(
            names
                .discord_nickname(guild, user)
                .unwrap_or_default()
                .to_owned(),
        )
    }

    /// The voice channel someone is in, in a server, by its room id.
    #[cfg(feature = "discord")]
    fn seat_in(&self, guild: &str, user: &str) -> Option<String> {
        self.state
            .rooms
            .iter()
            .filter(|room| room.voice)
            .filter(|room| discord::parse_room(&room.id).is_some_and(|(of, _)| of == guild))
            .find(|room| room.people.iter().any(|person| person.id == user))
            .map(|room| room.id.clone())
    }

    /// The server a change is in, what it does, to whom, and the change that
    /// puts it back; none for one that changes nothing, can't be undone, or
    /// where what was there before isn't known.
    #[cfg(feature = "discord")]
    fn undo_of(
        &self,
        did: &PacedStep,
        before: &Before,
    ) -> Option<(String, ModWhat, String, PacedStep)> {
        let (server, user, change) = match did {
            PacedStep::Member {
                server,
                user,
                change,
            } => (server, user, change),
            PacedStep::Overwrites {
                room,
                rights,
                replace,
                ..
            } => {
                let was = self.snapshot_overwrites(room)?;
                let set = copied_rights(&was, rights, *replace);
                if same_rights(&was, &set) {
                    return None;
                }
                let (guild, _) = discord::parse_room(room)?;
                let undo = PacedStep::Overwrites {
                    room: room.clone(),
                    rights: was,
                    replace: true,
                    expects: Some(set),
                };
                let server = discord::server_id(guild);
                return Some((server, ModWhat::Rights, self.channel_title(room), undo));
            }
            PacedStep::Delete { .. } | PacedStep::Notify { .. } => return None,
        };
        let guild = discord::parse_server(server)?;
        let voice = self.voice_person_in_server(server, user);
        let (what, undo) = match change {
            MemberChange::Nickname(new) => {
                let was = self.known_nickname(guild, user).filter(|was| was != new)?;
                (ModWhat::Nickname, MemberChange::Nickname(was))
            }
            MemberChange::Role { role, add } => {
                // Not knowing what they had, an undo might take what they
                // had all along.
                let held = self.known_roles(server, user)?;
                if held.contains(role) == *add {
                    return None;
                }
                let name = self
                    .server_roles(server)
                    .into_iter()
                    .find(|known| known.id == *role)
                    .map_or_else(|| role.clone(), |known| known.name);
                let what = if *add {
                    ModWhat::RoleGiven(name)
                } else {
                    ModWhat::RoleTaken(name)
                };
                let role = role.clone();
                (what, MemberChange::Role { role, add: !add })
            }
            MemberChange::Timeout {
                until_ms: Some(_), ..
            } => (
                ModWhat::TimedOut,
                timeout(self.timed_out_until(server, user)),
            ),
            MemberChange::Timeout { until_ms: None, .. } => {
                let end = before.0.or_else(|| self.timed_out_until(server, user))?;
                (ModWhat::TimeoutEnded, timeout(Some(end)))
            }
            MemberChange::ServerMute(on) => {
                if voice.is_some_and(|person| person.server_muted == *on) {
                    return None;
                }
                (ModWhat::Muted(*on), MemberChange::ServerMute(!on))
            }
            MemberChange::ServerDeafen(on) => {
                if voice.is_some_and(|person| person.server_deafened == *on) {
                    return None;
                }
                (ModWhat::Deafened(*on), MemberChange::ServerDeafen(!on))
            }
            MemberChange::Move(Some(to)) => {
                let from = self.seat_in(guild, user).filter(|from| from != to)?;
                let to = self.channel_title(to);
                (ModWhat::Moved(to), MemberChange::Move(Some(from)))
            }
            // Only a member's: someone else may have banned one who isn't,
            // and Discord takes a second ban without a word.
            MemberChange::Ban { reason, .. } => {
                let names = self.discord.as_ref()?.names.read();
                names.shared_roles(guild, user)?;
                let reason = reason.clone();
                (ModWhat::Banned, MemberChange::Unban { reason })
            }
            MemberChange::Move(None) | MemberChange::Kick { .. } | MemberChange::Unban { .. } => {
                return None;
            }
        };
        Some((
            server.clone(),
            what,
            self.undo_name(guild, user),
            member_step(server, user, undo),
        ))
    }

    #[cfg(not(feature = "discord"))]
    fn undo_of(&self, _: &PacedStep, _: &Before) -> Option<(String, ModWhat, String, PacedStep)> {
        None
    }

    /// Whether a change may be put back now: this account still may, and
    /// nobody changed it to something else since. One Discord hasn't told
    /// of yet still shows as before it.
    #[cfg(feature = "discord")]
    fn undoable(&self, change: &Change) -> Result<(), Refusal> {
        let allowed = |may: bool| {
            if may {
                Ok(())
            } else {
                Err(Refusal::NotAllowed)
            }
        };
        let unchanged = |same: bool| if same { Ok(()) } else { Err(Refusal::Changed) };
        let (server, user, did, undo) = match (&change.did, &change.undo) {
            (
                PacedStep::Member {
                    server,
                    user,
                    change: did,
                },
                PacedStep::Member { change: undo, .. },
            ) => (server.as_str(), user.as_str(), did, undo),
            (
                PacedStep::Overwrites {
                    rights, replace, ..
                },
                PacedStep::Overwrites {
                    room, rights: was, ..
                },
            ) => {
                allowed(self.may(room, Permission::ManageRoles))?;
                let now = self.snapshot_overwrites(room).ok_or(Refusal::Changed)?;
                let set = copied_rights(was, rights, *replace);
                return unchanged(same_rights(&now, &set) || same_rights(&now, was));
            }
            _ => return Err(Refusal::Changed),
        };
        let guild = discord::parse_server(server).ok_or(Refusal::Changed)?;
        match (did, undo) {
            (MemberChange::Role { role, .. }, _) => allowed(self.may_grant(server, role)),
            (MemberChange::Nickname(new), MemberChange::Nickname(old)) => {
                allowed(self.may_rename(server, user))?;
                let now = self.known_nickname(guild, user);
                unchanged(now.is_none_or(|now| now == *new || now == *old))
            }
            (
                MemberChange::Timeout { until_ms: set, .. },
                MemberChange::Timeout { until_ms: was, .. },
            ) => {
                allowed(
                    self.may_moderate(server, user, Permission::Moderate)
                        && !self.is_admin(server, user),
                )?;
                if set.is_none() && past(*was) {
                    return Err(Refusal::Over);
                }
                let now = self.timed_out_until(server, user);
                unchanged(same_end(now, *set) || same_end(now, *was))
            }
            (MemberChange::ServerMute(_) | MemberChange::ServerDeafen(_), _) => {
                let room = self.seat_in(guild, user).ok_or(Refusal::NotInVoice)?;
                let needed = match did {
                    MemberChange::ServerMute(_) => Permission::MuteMembers,
                    _ => Permission::DeafenMembers,
                };
                allowed(self.may(&room, needed))
            }
            (MemberChange::Move(Some(to)), MemberChange::Move(Some(from))) => {
                let room = self.seat_in(guild, user).ok_or(Refusal::NotInVoice)?;
                unchanged(room == *to || room == *from)?;
                let targets = self.move_targets(&room, user);
                allowed(room == *from || targets.iter().any(|(target, _)| target == from))
            }
            (MemberChange::Ban { .. }, MemberChange::Unban { .. }) => {
                allowed(self.may(server, Permission::Ban))
            }
            _ => Err(Refusal::Changed),
        }
    }

    #[cfg(not(feature = "discord"))]
    fn undoable(&self, _: &Change) -> Result<(), Refusal> {
        Err(Refusal::NotAllowed)
    }
}
