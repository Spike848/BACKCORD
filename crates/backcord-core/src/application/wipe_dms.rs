//! Delete all DMs, in Bulk Actions: every message this account sent in any
//! DM or group, open or closed, blocked people's too. It goes through many
//! chats at once (`discord_text/wipe_dms.rs`), keeping those left, so it
//! goes on at the next start. See "Delete all DMs" in
//! docs/discord/messages.md.

use std::collections::{HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::*;

/// Why a run waits: another BACKCORD on this account is at it. Stop still
/// ends that one.
pub const WIPE_ELSEWHERE: &str = "Another BACKCORD window is doing this.";

/// What a chat window says when asked to delete: it closes too soon for it,
/// and the main window has the run.
pub(super) const MAIN_WINDOW: &str = "Do this in BACKCORD's main window.";

/// A chat to go through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WipeTarget {
    /// A DM or group, by its channel id.
    Channel(String),
    /// The DM with a user, by their id, opened to find it.
    User(String),
}

/// A run: the chats left and how it went so far, as it's kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WipeQueue {
    /// Which run it is, among this session's.
    #[serde(skip)]
    pub run: u64,
    /// It was read from disk, where it is unless it's been stopped since.
    #[serde(skip)]
    pub resumed: bool,
    /// Whose messages it deletes.
    pub user: String,
    pub total: usize,
    pub left: VecDeque<WipeTarget>,
    pub deleted: u32,
    /// Messages Discord wouldn't delete.
    pub kept: u32,
    /// The channels gone through, so one found twice goes once.
    pub seen: Vec<String>,
    /// The DMs opened, by user and channel, to close again.
    #[serde(rename = "open", default)]
    pub opened: Vec<(String, String)>,
    /// The channels still to look at for closed DMs; none before it asked
    /// for them.
    #[serde(default)]
    pub look: Option<VecDeque<String>>,
    /// The chats Discord refused.
    pub missed: Vec<WipeTarget>,
}

/// How a run goes, as the worker tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WipeReport {
    pub run: u64,
    pub total: usize,
    pub done: usize,
    /// The channels still to look at for closed DMs.
    pub looking: usize,
    pub deleted: u32,
    pub kept: u32,
    pub missed: Vec<WipeTarget>,
    pub ended: bool,
    /// It was told to stop, here or in another window.
    pub stopped: bool,
    /// Why it stopped early, if it did; the chats left are kept.
    pub error: Option<String>,
}

/// Delete all DMs going on, or how the last run ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WipeDms {
    /// Which run it is: another's reports, still ending, aren't its own.
    pub run: u64,
    /// Whose messages it deletes.
    pub user: String,
    pub total: usize,
    pub done: usize,
    /// The channels still to look at for closed DMs.
    pub looking: usize,
    pub deleted: u32,
    pub kept: u32,
    /// The names of the chats Discord refused, or their ids.
    pub missed: Vec<String>,
    /// Left by an earlier session, which its first word tells.
    pub resumed: bool,
    /// Asked to stop, which it does after the deletions going on.
    pub stopping: bool,
    pub ended: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WipeInput {
    Start,
    /// Stop it, and forget the chats left; a paused one too.
    Stop,
    /// Go on with a paused one.
    Resume,
}

/// The run `user`'s last session left, if it left chats.
fn saved(user: &str) -> Option<WipeQueue> {
    #[cfg(feature = "discord")]
    let kept = {
        use backcord_discord::wipe_queue::{Files, Job};
        Files::of(Job::Dms).read(user)
    };
    #[cfg(not(feature = "discord"))]
    let kept: Option<Vec<u8>> = None;
    serde_json::from_slice::<WipeQueue>(&kept?)
        .ok()
        .filter(|queue| {
            let looking = queue.look.as_ref().is_none_or(|look| !look.is_empty());
            queue.user == user && (looking || !queue.left.is_empty())
        })
}

/// Stops `user`'s run at once, beside the command that does: the backend may
/// be gone, or starting again, while the run goes on.
#[cfg(feature = "discord")]
pub(super) fn stop_now(user: &str, keep: bool) {
    crate::discord_text::stop_wipe_dms(user, keep);
}

#[cfg(not(feature = "discord"))]
pub(super) fn stop_now(_: &str, _: bool) {}

impl WipeDms {
    pub fn running(&self) -> bool {
        !self.ended
    }

    /// Whether it stopped early, with chats left to go on with.
    pub fn paused(&self) -> bool {
        self.ended && self.error.is_some()
    }
}

impl AppState {
    /// The chats Delete all DMs goes through: the DMs and groups open, the
    /// closed ones a data package listed, then the DMs with people blocked
    /// and friends that aren't open. The run finds more closed ones itself.
    pub fn wipe_targets(&self) -> Vec<WipeTarget> {
        let mut channels = HashSet::new();
        let mut people = HashSet::new();
        let mut targets = Vec::new();
        let open = self
            .rooms
            .iter()
            .filter(|room| room.direct && !room.request && room.network == Network::Discord);
        for room in open {
            if let Some((_, channel)) = crate::discord::parse_room(&room.id)
                && channels.insert(channel)
            {
                targets.push(WipeTarget::Channel(channel.to_owned()));
                people.extend(room.person.as_deref().map(str::to_owned));
            }
        }
        for dm in &self.dm_package {
            people.extend(dm.people.iter().cloned());
            if channels.insert(&dm.channel) {
                targets.push(WipeTarget::Channel(dm.channel.clone()));
            }
        }
        let blocked = self.discord_blocked.iter().map(|blocked| &blocked.id);
        for user in blocked.chain(self.friends.iter().map(|friend| &friend.id)) {
            if people.insert(user.clone()) {
                targets.push(WipeTarget::User(user.clone()));
            }
        }
        targets
    }

    /// A chat's name, or its id when BACKCORD doesn't know it.
    fn wipe_name(&self, target: &WipeTarget) -> String {
        match target {
            WipeTarget::Channel(id) => self
                .rooms
                .iter()
                .find(|room| {
                    room.direct
                        && crate::discord::parse_room(&room.id)
                            .is_some_and(|(_, channel)| channel == id)
                })
                .map(|room| room.name.clone())
                .unwrap_or_else(|| id.clone()),
            WipeTarget::User(id) => self
                .friends
                .iter()
                .find(|friend| friend.id == *id)
                .map(|friend| friend.name.clone())
                .or_else(|| {
                    self.discord_blocked
                        .iter()
                        .find(|blocked| blocked.id == *id)
                        .map(|blocked| blocked.name.clone())
                })
                .unwrap_or_else(|| id.clone()),
        }
    }
}

impl Application {
    pub(super) fn wipe_dms(&mut self, input: WipeInput) -> Vec<Effect> {
        match input {
            WipeInput::Start => {
                let running = self.state.wipe_dms.as_ref().is_some_and(WipeDms::running);
                if running || self.state.preview || !self.state.discord_online {
                    return vec![];
                }
                if scheduled::chat_window() {
                    self.state.notice = Some(MAIN_WINDOW.into());
                    return vec![];
                }
                let Some(user) = self.state.discord_user.clone() else {
                    return vec![];
                };
                // A paused run's chats come first: a package read then may
                // not be read now, and this run's are saved over them.
                let (mut left, opened) = saved(&user)
                    .map(|queue| (queue.left, queue.opened))
                    .unwrap_or_default();
                for target in self.state.wipe_targets() {
                    if !left.contains(&target) {
                        left.push_back(target);
                    }
                }
                self.start_wipe(WipeQueue {
                    user,
                    total: left.len(),
                    left,
                    opened,
                    ..WipeQueue::default()
                })
            }
            WipeInput::Stop => {
                let Some(wipe) = self
                    .state
                    .wipe_dms
                    .as_mut()
                    .filter(|wipe| wipe.paused() || (wipe.running() && !wipe.stopping))
                else {
                    return vec![];
                };
                let user = wipe.user.clone();
                if wipe.paused() {
                    self.state.wipe_dms = None;
                } else {
                    wipe.stopping = true;
                }
                stop_now(&user, false);
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::StopWipeDms { user, keep: false },
                ))]
            }
            WipeInput::Resume => {
                self.wipe_asked = None;
                self.resume_wipe()
            }
        }
    }

    fn start_wipe(&mut self, mut queue: WipeQueue) -> Vec<Effect> {
        self.wipe_run += 1;
        queue.run = self.wipe_run;
        self.state.wipe_dms = Some(WipeDms {
            run: queue.run,
            user: queue.user.clone(),
            total: queue.total,
            done: queue.total.saturating_sub(queue.left.len()),
            deleted: queue.deleted,
            kept: queue.kept,
            resumed: queue.resumed,
            ..WipeDms::default()
        });
        vec![Effect::Backend(Command::Discord(DiscordCommand::WipeDms(
            Box::new(queue),
        )))]
    }

    /// Goes on with the run this account's last session left, once each
    /// time it connects.
    pub(super) fn resume_wipe(&mut self) -> Vec<Effect> {
        if self.state.preview
            || !self.state.discord_online
            || self.state.discord_user.is_none()
            || self.wipe_asked == self.state.discord_user
            || scheduled::chat_window()
        {
            return vec![];
        }
        self.wipe_asked.clone_from(&self.state.discord_user);
        let user = self.state.discord_user.clone().unwrap_or_default();
        if self.state.wipe_dms.as_ref().is_some_and(WipeDms::running) {
            return vec![];
        }
        let Some(mut queue) = saved(&user) else {
            // Another window's, which ended or was stopped.
            self.state
                .wipe_dms
                .take_if(|wipe| wipe.error.as_deref() == Some(WIPE_ELSEWHERE));
            return vec![];
        };
        queue.resumed = true;
        self.start_wipe(queue)
    }

    /// No word of the run can come: the backend stopped. The chats left are
    /// kept, and it goes on once connected again.
    pub(super) fn wipe_stopped(&mut self) {
        self.wipe_asked = None;
        if let Some(wipe) = self.state.wipe_dms.as_mut().filter(|wipe| wipe.running()) {
            wipe.ended = true;
            wipe.error = Some(STOPPED.into());
        }
    }

    pub(super) fn wiped_dms(&mut self, report: WipeReport) {
        let missed: Vec<String> = report
            .missed
            .iter()
            .map(|target| self.state.wipe_name(target))
            .collect();
        let Some(wipe) = self
            .state
            .wipe_dms
            .as_mut()
            .filter(|wipe| wipe.running() && wipe.run == report.run)
        else {
            return;
        };
        wipe.total = report.total;
        wipe.done = report.done;
        wipe.looking = report.looking;
        wipe.deleted = wipe.deleted.max(report.deleted);
        wipe.kept = report.kept;
        wipe.missed = missed;
        if !report.ended {
            if std::mem::take(&mut wipe.resumed) {
                self.state.notice = Some("Delete all DMs goes on from where it stopped.".into());
            }
            return;
        }
        wipe.ended = true;
        wipe.stopping |= report.stopped;
        wipe.error = report.error;
        if wipe.error.as_deref() == Some(WIPE_ELSEWHERE) {
            return;
        }
        let deleted = wipe.deleted;
        self.state.notice = Some(if wipe.error.is_some() {
            format!("Delete all DMs paused: {deleted} messages deleted")
        } else if wipe.stopping {
            format!("Delete all DMs stopped: {deleted} messages deleted")
        } else {
            format!("Delete all DMs done: {deleted} messages deleted")
        });
    }
}
