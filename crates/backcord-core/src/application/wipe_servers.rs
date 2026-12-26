//! Delete my messages in servers, in Bulk Actions: the messages this
//! account sent in the servers picked, those its filters take. It counts
//! them first, and starts only for just what was counted. It goes through a
//! server at a time (`discord_text/wipe_servers.rs`), keeping those left, so
//! it goes on at the next start. See "Delete my messages in servers" in
//! docs/discord/messages.md.

use std::collections::VecDeque;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::{
    wipe_dms::{MAIN_WINDOW, WIPE_ELSEWHERE},
    *,
};

/// How long the words typed may be; Discord's search takes no more.
const MOST_WORDS: usize = 200;

/// Which messages go, as chosen when they were counted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerFilter {
    /// In Unix ms: the first moment whose messages go, if there's one.
    pub from_ms: Option<u64>,
    /// The first whose messages stay: the count's own at the latest.
    pub before_ms: u64,
    pub words: Vec<String>,
    pub files: bool,
    pub links: bool,
    pub skip_pinned: bool,
}

/// Why a server wasn't gone through, or not whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MissedWhy {
    /// Discord wouldn't let its messages be searched.
    Refused,
    /// Discord kept failing on it.
    Failing,
    /// Discord wouldn't delete some of them.
    Messages,
    /// Discord's search hasn't got all of them.
    Incomplete,
    /// Discord's search has none of them yet.
    Indexing,
    /// Another deletion was going on in it.
    Busy,
}

/// A place a run didn't finish: ids as the worker tells it, names as the
/// window shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerMiss {
    pub server: String,
    /// The channels whose messages Discord wouldn't delete.
    #[serde(default)]
    pub channels: Vec<String>,
    /// How many of them.
    #[serde(default)]
    pub messages: u32,
    pub why: MissedWhy,
}

/// A server counted, and so one a run may go through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountedServer {
    pub server: String,
    /// The first message id that stays: the one after the newest the count
    /// found, so a clock that runs ahead reaches nothing sent since.
    pub before_id: u64,
}

/// A run: the servers left, what goes and how it went so far, as it's kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerQueue {
    /// Which run it is, among this session's.
    #[serde(skip)]
    pub run: u64,
    /// It was read from disk, where it is unless it's been stopped since.
    #[serde(skip)]
    pub resumed: bool,
    /// Whose messages it deletes.
    pub user: String,
    pub filter: ServerFilter,
    pub total: usize,
    pub left: VecDeque<CountedServer>,
    pub deleted: u32,
    /// Messages Discord wouldn't delete.
    pub refused: u32,
    pub missed: Vec<ServerMiss>,
}

/// What's to count. A run then takes its filter, and of its servers those
/// counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerPlan {
    pub user: String,
    pub servers: Vec<String>,
    pub filter: ServerFilter,
}

/// How a count goes, as the worker tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerCounts {
    /// Which count it is.
    pub ask: u64,
    /// The servers counted so far.
    pub done: usize,
    pub messages: u64,
    /// There may be more than Discord's search has.
    pub incomplete: bool,
    /// Those with a message found, which are all a run goes through.
    pub counted: Vec<CountedServer>,
    /// The servers that couldn't be counted, which a run leaves out.
    pub missed: Vec<ServerMiss>,
    pub ended: bool,
    pub error: Option<String>,
}

/// How a run goes, as the worker tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerReport {
    pub run: u64,
    pub total: usize,
    pub done: usize,
    pub deleted: u32,
    pub refused: u32,
    pub missed: Vec<ServerMiss>,
    pub ended: bool,
    /// It was told to stop, here or in another window.
    pub stopped: bool,
    /// Why it stopped early, if it did; the servers left are kept.
    pub error: Option<String>,
}

/// A run going on, or how the last one ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServersRun {
    /// Which run it is: another's reports, still ending, aren't its own.
    pub run: u64,
    pub user: String,
    pub total: usize,
    pub done: usize,
    pub deleted: u32,
    pub refused: u32,
    pub missed: Vec<ServerMiss>,
    /// Left by an earlier session, which its first word tells.
    pub resumed: bool,
    /// Asked to stop, which it does after the deletion going on.
    pub stopping: bool,
    pub ended: bool,
    pub error: Option<String>,
}

impl ServersRun {
    pub fn running(&self) -> bool {
        !self.ended
    }

    /// Whether it stopped early, with servers left to go on with.
    pub fn paused(&self) -> bool {
        self.ended && self.error.is_some()
    }
}

/// Bulk Actions' form for it, the count, and the run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServersWipe {
    /// The servers ticked.
    pub picked: Vec<String>,
    /// The first and last day, as typed: 2026-12-31, or nothing.
    pub from: String,
    pub to: String,
    pub words: String,
    pub files: bool,
    pub links: bool,
    /// Pinned messages go too.
    pub pinned_too: bool,
    /// What's being counted, or was.
    plan: Option<ServerPlan>,
    /// How the count goes, or went; none once anything above changes.
    pub count: Option<ServerCounts>,
    pub run: Option<ServersRun>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerWipeInput {
    /// Tick a server, or not.
    Pick(String),
    /// Tick them all, or none.
    All(bool),
    From(String),
    To(String),
    Words(String),
    Files(bool),
    Links(bool),
    PinnedToo(bool),
    Count,
    /// Delete what was just counted.
    Start,
    /// Stop the count, or the run and forget the servers left; a paused one
    /// too.
    Stop,
    /// Go on with a paused one.
    Resume,
}

/// The day `typed` names, none when nothing is typed. Only year first, as
/// any other way of writing a day has two readings.
fn day(typed: &str) -> Result<Option<NaiveDate>, &'static str> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    if typed.len() != 10 {
        return Err(BAD_DAY);
    }
    NaiveDate::parse_from_str(typed, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| BAD_DAY)
}

const BAD_DAY: &str = "Write days as 2026-12-31.";

/// When `day` starts on this computer's clock, in Unix ms: its first hour
/// there is, where the clocks change at midnight.
fn day_starts(day: NaiveDate) -> Result<u64, &'static str> {
    (0..24)
        .find_map(|hour| {
            day.and_hms_opt(hour, 0, 0)?
                .and_local_timezone(chrono::Local)
                .earliest()
        })
        .and_then(|start| u64::try_from(start.timestamp_millis()).ok())
        .ok_or(BAD_DAY)
}

/// The run kept in `bytes`, if it's `user`'s and has servers left.
fn kept_for(user: &str, bytes: &[u8]) -> Option<ServerQueue> {
    serde_json::from_slice::<ServerQueue>(bytes)
        .ok()
        .filter(|queue| queue.user == user && !queue.left.is_empty())
}

fn saved(user: &str) -> Option<ServerQueue> {
    #[cfg(feature = "discord")]
    let kept = {
        use backcord_discord::wipe_queue::{Files, Job};
        Files::of(Job::Servers).read(user)
    };
    #[cfg(not(feature = "discord"))]
    let kept: Option<Vec<u8>> = None;
    kept_for(user, &kept?)
}

/// Stops `user`'s run at once, beside the command that does: the backend may
/// be gone, or starting again, while the run goes on.
#[cfg(feature = "discord")]
pub(super) fn stop_now(user: &str, keep: bool) {
    crate::discord_text::stop_wipe_servers(user, keep);
}

#[cfg(not(feature = "discord"))]
pub(super) fn stop_now(_: &str, _: bool) {}

impl ServersWipe {
    /// What the form asks for at `now`, or why it can't be read: a day that
    /// isn't one never stands for "any day".
    fn filter(&self, now: u64) -> Result<ServerFilter, &'static str> {
        let from_ms = day(&self.from)?.map(day_starts).transpose()?;
        let before_ms = match day(&self.to)? {
            // The last day goes whole.
            Some(last) => day_starts(last.succ_opt().ok_or(BAD_DAY)?)?.min(now),
            None => now,
        };
        if from_ms.is_some_and(|from| from >= before_ms) {
            return Err("There's no time between those days.");
        }
        Ok(ServerFilter {
            from_ms,
            before_ms,
            words: self.words.split_whitespace().map(str::to_owned).collect(),
            files: self.files,
            links: self.links,
            skip_pinned: !self.pinned_too,
        })
    }

    /// What's wrong with the days typed, to say under them.
    pub fn problem(&self) -> Option<&'static str> {
        self.filter(crate::clock::now_ms()).err()
    }

    pub fn counting(&self) -> bool {
        self.count.as_ref().is_some_and(|count| !count.ended)
    }

    /// How many servers the count goes through.
    pub fn to_count(&self) -> usize {
        self.plan.as_ref().map_or(0, |plan| plan.servers.len())
    }

    /// Whether a count ended with something to delete.
    pub fn ready(&self) -> bool {
        self.plan.is_some()
            && self.count.as_ref().is_some_and(|count| {
                count.ended
                    && count.error.is_none()
                    && count.messages > 0
                    && !count.counted.is_empty()
            })
    }

    /// Whether a run is going on, or paused.
    pub fn busy(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| run.running() || run.paused())
    }
}

impl AppState {
    /// The servers it can go through.
    pub fn servers_to_wipe(&self) -> impl Iterator<Item = &ChatServer> {
        self.servers
            .iter()
            .map(|server| &**server)
            .filter(|server| server.discord)
    }
}

impl Application {
    pub(super) fn wipe_servers(&mut self, input: ServerWipeInput) -> Vec<Effect> {
        let form = &mut self.state.wipe_servers;
        match input {
            ServerWipeInput::Pick(server) => {
                if form.picked.contains(&server) {
                    form.picked.retain(|picked| *picked != server);
                } else {
                    form.picked.push(server);
                }
            }
            ServerWipeInput::All(on) => {
                let all: Vec<String> = self
                    .state
                    .servers_to_wipe()
                    .filter(|_| on)
                    .map(|server| server.id.clone())
                    .collect();
                self.state.wipe_servers.picked = all;
            }
            ServerWipeInput::From(typed) => form.from = typed,
            ServerWipeInput::To(typed) => form.to = typed,
            ServerWipeInput::Words(typed) => {
                form.words = typed.chars().take(MOST_WORDS).collect();
            }
            ServerWipeInput::Files(on) => form.files = on,
            ServerWipeInput::Links(on) => form.links = on,
            ServerWipeInput::PinnedToo(on) => form.pinned_too = on,
            ServerWipeInput::Count => return self.count_in_servers(),
            ServerWipeInput::Start => return self.start_counted(),
            ServerWipeInput::Stop => return self.stop_in_servers(),
            ServerWipeInput::Resume => {
                self.servers_asked = None;
                return self.resume_in_servers();
            }
        }
        // What was counted isn't what's asked for any more.
        self.forget_server_count()
    }

    /// Forgets the count, stopping one going on.
    pub(super) fn forget_server_count(&mut self) -> Vec<Effect> {
        let form = &mut self.state.wipe_servers;
        let counting = form.counting();
        form.plan = None;
        form.count = None;
        if counting {
            #[cfg(feature = "discord")]
            crate::discord_text::stop_server_count();
            vec![Effect::Backend(Command::Discord(
                DiscordCommand::StopCountInServers,
            ))]
        } else {
            vec![]
        }
    }

    fn count_in_servers(&mut self) -> Vec<Effect> {
        if self.state.preview
            || !self.state.discord_online
            || self.state.wipe_servers.busy()
            || self.state.wipe_servers.counting()
        {
            return vec![];
        }
        if scheduled::chat_window() {
            self.state.notice = Some(MAIN_WINDOW.into());
            return vec![];
        }
        if backcord_discord::botlogin::active() {
            self.state.notice = Some("Bots can't search messages.".into());
            return vec![];
        }
        let Some(user) = self.state.discord_user.clone() else {
            return vec![];
        };
        let picked = &self.state.wipe_servers.picked;
        let servers: Vec<String> = self
            .state
            .servers_to_wipe()
            .filter(|server| picked.contains(&server.id))
            .map(|server| server.id.clone())
            .collect();
        let Ok(filter) = self.state.wipe_servers.filter(crate::clock::now_ms()) else {
            return vec![];
        };
        if servers.is_empty() {
            return vec![];
        }
        self.servers_run += 1;
        let ask = self.servers_run;
        let plan = ServerPlan {
            user,
            servers,
            filter,
        };
        let form = &mut self.state.wipe_servers;
        form.plan = Some(plan.clone());
        form.count = Some(ServerCounts {
            ask,
            ..ServerCounts::default()
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::CountInServers {
                ask,
                plan: Box::new(plan),
            },
        ))]
    }

    /// Starts deleting just what the last count was of.
    fn start_counted(&mut self) -> Vec<Effect> {
        let form = &mut self.state.wipe_servers;
        if self.state.preview || !self.state.discord_online || form.busy() || !form.ready() {
            return vec![];
        }
        let (Some(count), Some(plan)) = (
            form.count.take(),
            form.plan
                .take()
                .filter(|plan| Some(&plan.user) == self.state.discord_user.as_ref()),
        ) else {
            return vec![];
        };
        self.start_in_servers(ServerQueue {
            user: plan.user,
            filter: plan.filter,
            total: count.counted.len(),
            left: count.counted.into(),
            ..ServerQueue::default()
        })
    }

    fn start_in_servers(&mut self, mut queue: ServerQueue) -> Vec<Effect> {
        self.servers_run += 1;
        queue.run = self.servers_run;
        let missed = queue
            .missed
            .iter()
            .map(|miss| self.miss_named(miss))
            .collect();
        self.state.wipe_servers.run = Some(ServersRun {
            run: queue.run,
            user: queue.user.clone(),
            total: queue.total,
            done: queue.total.saturating_sub(queue.left.len()),
            deleted: queue.deleted,
            refused: queue.refused,
            missed,
            resumed: queue.resumed,
            ..ServersRun::default()
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::WipeServers(Box::new(queue)),
        ))]
    }

    fn stop_in_servers(&mut self) -> Vec<Effect> {
        if self.state.wipe_servers.counting() {
            return self.forget_server_count();
        }
        let form = &mut self.state.wipe_servers;
        let Some(run) = form
            .run
            .as_mut()
            .filter(|run| run.paused() || (run.running() && !run.stopping))
        else {
            return vec![];
        };
        let user = run.user.clone();
        if run.paused() {
            form.run = None;
        } else {
            run.stopping = true;
        }
        stop_now(&user, false);
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::StopWipeServers { user, keep: false },
        ))]
    }

    /// Goes on with the run this account's last session left, once each
    /// time it connects.
    pub(super) fn resume_in_servers(&mut self) -> Vec<Effect> {
        if self.state.preview
            || !self.state.discord_online
            || self.state.discord_user.is_none()
            || self.servers_asked == self.state.discord_user
            || scheduled::chat_window()
        {
            return vec![];
        }
        self.servers_asked.clone_from(&self.state.discord_user);
        let user = self.state.discord_user.clone().unwrap_or_default();
        let run = self.state.wipe_servers.run.as_ref();
        if run.is_some_and(ServersRun::running) {
            return vec![];
        }
        let paused = run.is_some_and(ServersRun::paused);
        let Some(mut queue) = saved(&user) else {
            if paused {
                self.state.wipe_servers.run = None;
                self.state.notice =
                    Some("Nothing was kept to go on with. Count the messages again.".into());
            }
            return vec![];
        };
        queue.resumed = true;
        let mut effects = self.forget_server_count();
        effects.extend(self.start_in_servers(queue));
        effects
    }

    /// No word of the count or the run can come: the backend stopped. The
    /// servers left are kept, and it goes on once connected again.
    pub(super) fn servers_stopped(&mut self) {
        self.servers_asked = None;
        let form = &mut self.state.wipe_servers;
        if form.counting() {
            form.plan = None;
            form.count = None;
        }
        if let Some(run) = form.run.as_mut().filter(|run| run.running()) {
            run.ended = true;
            run.error = Some(STOPPED.into());
        }
    }

    pub(super) fn counted_in_servers(&mut self, mut counts: ServerCounts) {
        counts.missed = counts
            .missed
            .iter()
            .map(|miss| self.miss_named(miss))
            .collect();
        let form = &mut self.state.wipe_servers;
        if let Some(count) = form
            .count
            .as_mut()
            .filter(|count| !count.ended && count.ask == counts.ask)
        {
            *count = counts;
        }
    }

    pub(super) fn wiped_servers(&mut self, report: ServerReport) {
        let missed = report
            .missed
            .iter()
            .map(|miss| self.miss_named(miss))
            .collect();
        let Some(run) = self
            .state
            .wipe_servers
            .run
            .as_mut()
            .filter(|run| run.running() && run.run == report.run)
        else {
            return;
        };
        run.total = report.total;
        run.done = report.done;
        run.deleted = run.deleted.max(report.deleted);
        run.refused = report.refused;
        run.missed = missed;
        if !report.ended {
            if std::mem::take(&mut run.resumed) {
                self.state.notice =
                    Some("Delete my messages in servers goes on from where it stopped.".into());
            }
            return;
        }
        run.ended = true;
        run.stopping |= report.stopped;
        run.error = report.error;
        if run.error.as_deref() == Some(WIPE_ELSEWHERE) {
            return;
        }
        let deleted = run.deleted;
        self.state.notice = Some(if run.error.is_some() {
            format!("Delete my messages in servers paused: {deleted} messages deleted")
        } else if run.stopping {
            format!("Delete my messages in servers stopped: {deleted} messages deleted")
        } else {
            format!("Delete my messages in servers done: {deleted} messages deleted")
        });
    }

    /// `miss` with the names of its server and channels, or their ids when
    /// BACKCORD doesn't know them.
    fn miss_named(&self, miss: &ServerMiss) -> ServerMiss {
        let name = self.state.place_name(&miss.server);
        ServerMiss {
            server: if name.is_empty() {
                miss.server.clone()
            } else {
                name
            },
            channels: miss
                .channels
                .iter()
                .map(|channel| {
                    self.channel_in(&miss.server, channel)
                        .unwrap_or_else(|| channel.clone())
                })
                .collect(),
            ..miss.clone()
        }
    }

    #[cfg(feature = "discord")]
    fn channel_in(&self, server: &str, channel: &str) -> Option<String> {
        let guild = crate::discord::parse_server(server)?;
        let snapshot = self.discord.as_ref()?;
        let server = snapshot.servers.iter().find(|server| server.id == guild)?;
        server
            .text_channels
            .iter()
            .chain(&server.voice_channels)
            .chain(&server.threads)
            .find(|listed| listed.id == channel)
            .map(|listed| listed.name.clone())
    }

    #[cfg(not(feature = "discord"))]
    fn channel_in(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(from: &str, to: &str) -> ServersWipe {
        ServersWipe {
            from: from.into(),
            to: to.into(),
            ..ServersWipe::default()
        }
    }

    #[test]
    fn a_day_that_is_not_one_never_means_any_day() {
        let now = crate::clock::now_ms();
        for typed in [
            "31/12/2020",
            "2020-13-01",
            "2020-1-1",
            "yesterday",
            "20201231",
        ] {
            assert!(form(typed, "").filter(now).is_err(), "{typed}");
            assert!(form("", typed).filter(now).is_err(), "{typed}");
        }
        let any = form(" ", "").filter(now).unwrap();
        assert_eq!((any.from_ms, any.before_ms), (None, now));
        assert!(any.skip_pinned, "pinned messages stay unless asked");
    }

    #[test]
    fn the_last_day_goes_whole_and_never_past_the_count() {
        let now = crate::clock::now_ms();
        let one = form("2020-06-10", "2020-06-10").filter(now).unwrap();
        let day = one.before_ms - one.from_ms.unwrap();
        // 23 to 25 hours, where the clocks change.
        assert!((23 * 3_600_000..=25 * 3_600_000).contains(&day));
        assert_eq!(form("", "2999-01-01").filter(now).unwrap().before_ms, now);
        assert!(form("2020-06-11", "2020-06-10").filter(now).is_err());
        assert!(form("2999-01-01", "").filter(now).is_err());
    }

    #[test]
    fn a_kept_run_is_its_accounts_only() {
        let queue = ServerQueue {
            user: "1".into(),
            total: 2,
            left: [CountedServer {
                server: "discord:10".into(),
                before_id: 7,
            }]
            .into(),
            ..ServerQueue::default()
        };
        let bytes = serde_json::to_vec(&queue).unwrap();
        assert_eq!(kept_for("1", &bytes), Some(queue.clone()));
        assert_eq!(kept_for("2", &bytes), None);
        let done = ServerQueue {
            left: VecDeque::new(),
            ..queue
        };
        assert_eq!(kept_for("1", &serde_json::to_vec(&done).unwrap()), None);
    }
}
