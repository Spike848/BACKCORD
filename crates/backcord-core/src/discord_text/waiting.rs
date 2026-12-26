//! The messages waiting to be sent: those with no connection, those behind
//! one, and those Send Queue holds back. They're kept on disk encrypted for
//! the login (`backcord_discord::cache::waiting`), as the drafts are, so
//! quitting BACKCORD loses none. The next start shows them as not sent, as
//! it does those that failed: it could be hours later, so none goes again
//! until the person says so. When only the chat starts again, in the same
//! process, those that never went wait on instead ([`PROCESS`]).
//!
//! What's on disk as not gone is never on its way to Discord: a message
//! leaves it before it goes, and only comes back when nothing answered. One
//! that goes though the disk couldn't be written is noted ([`WENT`]). One
//! that was on disk, goes with files or has had no answer for
//! [`ANSWERED_WITHIN`] is there as one Discord may have while it's on its
//! way, and any other is as BACKCORD closes or Windows signs out. So a crash
//! loses none that takes longer than that, and none is written that doesn't.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, PoisonError, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use backcord_discord::api::Lost;
use tokio::sync::{mpsc::UnboundedSender, watch};

use super::{Done, open_channel::PendingFile};
use crate::chat::{STOPPED_UNANSWERED, SendOptions, UNANSWERED, VoiceClip, may_have_gone};

/// This run of BACKCORD, by a random id kept with what it writes: a process
/// id may be another program's, or a later BACKCORD's.
static PROCESS: LazyLock<String> = LazyLock::new(|| uuid::Uuid::new_v4().simple().to_string());

/// The longest a message waits before it fails, so one written long ago
/// doesn't go unexpectedly.
pub(super) const LONGEST: Duration = Duration::from_secs(60 * 60);

/// How long Discord has to answer a message before it's kept on disk too:
/// most are answered sooner and cost no write. The room's draft on disk still
/// has the text meanwhile, as it's cleared a second after typing rests.
const ANSWERED_WITHIN: Duration = Duration::from_millis(500);

/// Why one that waited longer wasn't sent.
pub(super) const TOO_LATE: &str = "It waited too long for a connection.";

/// Why one that was still to go as BACKCORD closed wasn't sent.
pub(super) const CLOSED: &str = "BACKCORD closed before it went.";

/// Why one whose files aren't as they were when BACKCORD closed wasn't sent.
const FILES_CHANGED: &str = "Its file changed or is gone, so it wasn't sent by itself.";

/// How long until the file is written once more, when it couldn't be.
const SAVE_AGAIN: Duration = Duration::from_millis(200);

/// How often, and how many times, a start asks for the messages another
/// BACKCORD holds: a restart begins while the one before it ends.
const HOLD_AGAIN: Duration = Duration::from_millis(500);
const HOLD_TRIES: u32 = 10;

/// One write of the file at a time, each of what waits by then.
static WRITING: Mutex<()> = Mutex::new(());

/// The files of the messages on disk, by the login's files they're kept in.
static FILES: Mutex<BTreeMap<u64, Vec<PathBuf>>> = Mutex::new(BTreeMap::new());

/// Notes that `kept` is what's on disk for `session`.
fn note_files(session: u64, kept: &[Waiting]) {
    let files: Vec<PathBuf> = kept
        .iter()
        .flat_map(|message| &message.files)
        .map(|file| PathBuf::from(&file.path))
        .collect();
    let mut noted = lock(&FILES);
    if files.is_empty() {
        noted.remove(&session);
    } else {
        noted.insert(session, files);
    }
}

/// Whether a message this start kept for the next goes with a file in
/// `folder`: what's in it mustn't go as BACKCORD closes.
pub fn waits_in(folder: &Path) -> bool {
    lock(&FILES)
        .values()
        .flatten()
        .any(|file| file.starts_with(folder))
}

/// A file of a message waiting: it stays where it is, and what's kept says
/// whether it's still the same.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct KeptFile {
    path: String,
    name: String,
    size: u64,
    /// When it last changed, in Unix milliseconds.
    modified: u64,
    #[serde(default)]
    spoiler: bool,
    #[serde(default)]
    description: Option<String>,
    /// A voice message's length in milliseconds and its waveform.
    #[serde(default)]
    voice: Option<(u64, Vec<u8>)>,
}

impl KeptFile {
    fn of(file: &PendingFile) -> Option<Self> {
        let (size, modified) = stamp(&file.path)?;
        Some(Self {
            path: file.path.to_str()?.to_owned(),
            name: file.name.clone(),
            size,
            modified,
            spoiler: file.spoiler,
            description: file.description.clone(),
            voice: file
                .voice
                .as_ref()
                .map(|clip| (clip.duration_ms, clip.waveform.clone())),
        })
    }

    fn pending(&self) -> PendingFile {
        PendingFile {
            path: self.path.clone().into(),
            name: self.name.clone(),
            size: self.size,
            spoiler: self.spoiler,
            description: self.description.clone(),
            voice: self.voice.clone().map(|(duration_ms, waveform)| VoiceClip {
                duration_ms,
                waveform,
            }),
        }
    }
}

/// A file's size and when it last changed; none for one that's gone.
pub(super) fn stamp(path: &Path) -> Option<(u64, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.len(), unix_ms(metadata.modified().ok()?)))
}

/// A message waiting to be sent, as it's kept on disk.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Waiting {
    pub(super) room: String,
    pub(super) nonce: String,
    pub(super) body: String,
    #[serde(default)]
    pub(super) reply: Option<String>,
    #[serde(default)]
    quiet_reply: bool,
    #[serde(default)]
    silent: bool,
    #[serde(default)]
    tts: bool,
    #[serde(default)]
    replaces: Option<u64>,
    #[serde(default)]
    gif: bool,
    /// Not sent before then, as a slowmode or Discord asked, in Unix
    /// milliseconds.
    #[serde(default)]
    after: Option<u64>,
    /// Not sent by itself after then, in Unix milliseconds, while the
    /// BACKCORD it was written in runs.
    until: u64,
    /// Why it wasn't sent: it only goes again with Retry.
    #[serde(default)]
    failed: Option<String>,
    #[serde(default)]
    files: Vec<KeptFile>,
    /// The [`PROCESS`] it was sent in; none in a file an older BACKCORD
    /// wrote.
    #[serde(default)]
    process: Option<String>,
}

impl Waiting {
    /// A message written now. The time it may wait starts once a slowmode
    /// it waits out ends.
    pub(super) fn new(
        room: &str,
        nonce: &str,
        body: &str,
        reply: Option<&str>,
        options: SendOptions,
    ) -> Self {
        let now = SystemTime::now();
        let from = options.not_before.map_or(now, |until| until.max(now));
        Self {
            room: room.to_owned(),
            nonce: nonce.to_owned(),
            body: body.to_owned(),
            reply: reply.map(str::to_owned),
            quiet_reply: options.quiet_reply,
            silent: options.silent,
            tts: options.tts,
            replaces: options.replaces,
            gif: options.gif,
            after: options.not_before.map(unix_ms),
            until: unix_ms(from + LONGEST),
            failed: None,
            files: Vec::new(),
            process: Some(PROCESS.clone()),
        }
    }

    /// Notes the files it goes with: whether they can be kept, each one's
    /// path written as text.
    pub(super) fn with_files(&mut self, files: &[PendingFile]) -> bool {
        let kept: Option<Vec<_>> = files.iter().map(KeptFile::of).collect();
        let keeps = kept.is_some();
        self.files = kept.unwrap_or_default();
        keeps
    }

    pub(super) fn files(&self) -> Vec<PendingFile> {
        self.files.iter().map(KeptFile::pending).collect()
    }

    /// Why it shows as not sent once it's read again: it failed before, its
    /// files aren't the same, BACKCORD closed first or it waited too long.
    /// None for one this process wrote that never went and has time left:
    /// only the chat started again, and it waits on.
    pub(super) fn why_not(&self) -> Option<String> {
        let here = self.process.as_ref() == Some(&*PROCESS);
        if let Some(why) = &self.failed {
            // BACKCORD didn't close.
            let why = if here && why == UNANSWERED {
                STOPPED_UNANSWERED
            } else {
                why
            };
            return Some(why.to_owned());
        }
        let changed = self
            .files
            .iter()
            .any(|file| stamp(Path::new(&file.path)) != Some((file.size, file.modified)));
        let why = if here && lock(&WENT).contains(&self.nonce) {
            STOPPED_UNANSWERED
        } else if changed {
            FILES_CHANGED
        } else if !here {
            CLOSED
        } else if self.left().is_none() {
            TOO_LATE
        } else {
            return None;
        };
        Some(why.to_owned())
    }

    /// How long it may still wait: none once that's over.
    pub(super) fn left(&self) -> Option<Duration> {
        let now = unix_ms(SystemTime::now());
        let left = self.until.saturating_sub(now);
        // A clock set back doesn't make it wait longer.
        let held = self.after.map_or(0, |after| after.saturating_sub(now));
        let most = LONGEST.saturating_add(Duration::from_millis(held));
        (left > 0).then(|| Duration::from_millis(left).min(most))
    }

    /// It may wait for `left` alone.
    pub(super) fn wait_only(&mut self, left: Duration) {
        self.until = unix_ms(SystemTime::now() + left);
    }

    /// As another run of BACKCORD left it.
    #[cfg(test)]
    pub(super) fn by_another_run(mut self) -> Self {
        self.process = Some("another".into());
        self
    }

    /// Whether it had failed already when it was kept.
    pub(super) fn had_failed(&self) -> bool {
        self.failed.is_some()
    }

    pub(super) fn options(&self) -> SendOptions {
        SendOptions {
            quiet_reply: self.quiet_reply,
            silent: self.silent,
            tts: self.tts,
            not_before: self
                .after
                .and_then(|after| UNIX_EPOCH.checked_add(Duration::from_millis(after))),
            report: None,
            replaces: self.replaces,
            gif: self.gif,
        }
    }
}

pub(super) fn unix_ms(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The nonces of messages that went while the disk still had them as never
/// gone: a chat started again here would send them once more by itself.
static WENT: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its turn is to come: it waits when one before it in its room does.
    Behind,
    /// On its way to Discord, which may have it; `again` after it waited,
    /// when those behind it wait on.
    Going {
        again: bool,
    },
    Waits,
    /// It wasn't sent, and those behind it go on without it.
    Failed,
}

struct Entry {
    message: Waiting,
    stage: Stage,
    /// It can be kept: one whose sender hears how it ended and keeps it
    /// itself only holds back those behind it.
    keeps: bool,
    /// It's kept even while it's to go: Discord hasn't answered it for a
    /// while ([`ANSWERED_WITHIN`]), or it was on disk already.
    slow: bool,
    /// An earlier try got no answer: Discord may have it, even as it waits.
    unsure: bool,
}

#[derive(Default)]
struct List {
    /// Every message being sent, in the order they were written.
    entries: Vec<Entry>,
    /// Those on disk, or being written there.
    kept: Vec<Waiting>,
    /// Held while this BACKCORD keeps them: none before the ones the last
    /// start left are read, nor once the account left.
    hold: Option<Box<dyn Send>>,
    /// The account left: what's kept is for the next start.
    over: bool,
    /// The last write didn't work, so what's kept isn't on disk.
    unwritten: bool,
}

impl List {
    /// What's to be on disk now, or, with `over`, once the account left:
    /// then none goes any more, and one on its way may be Discord's.
    fn waiting(&self, over: bool) -> Vec<Waiting> {
        let mut rooms = HashSet::new();
        let mut waiting = Vec::new();
        for Entry {
            message,
            stage,
            keeps,
            slow,
            unsure,
        } in &self.entries
        {
            let room = message.room.as_str();
            let waits = match stage {
                Stage::Waits => true,
                Stage::Behind => over || *slow || rooms.contains(room),
                Stage::Going { .. } | Stage::Failed => false,
            };
            // Files may take long to go, and those behind them wait on.
            let slow = *slow || !*keeps || !message.files.is_empty();
            if waits || matches!(stage, Stage::Going { again } if *again || slow) {
                rooms.insert(room);
            }
            if !*keeps {
                continue;
            }
            if *stage == Stage::Failed || waits && !*unsure {
                waiting.push(message.clone());
            } else if waits || matches!(stage, Stage::Going { again } if over || *again || slow) {
                waiting.push(Waiting {
                    failed: Some(UNANSWERED.to_owned()),
                    ..message.clone()
                });
            }
        }
        waiting
    }

    fn entry(&mut self, nonce: &str) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.message.nonce == nonce)
    }

    /// Its turn is after those already there, one sent again too.
    fn put(&mut self, new: Entry) {
        self.entries
            .retain(|entry| entry.message.nonce != new.message.nonce);
        self.entries.push(new);
    }

    /// Whether what waits now isn't what's kept, and can be.
    fn changed(&self) -> bool {
        self.hold.is_some() && !self.over && self.waiting(false) != self.kept
    }

    fn keeps(&self, nonce: &str) -> bool {
        self.kept.iter().any(|kept| kept.nonce == nonce)
    }

    /// Takes in what was `left`, before those written since. What the last
    /// start left doesn't go by itself, so it holds nothing back.
    fn take_in(&mut self, left: &[Waiting]) {
        self.kept = left.to_vec();
        let since = std::mem::take(&mut self.entries);
        self.entries = left
            .iter()
            .map(|message| Entry {
                message: message.clone(),
                stage: if message.why_not().is_some() {
                    Stage::Failed
                } else {
                    Stage::Waits
                },
                keeps: true,
                slow: true,
                unsure: false,
            })
            .chain(since)
            .collect();
    }
}

/// The messages being sent while an account is linked, for [`flush`], with
/// the login's files they go to.
static OPEN: Mutex<Vec<(Weak<Mutex<List>>, u64)>> = Mutex::new(Vec::new());

/// Writes every message not answered yet, as BACKCORD ends without closing:
/// Windows signs out or shuts down.
pub fn flush() {
    let open: Vec<Sends> = lock(&OPEN)
        .iter()
        .filter_map(|(list, session)| {
            Some(Sends {
                list: list.upgrade()?,
                here: None,
                session: *session,
            })
        })
        .collect();
    for sends in open {
        for entry in &mut lock(&sends.list).entries {
            entry.slow = true;
        }
        sends.save(false);
    }
}

/// The messages being sent, as each send tells how it stands.
#[derive(Clone, Default)]
pub(super) struct Sends {
    list: Arc<Mutex<List>>,
    /// Closed once the account leaves; none in tests, where none does.
    here: Option<watch::Receiver<()>>,
    /// The login's files they go to.
    session: u64,
}

impl Sends {
    /// A message starts being sent. One that doesn't keep only holds back
    /// those behind it.
    pub(super) fn add(&self, message: Waiting, keeps: bool) {
        let nonce = message.nonce.clone();
        {
            let mut list = lock(&self.list);
            // One sent again stays on disk: it would be nowhere until
            // Discord answered.
            let mut slow = list.keeps(&nonce);
            let mut unsure = false;
            if let Some(before) = list.entry(&nonce) {
                slow |= before.stage == Stage::Failed;
                let failed = before.message.failed.as_deref();
                unsure = before.unsure || failed.is_some_and(may_have_gone);
            }
            list.put(Entry {
                message,
                stage: Stage::Behind,
                keeps,
                slow,
                unsure,
            });
        }
        self.save_soon();
        let sends = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(ANSWERED_WITHIN).await;
            sends.unanswered(&nonce);
        });
    }

    /// Discord hasn't answered it for a while: it's kept until it does, so a
    /// crash doesn't lose it.
    fn unanswered(&self, nonce: &str) {
        match lock(&self.list).entry(nonce) {
            Some(entry) => entry.slow = true,
            None => return,
        }
        self.save_soon();
    }

    /// A try of it was `lost`: from one that got no answer on, it's kept as
    /// one Discord may have.
    pub(super) fn lost(&self, nonce: &str, lost: Lost) {
        if lost == Lost::Unsure
            && let Some(entry) = lock(&self.list).entry(nonce)
        {
            entry.unsure = true;
        }
    }

    /// Why it fails when no try of it was answered, where the last ended in
    /// `error`: one Discord may have from an earlier try says so.
    pub(super) fn why_unanswered(&self, nonce: &str, error: String) -> String {
        match lock(&self.list).entry(nonce) {
            Some(entry) if entry.unsure => STOPPED_UNANSWERED.to_owned(),
            _ => error,
        }
    }

    /// It waits, for `left` at most, and with `after` until then at least.
    pub(super) fn waits(&self, nonce: &str, left: Duration, after: Option<SystemTime>) {
        if let Some(entry) = lock(&self.list).entry(nonce) {
            entry.stage = Stage::Waits;
            entry.message.after = after.map(unix_ms);
            entry.message.until = unix_ms(SystemTime::now() + left);
        }
        self.save_soon();
    }

    /// It's about to go to Discord: no longer on disk as one that never
    /// went first. False when it must not, as the account left and the next
    /// start shows it as not sent.
    pub(super) async fn going(&self, nonce: &str) -> bool {
        let as_not_gone = {
            let mut list = lock(&self.list);
            if list.over {
                return !list.keeps(nonce);
            }
            if let Some(entry) = list.entry(nonce) {
                entry.stage = Stage::Going {
                    again: entry.stage != Stage::Behind,
                };
            }
            list.changed()
                && list
                    .kept
                    .iter()
                    .any(|kept| kept.nonce == nonce && kept.failed.is_none())
        };
        if !as_not_gone {
            // Nothing there says it never went: it needn't wait for that.
            self.save_soon();
            return true;
        }
        for again in [false, true] {
            if again {
                tokio::time::sleep(SAVE_AGAIN).await;
            }
            let sends = self.clone();
            match tokio::task::spawn_blocking(move || sends.save(false)).await {
                Ok(true) => break,
                // It goes all the same: a disk that can't be written
                // mustn't stop what's said.
                Ok(false) if again => {
                    tracing::warn!("a message goes while the disk still has it waiting");
                }
                Ok(false) => {}
                Err(_) => return false,
            }
        }
        let list = lock(&self.list);
        if list.over && list.keeps(nonce) {
            return false;
        }
        // The write failed, or another login's files are in place.
        if list
            .kept
            .iter()
            .any(|kept| kept.nonce == nonce && kept.failed.is_none())
        {
            lock(&WENT).push(nonce.to_owned());
        }
        true
    }

    /// It wasn't sent, for `why`: it's kept until it's sent again or
    /// cancelled. One cancelled already stays gone.
    pub(super) fn failed(&self, nonce: &str, why: &str) {
        {
            let mut list = lock(&self.list);
            if let Some(entry) = list.entry(nonce) {
                entry.stage = Stage::Failed;
                entry.message.after = None;
                entry.message.failed = Some(why.to_owned());
            }
            list.entries
                .retain(|entry| entry.keeps || entry.message.nonce != nonce);
        }
        self.save_soon();
    }

    /// Whether a message is on disk once BACKCORD closes, however it stands.
    pub(super) fn outlives(&self, nonce: &str) -> bool {
        let mut list = lock(&self.list);
        list.hold.is_some() && !list.unwritten && list.entry(nonce).is_some_and(|entry| entry.keeps)
    }

    /// It was sent or cancelled.
    pub(super) fn done(&self, nonce: &str) {
        lock(&self.list)
            .entries
            .retain(|entry| entry.message.nonce != nonce);
        self.save_soon();
    }

    /// Whether the account left.
    pub(super) fn is_over(&self) -> bool {
        lock(&self.list).over
    }

    /// Waits until the account leaves.
    pub(super) async fn over(&self) {
        match self.here.clone() {
            // Nothing is ever sent through it: it only closes.
            Some(mut here) => while here.changed().await.is_ok() {},
            None => std::future::pending().await,
        }
    }

    /// Waits until the account leaves with this message kept for the next
    /// start.
    pub(super) async fn kept_over(&self, nonce: &str) {
        self.over().await;
        let kept = lock(&self.list).keeps(nonce);
        if !kept {
            std::future::pending::<()>().await;
        }
    }

    /// Writes what waits, off the async threads, when that changed.
    fn save_soon(&self) {
        let changed = lock(&self.list).changed();
        if changed {
            let sends = self.clone();
            tokio::task::spawn_blocking(move || sends.save(false));
        }
    }

    /// Writes what waits now, when it isn't what's on disk; for the last
    /// time with `over`, as the account leaves. Whether the disk has it.
    fn save(&self, over: bool) -> bool {
        let _writing = lock(&WRITING);
        // Another login's files are in place already.
        let ours = backcord_discord::cache::current_session() == self.session;
        let changed = {
            let mut list = lock(&self.list);
            let waiting = list.waiting(over);
            let writes = ours && list.hold.is_some() && !list.over && waiting != list.kept;
            list.over |= over;
            writes.then(|| {
                let before = std::mem::replace(&mut list.kept, waiting.clone());
                (waiting, before)
            })
        };
        let mut written = true;
        if let Some((waiting, before)) = changed {
            if over && backcord_discord::cache::waits_for_key() {
                backcord_discord::cache::try_key();
            }
            written = backcord_discord::cache::keep_waiting(&waiting);
            let mut list = lock(&self.list);
            list.unwritten = !written;
            if written {
                note_files(self.session, &waiting);
            } else {
                // The disk still has those before.
                list.kept = before;
            }
        }
        if over {
            // The next start's, or the next login's.
            lock(&self.list).hold = None;
        }
        written
    }

    /// Reads what the last start left; none while another BACKCORD holds
    /// them.
    fn load(&self) -> Option<Vec<Waiting>> {
        let _writing = lock(&WRITING);
        let hold = backcord_discord::cache::hold_waiting()?;
        let left: Vec<Waiting> = backcord_discord::cache::waiting();
        let mut list = lock(&self.list);
        if list.over || backcord_discord::cache::current_session() != self.session {
            return Some(Vec::new());
        }
        list.hold = Some(Box::new(hold));
        list.take_in(&left);
        Some(left)
    }
}

/// Keeps the messages waiting while the account is linked here.
pub(super) struct Keeper {
    sends: Sends,
    /// Dropped after the last write, which tells those waiting.
    _here: watch::Sender<()>,
}

impl Default for Keeper {
    fn default() -> Self {
        let (here, seen) = watch::channel(());
        let sends = Sends {
            list: Arc::default(),
            here: Some(seen),
            session: backcord_discord::cache::current_session(),
        };
        let mut open = lock(&OPEN);
        open.retain(|(list, _)| list.strong_count() > 0);
        open.push((Arc::downgrade(&sends.list), sends.session));
        drop(open);
        Self { sends, _here: here }
    }
}

impl Keeper {
    pub(super) fn sends(&self) -> Sends {
        self.sends.clone()
    }

    /// What the next chat reads once this one stopped, as if the disk had
    /// it: a test has no login's files.
    #[cfg(test)]
    pub(super) fn hand_over(self) -> Vec<Waiting> {
        let mut list = lock(&self.sends.list);
        let waiting = list.waiting(true);
        // As [`Sends::save`] leaves them: this chat sends none of these.
        list.kept.clone_from(&waiting);
        list.over = true;
        waiting
    }

    /// Reads the messages the last start left unsent, which come as
    /// [`Done::Waiting`].
    pub(super) fn load(&self, done: &UnboundedSender<Done>) {
        let (sends, done) = (self.sends(), done.clone());
        tokio::spawn(async move {
            for _ in 0..HOLD_TRIES {
                let reading = sends.clone();
                match tokio::task::spawn_blocking(move || reading.load()).await {
                    Ok(None) => {}
                    Ok(Some(left)) => {
                        if !left.is_empty() {
                            done.send(Done::Waiting(left)).ok();
                        }
                        // What was written since may wait too.
                        sends.save_soon();
                        // Without the files' key it couldn't be.
                        if backcord_discord::cache::waits_for_key() {
                            tokio::select! {
                                () = sends.over() => {}
                                () = backcord_discord::cache::key_comes() => sends.save_soon(),
                            }
                        }
                        return;
                    }
                    Err(_) => return,
                }
                tokio::select! {
                    () = sends.over() => return,
                    () = tokio::time::sleep(HOLD_AGAIN) => {}
                }
            }
        });
    }
}

/// What waits is written as BACKCORD closes, or the account changes, if it
/// isn't by then.
impl Drop for Keeper {
    fn drop(&mut self) {
        self.sends.save(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(room: &str, nonce: &str) -> Waiting {
        Waiting::new(room, nonce, "hi", None, SendOptions::default())
    }

    /// What the next start says of it.
    fn why(kept: &Waiting) -> String {
        kept.clone().by_another_run().why_not().unwrap()
    }

    fn waiting(sends: &Sends) -> Vec<String> {
        lock(&sends.list)
            .waiting(false)
            .into_iter()
            .map(|message| message.nonce)
            .collect()
    }

    #[tokio::test]
    async fn what_waits_and_those_behind_it_are_kept_and_never_one_on_its_way() {
        let sends = Sends::default();
        for (room, nonce) in [("a", "1"), ("a", "2"), ("a", "3"), ("b", "4")] {
            sends.add(message(room, nonce), nonce != "2");
        }
        assert!(sends.going("1").await && sends.going("4").await);
        assert!(
            waiting(&sends).is_empty(),
            "on their way, with a connection"
        );
        sends.waits("1", LONGEST, None);
        assert_eq!(waiting(&sends), ["1", "3"], "2's sender keeps it");
        assert!(sends.going("1").await);
        assert_eq!(waiting(&sends), ["1", "3"]);
        let kept = lock(&sends.list).waiting(false);
        assert_eq!(why(&kept[0]), UNANSWERED, "it may be Discord's now");
        assert_eq!(why(&kept[1]), CLOSED);
        sends.done("1");
        assert!(waiting(&sends).is_empty(), "nothing is known to hold it");
    }

    #[tokio::test]
    async fn one_going_with_files_is_kept_as_failed_until_its_answered() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.txt");
        std::fs::write(&path, "one").unwrap();
        let mut sent = message("a", "1");
        assert!(sent.with_files(&[PendingFile {
            path,
            name: "a.txt".into(),
            size: 3,
            spoiler: false,
            description: None,
            voice: None,
        }]));
        let sends = Sends::default();
        sends.add(sent, true);
        assert!(sends.going("1").await);
        let kept = lock(&sends.list).waiting(false);
        assert_eq!(why(&kept[0]), UNANSWERED);
        sends.done("1");
        assert!(waiting(&sends).is_empty());
    }

    /// A crash lost a text Discord hadn't answered yet: only as BACKCORD
    /// closed was it kept.
    #[tokio::test]
    async fn one_discord_is_long_to_answer_is_kept_until_it_does() {
        let sends = Sends::default();
        for nonce in ["1", "2"] {
            sends.add(message("a", nonce), true);
        }
        assert!(sends.going("1").await);
        assert!(waiting(&sends).is_empty(), "most cost no write");
        sends.unanswered("1");
        assert_eq!(waiting(&sends), ["1", "2"], "and those behind it");
        let kept = lock(&sends.list).waiting(false);
        assert_eq!(why(&kept[0]), UNANSWERED);
        assert_eq!(why(&kept[1]), CLOSED, "it never went");
        sends.done("1");
        sends.done("2");
        sends.unanswered("2");
        assert!(waiting(&sends).is_empty(), "answered, it's gone for good");
    }

    /// The next start sent by itself what waited, up to an hour later.
    #[tokio::test]
    async fn what_the_last_start_left_goes_only_when_asked_and_holds_nothing_back() {
        let sends = Sends::default();
        sends.add(message("a", "2"), true);
        lock(&sends.list).take_in(&[message("a", "1").by_another_run()]);
        assert_eq!(waiting(&sends), ["1"], "it stays on disk");
        assert!(sends.going("2").await);
        assert_eq!(waiting(&sends), ["1"], "2 went past it");
        sends.failed("1", CLOSED);
        let kept = lock(&sends.list).waiting(false);
        assert!(kept[0].had_failed(), "told once, not at each start");
        // Sent again under the nonce it had, then answered.
        sends.add(message("a", "1"), true);
        assert!(sends.going("1").await);
        sends.done("1");
        assert!(waiting(&sends).is_empty());
    }

    /// Only the chat started again, as after a panic: BACKCORD didn't close,
    /// yet all of it showed as if it had.
    #[tokio::test]
    async fn what_this_process_left_waits_on_unless_it_may_have_gone() {
        let sends = Sends::default();
        for (room, nonce) in [("a", "1"), ("a", "2"), ("b", "3")] {
            sends.add(message(room, nonce), true);
        }
        assert!(sends.going("1").await && sends.going("3").await);
        sends.lost("3", Lost::Unreached);
        sends.waits("3", LONGEST, None);
        let left = lock(&sends.list).waiting(true);
        assert_eq!(left[0].why_not().as_deref(), Some(STOPPED_UNANSWERED));
        assert_eq!(left[1].why_not(), None);
        assert_eq!(left[2].why_not(), None, "nothing went");
        assert_eq!(why(&left[1]), CLOSED, "another process never sends it");
        // The chat that starts again holds those after one that waits on.
        let again = Sends::default();
        again.add(message("b", "4"), true);
        lock(&again.list).take_in(&left);
        assert_eq!(waiting(&again), ["1", "2", "3", "4"]);
        let mut late = message("a", "5");
        late.until = unix_ms(SystemTime::now()) - 1;
        assert_eq!(late.why_not().as_deref(), Some(TOO_LATE));
        // An older BACKCORD's file names no process.
        late = message("a", "5");
        late.process = None;
        assert_eq!(late.why_not().as_deref(), Some(CLOSED));
    }

    /// One whose connection broke on its way was kept, as it waited to go
    /// again, as if Discord couldn't have it.
    #[tokio::test]
    async fn one_that_may_have_gone_says_so_while_it_waits_to_go_again() {
        let sends = Sends::default();
        sends.add(message("a", "1"), true);
        assert!(sends.going("1").await);
        sends.lost("1", Lost::Unsure);
        sends.waits("1", LONGEST, None);
        let kept = lock(&sends.list).waiting(false);
        assert_eq!(why(&kept[0]), UNANSWERED);
        assert_eq!(kept[0].why_not().as_deref(), Some(STOPPED_UNANSWERED));
        // Sent again by the person, it still may have.
        sends.failed("1", STOPPED_UNANSWERED);
        sends.add(message("a", "1"), true);
        let kept = lock(&sends.list).waiting(false);
        assert_eq!(why(&kept[0]), UNANSWERED);
    }

    /// Its wait over, it failed with the connection's own error: a plain
    /// "Not sent", at the next start too, though Discord may have it.
    #[tokio::test]
    async fn one_that_may_have_gone_says_so_once_its_wait_is_over() {
        let sends = Sends::default();
        let fail = |nonce: &str| {
            let why = sends.why_unanswered(nonce, "No answer.".into());
            sends.failed(nonce, &why);
            why
        };
        sends.add(message("a", "1"), true);
        sends.lost("1", Lost::Unreached);
        assert_eq!(fail("1"), "No answer.", "nothing went");
        sends.add(message("a", "1"), true);
        sends.lost("1", Lost::Unsure);
        sends.lost("1", Lost::Unreached);
        assert_eq!(fail("1"), STOPPED_UNANSWERED);
        let kept = lock(&sends.list).waiting(false);
        assert_eq!(why(&kept[0]), STOPPED_UNANSWERED, "at the next start");
        // Sent again with no connection at all, the first try still counts.
        sends.add(message("a", "1"), true);
        sends.lost("1", Lost::Unreached);
        assert_eq!(fail("1"), STOPPED_UNANSWERED);
        sends.done("1");
        assert_eq!(fail("1"), "No answer.", "cancelled");
    }

    #[test]
    fn the_folder_of_a_file_that_waits_is_known_until_it_goes() {
        let folder = tempfile::tempdir().unwrap();
        let (pasted, other) = (folder.path().join("1"), folder.path().join("2"));
        let path = pasted.join("image.png");
        std::fs::create_dir(&pasted).unwrap();
        std::fs::write(&path, "one").unwrap();
        let mut waits = message("a", "1");
        assert!(waits.with_files(&[PendingFile {
            path,
            name: "image.png".into(),
            size: 3,
            spoiler: false,
            description: None,
            voice: None,
        }]));
        // No login of a test's.
        let session = u64::MAX;
        note_files(session, &[message("a", "2"), waits]);
        assert!(waits_in(folder.path()) && waits_in(&pasted));
        assert!(!waits_in(&other));
        note_files(session, &[message("a", "2")]);
        assert!(!waits_in(folder.path()));
    }

    #[tokio::test]
    async fn one_that_failed_is_kept_and_holds_nothing_back() {
        let sends = Sends::default();
        for nonce in ["1", "2"] {
            sends.add(message("a", nonce), true);
        }
        assert!(sends.going("1").await);
        sends.failed("1", "No.");
        assert_eq!(waiting(&sends), ["1"], "2 goes on");
        // Sent again, it stays on disk until it's answered, its turn after 2.
        sends.add(message("a", "1"), true);
        assert_eq!(waiting(&sends), ["1"]);
        assert!(!lock(&sends.list).waiting(false)[0].had_failed());
        assert!(sends.going("1").await);
        let kept = lock(&sends.list).waiting(false);
        assert_eq!(why(&kept[0]), UNANSWERED);
        sends.done("1");
        assert!(waiting(&sends).is_empty());
        // Cancelled first, it doesn't come back.
        sends.done("2");
        sends.failed("2", "Cancelled.");
        assert!(waiting(&sends).is_empty());
    }

    /// One Discord took, whose answer was lost, came as an event before its
    /// send gave up: kept as failed, it showed as not sent at the next
    /// start.
    #[tokio::test]
    async fn one_that_came_though_its_answer_was_lost_isnt_kept() {
        let mut open = super::super::open_channel::OpenChannel::new("discord:10:11").unwrap();
        let sends = Sends::default();
        open.sends = sends.clone();
        sends.add(message("discord:10:11", "1"), true);
        assert!(sends.going("1").await);
        sends.failed("1", "No answer.");
        assert_eq!(waiting(&sends), ["1"]);
        // Its event took it from those being sent.
        assert_eq!(open.sent("1", Err("No answer.".into())), None);
        assert!(waiting(&sends).is_empty());
    }

    #[tokio::test]
    async fn closing_keeps_what_was_on_its_way_apart_from_those_behind_it() {
        let sends = Sends::default();
        for nonce in ["1", "2"] {
            sends.add(message("a", nonce), true);
        }
        assert!(sends.going("1").await);
        assert!(waiting(&sends).is_empty());
        let over = lock(&sends.list).waiting(true);
        assert_eq!(over.len(), 2);
        assert_eq!(why(&over[0]), UNANSWERED);
        assert_eq!(why(&over[1]), CLOSED);
    }

    #[test]
    fn a_file_kept_says_whether_its_as_it_was() {
        let path = std::env::temp_dir().join(format!("backcord-kept-{}.txt", std::process::id()));
        std::fs::write(&path, "one").unwrap();
        let file = PendingFile {
            path: path.clone(),
            name: "kept.txt".into(),
            size: 3,
            spoiler: true,
            description: None,
            voice: None,
        };
        let mut kept = message("a", "1");
        assert!(kept.with_files(&[file]));
        let json = serde_json::to_string(&kept).unwrap();
        let kept: Waiting = serde_json::from_str(&json).unwrap();
        assert_eq!(kept.why_not(), None);
        assert_eq!(why(&kept), CLOSED);
        assert!(kept.files()[0].spoiler);
        std::fs::write(&path, "another").unwrap();
        assert_eq!(kept.why_not().as_deref(), Some(FILES_CHANGED));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(kept.why_not().as_deref(), Some(FILES_CHANGED));
    }

    #[test]
    fn the_hour_starts_once_a_slowmode_ends() {
        let hours = |count: u64| Duration::from_secs(count * 60 * 60);
        let ends = SystemTime::now() + hours(6);
        let options = SendOptions {
            not_before: Some(ends),
            ..SendOptions::default()
        };
        let held = Waiting::new("a", "1", "hi", None, options);
        assert_eq!(held.until, unix_ms(ends + LONGEST));
        // Sent again after a restart, it still waits the slowmode out.
        assert_eq!(held.options().not_before.map(unix_ms), Some(unix_ms(ends)));
    }

    #[tokio::test]
    async fn once_the_account_left_those_kept_dont_go() {
        let keeper = Keeper::default();
        let sends = keeper.sends();
        sends.add(message("a", "1"), true);
        sends.waits("1", LONGEST, None);
        sends.add(message("a", "2"), false);
        // As if it had been written.
        lock(&sends.list).kept = vec![message("a", "1")];
        drop(keeper);
        sends.over().await;
        assert!(!sends.going("1").await, "the next start shows it");
        assert!(sends.going("2").await);
        sends.kept_over("1").await;
    }

    /// The disk couldn't be told that it went: the chat started again reads
    /// it as one that never did, and mustn't send it by itself.
    #[tokio::test]
    async fn one_that_went_while_the_disk_had_it_waiting_isnt_sent_again() {
        let sends = Sends {
            // Another login's: nothing is written.
            session: backcord_discord::cache::current_session() + 1,
            ..Sends::default()
        };
        let left = message("a", "went unwritten");
        assert_eq!(left.why_not(), None, "it would wait on");
        sends.add(left.clone(), true);
        {
            let mut list = lock(&sends.list);
            list.hold = Some(Box::new(()));
            list.kept = vec![left.clone()];
        }
        assert!(sends.going("went unwritten").await);
        assert_eq!(left.why_not().as_deref(), Some(STOPPED_UNANSWERED));
    }

    #[test]
    fn a_message_waits_an_hour_from_when_it_was_written_and_keeps_its_options() {
        let options = SendOptions {
            silent: true,
            replaces: Some(5),
            gif: true,
            ..SendOptions::default()
        };
        let written = Waiting::new("a", "1", "hi", Some("9"), options);
        let hour = unix_ms(SystemTime::now() + LONGEST);
        assert!(written.until <= hour && written.until > hour - 60_000);
        let json = serde_json::to_string(&written).unwrap();
        let read: Waiting = serde_json::from_str(&json).unwrap();
        assert_eq!(read, written);
        assert_eq!(read.options(), options);
    }
}
