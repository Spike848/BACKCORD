//! Backy Send Trail (credits in THIRD_PARTY.md): while it records,
//! each message this account sends (its own MESSAGE_CREATE, forwards
//! included) is kept with where it went, what it said, its files and a
//! link to it, so the window can search them, group them by where they
//! went and purge a chosen few. Only this account's own messages are
//! recorded; nothing about other people is collected. The trail lives in
//! memory, up to [`MOST`] records, and on disk encrypted for the login
//! (`backcord_discord::cache::send_trail`); it is never uploaded. A
//! message deleted, here or anywhere, leaves it. The Discord side adds to
//! it (`discord_text/send_trail.rs`); the window reads it through
//! [`records`] and [`version`].

use std::{
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use backcord_discord::{
    cache::{self, FilesOf, Halves},
    message::Message,
};
use serde::{Deserialize, Serialize};

use crate::left_account::Turns;

/// The most records kept: the oldest go first.
pub const MOST: usize = 20_000;
/// The pause between two deletions of a purge, beyond Discord's limits.
pub const PURGE_GAP: Duration = Duration::from_millis(850);
/// How long a record's preview runs, in characters.
const PREVIEW: usize = 80;
/// The most records written beside the whole trail before it's written again.
const LATEST: usize = 250;
/// How long changes rest before the trail is written: one write for a burst.
const SAVE_AFTER: Duration = Duration::from_secs(2);

/// A message this account sent, as it went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub channel: String,
    /// Its server, none in a DM.
    pub guild: Option<String>,
    /// When it was sent, in Unix milliseconds.
    pub at: u64,
    pub content: String,
    /// Its first line or so, as the history shows it.
    pub preview: String,
    /// Its files' and pictures' addresses.
    #[serde(default)]
    pub media: Vec<String>,
    /// Discord's link to it.
    pub link: String,
    /// Where it went, as BACKCORD named it then: `#channel` or the DM.
    pub place: String,
    /// Its server's name.
    #[serde(default)]
    pub server: Option<String>,
    /// The people of the DM it went to, by user id; none in a server.
    #[serde(default)]
    pub recipients: Vec<String>,
    /// The message it replies to.
    #[serde(default)]
    pub reply: Option<String>,
    #[serde(default)]
    pub forwarded: bool,
}

impl Record {
    /// The record of `message`, sent to `place` of `guild` (none for a
    /// DM, whose people are `recipients`).
    pub fn of(
        message: &Message,
        guild: Option<String>,
        server: Option<String>,
        place: String,
        recipients: Vec<String>,
    ) -> Self {
        let reply = match &message.reply {
            Some(backcord_discord::message::Reply::Message { id, .. })
            | Some(backcord_discord::message::Reply::Unknown { id }) => {
                Some(id.clone()).filter(|id| !id.is_empty())
            }
            _ => None,
        };
        Self {
            link: jump_link(guild.as_deref(), &message.channel_id, &message.id),
            at: sent_at(&message.id).unwrap_or_else(crate::clock::now_ms),
            preview: preview(&message.content),
            media: message
                .attachments
                .iter()
                .map(|file| file.url.to_string())
                .collect(),
            id: message.id.clone(),
            channel: message.channel_id.clone(),
            content: message.content.clone(),
            recipients: if guild.is_some() {
                Vec::new()
            } else {
                recipients
            },
            guild,
            server,
            place,
            reply,
            forwarded: message.forwarded,
        }
    }

    /// Sent in a DM or group DM.
    pub fn dm(&self) -> bool {
        self.guild.is_none()
    }

    pub fn has_media(&self) -> bool {
        !self.media.is_empty()
    }

    /// Where it went, as the history groups it: `server › #channel`, or
    /// the DM.
    pub fn destination(&self) -> String {
        let place = if self.place.is_empty() {
            self.channel.as_str()
        } else {
            self.place.as_str()
        };
        match &self.server {
            Some(server) => format!("{server} › {place}"),
            None => place.to_owned(),
        }
    }

    /// The room it's in, as the core names Discord's.
    pub fn room(&self) -> String {
        crate::discord::room_id(
            self.guild
                .as_deref()
                .unwrap_or(backcord_discord::ready::PRIVATE),
            &self.channel,
        )
    }

    /// Its timeline item, which a jump to it names.
    pub fn item(&self) -> String {
        format!("d:{}", self.id)
    }

    /// Whether `words`, in lower case, are in what it said or where it
    /// went, or name it, its channel or its server.
    pub fn matches(&self, words: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(words);
        words.is_empty()
            || has(&self.content)
            || has(&self.place)
            || self.server.as_deref().is_some_and(has)
            || [&self.id, &self.channel]
                .iter()
                .any(|id| id.as_str() == words)
            || self.guild.as_deref() == Some(words)
    }
}

/// When a message was sent, from its snowflake.
pub fn sent_at(id: &str) -> Option<u64> {
    let id: u64 = id.parse().ok()?;
    Some((id >> 22) + 1_420_070_400_000)
}

/// Discord's link to message `id` of `channel`, in `guild` or a DM.
pub fn jump_link(guild: Option<&str>, channel: &str, id: &str) -> String {
    format!(
        "https://discord.com/channels/{}/{channel}/{id}",
        guild.unwrap_or("@me")
    )
}

/// What a record's preview shows of `content`: its first [`PREVIEW`]
/// characters, on one line.
pub fn preview(content: &str) -> String {
    let line: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= PREVIEW {
        return line;
    }
    let cut: String = line.chars().take(PREVIEW - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The ids written in a protection's field: its runs of digits.
pub fn ids(text: &str) -> Vec<String> {
    crate::message_log::ids(text)
}

/// The kinds of message the history filters to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    All,
    /// Words alone: no files, not forwarded.
    Text,
    Media,
    Forwarded,
    Replies,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::All,
        Kind::Text,
        Kind::Media,
        Kind::Forwarded,
        Kind::Replies,
    ];

    fn keeps(self, record: &Record) -> bool {
        match self {
            Kind::All => true,
            Kind::Text => !record.has_media() && !record.forwarded,
            Kind::Media => record.has_media(),
            Kind::Forwarded => record.forwarded,
            Kind::Replies => record.reply.is_some(),
        }
    }
}

/// How far back the history looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    Today,
    Week,
    Month,
    #[default]
    All,
}

impl Period {
    pub const ALL: [Period; 4] = [Period::Today, Period::Week, Period::Month, Period::All];

    /// The first moment it keeps, in Unix milliseconds, at `now`, the day
    /// having started at `midnight`.
    fn since(self, now: u64, midnight: u64) -> u64 {
        const DAY: u64 = 24 * 60 * 60 * 1000;
        match self {
            Period::Today => midnight,
            Period::Week => now.saturating_sub(7 * DAY),
            Period::Month => now.saturating_sub(30 * DAY),
            Period::All => 0,
        }
    }
}

/// Today's start on this computer's clock, in Unix milliseconds.
pub fn midnight(now: u64) -> u64 {
    use chrono::{Local, TimeZone};
    let Some(at) = Local.timestamp_millis_opt(now as i64).single() else {
        return now;
    };
    at.date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|start| Local.from_local_datetime(&start).earliest())
        .map_or(now, |start| start.timestamp_millis().max(0) as u64)
}

/// What the history shows: words searched, one destination, a kind of
/// message and a period.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// In lower case.
    pub words: String,
    pub destination: Option<String>,
    pub kind: Kind,
    pub period: Period,
}

impl Filter {
    /// Whether it shows `record` at `now`, the day having started at
    /// `midnight`.
    pub fn keeps(&self, record: &Record, now: u64, midnight: u64) -> bool {
        record.at >= self.period.since(now, midnight)
            && self.kind.keeps(record)
            && self
                .destination
                .as_ref()
                .is_none_or(|destination| *destination == record.destination())
            && record.matches(&self.words)
    }
}

/// Which messages a purge may delete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    All,
    Dms,
    Servers,
}

impl Target {
    pub const ALL: [Target; 3] = [Target::All, Target::Dms, Target::Servers];
}

/// What a purge leaves alone, as Settings say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Protection {
    pub target: Target,
    /// No DM's message is ever purged.
    pub all_dms: bool,
    /// DM channels and the people of DMs whose messages are never purged,
    /// by id.
    pub channels: Vec<String>,
    pub users: Vec<String>,
}

impl Protection {
    /// Whether a purge may delete `record`.
    pub fn allows(&self, record: &Record) -> bool {
        let dm = record.dm();
        let aimed = match self.target {
            Target::All => true,
            Target::Dms => dm,
            Target::Servers => !dm,
        };
        let protected = dm
            && (self.all_dms
                || self.channels.contains(&record.channel)
                || record
                    .recipients
                    .iter()
                    .any(|user| self.users.contains(user)));
        aimed && !protected
    }
}

/// The records, oldest first, and what's done to them.
#[derive(Debug, Default)]
pub struct Trail {
    pub records: Vec<Record>,
    /// How many of them, from the oldest, the whole trail on disk has.
    kept: usize,
    /// One of those went, or the whole trail on disk isn't this one.
    rewrite: bool,
}

/// What a write puts on disk.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    Whole(Vec<Record>),
    /// Those the whole trail on disk hasn't.
    Latest(Vec<Record>),
}

impl Part {
    /// Writes it among the files of the login `of`; whether it's kept.
    fn keep(&self, of: &FilesOf) -> bool {
        match self {
            Self::Whole(records) => Halves::SendTrail.keep_whole(records, of),
            Self::Latest(records) => {
                let latest = (!records.is_empty()).then_some(records);
                Halves::SendTrail.keep_latest(latest, of)
            }
        }
    }
}

impl Trail {
    /// The trail as it was on disk: the whole one, and the records written
    /// apart since. One in both, after a crash between the two, counts once.
    fn read(whole: Vec<Record>, latest: Vec<Record>) -> Self {
        let mut trail = Self {
            kept: whole.len(),
            records: whole,
            rewrite: false,
        };
        for record in latest {
            trail.add(record);
        }
        // A BACKCORD before 1.9.9 recorded after those apart, which it didn't
        // know of: the oldest go first.
        if !trail.records.is_sorted_by_key(|record| record.at) {
            trail.records.sort_by_key(|record| record.at);
            trail.rewrite = true;
        }
        trail
    }

    /// Has the next write be the whole trail if some of it isn't there yet;
    /// whether that is so.
    fn fold(&mut self) -> bool {
        self.rewrite |= self.kept < self.records.len();
        self.rewrite
    }

    /// What's to be written now: only the newest records, unless there are
    /// more than [`LATEST`] or one of the others went. A whole trail counts
    /// as written from here on.
    fn part(&mut self) -> Part {
        let latest = self.records.get(self.kept..).unwrap_or_default();
        if !self.rewrite && latest.len() <= LATEST {
            return Part::Latest(latest.to_vec());
        }
        self.kept = self.records.len();
        self.rewrite = false;
        Part::Whole(self.records.clone())
    }

    /// Adds a record, unless it's there; the oldest past [`MOST`] go.
    pub fn add(&mut self, record: Record) -> bool {
        if self.records.iter().rev().any(|kept| kept.id == record.id) {
            return false;
        }
        self.records.push(record);
        let over = self.records.len().saturating_sub(MOST);
        self.records.drain(..over);
        self.kept = self.kept.saturating_sub(over);
        true
    }

    /// Takes out the record of message `id`.
    pub fn remove(&mut self, id: &str) -> bool {
        let Some(place) = self.records.iter().rposition(|record| record.id == id) else {
            return false;
        };
        self.records.remove(place);
        if place < self.kept {
            self.kept -= 1;
            self.rewrite = true;
        }
        true
    }
}

/// The trail, and whose it is: the account it was read from disk for.
struct Store {
    trail: Trail,
    owner: Option<String>,
}

static STORE: Mutex<Store> = Mutex::new(Store {
    trail: Trail {
        records: Vec::new(),
        kept: 0,
        rewrite: false,
    },
    owner: None,
});
/// Whose turn it is to write the trail, and what the accounts left had to.
static TURNS: Turns<(Part, FilesOf)> = Turns::new(
    |(part, of)| part.keep(of),
    |(_, first), (_, then)| first.same_login(then),
);
/// The account whose trail was asked to be read.
static ASKED: Mutex<Option<String>> = Mutex::new(None);
/// Counts the trail's changes, so the window reads it again only then.
static VERSION: AtomicU64 = AtomicU64::new(0);
/// A write is waiting.
static SAVING: AtomicBool = AtomicBool::new(false);
/// "Record what I send", as Settings say: off unless turned on.
static RECORDING: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether it records what this account sends.
pub fn recording() -> bool {
    RECORDING.load()
}

/// Turns recording on or off, as Settings' switch does.
pub fn set_recording(on: bool) {
    RECORDING.store(on);
}

/// Counts the trail's changes.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// The records, oldest first.
pub fn records() -> Vec<Record> {
    store().trail.records.clone()
}

/// Reads the trail kept for `me` once, on a thread of its own: as the
/// first message comes, or as the history opens, recording or not.
pub fn start_reading(me: &str) {
    if !cache::keeps_files() {
        return;
    }
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.as_deref() == Some(me) {
        return;
    }
    *asked = Some(me.to_owned());
    let me = me.to_owned();
    backcord_discord::threads::on_its_own("backcord-trail-read", move || load(&me));
}

/// Whether what was read for `me` since `session` is still what `asked` wants,
/// `now` being the cache's session: read across a switch, it may be another
/// account's, or be put where the next one's goes. Linked again meanwhile, the
/// same account's is asked for anew.
pub(crate) fn still_asked(asked: &mut Option<String>, me: &str, session: u64, now: u64) -> bool {
    if asked.as_deref() != Some(me) {
        return false;
    }
    if session != now {
        *asked = None;
    }
    session == now
}

/// Writes the trail and lets go of it, as BACKCORD leaves its account: a
/// write still waiting would keep it as the next account's. It's written on
/// another thread, as that account's whoever is linked by then.
pub(crate) fn leave_account() {
    // First, so one still being read isn't put here after.
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let left = {
        let mut store = store();
        let trail = std::mem::take(&mut store.trail);
        store.owner.take().map(|_| trail)
    };
    if let Some(mut trail) = left
        && let Some(of) = FilesOf::now()
    {
        trail.fold();
        TURNS.leave((trail.part(), of), "backcord-trail-left");
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Whether the trail was read for the account `me`.
pub fn read_for(me: &str) -> bool {
    store().owner.as_deref() == Some(me)
}

/// Reads the trail kept for the account `me`, unless it was; those
/// recorded meanwhile go after it. Another account's go. It reads the
/// disk, so nobody waits for it.
fn load(me: &str) {
    let session = cache::current_session();
    if read_for(me) || !cache::keeps_files() {
        return;
    }
    // Left and signed in again: what was still to write is read too.
    drop(TURNS.turn());
    let (whole, latest) = (cache::send_trail(), cache::send_trail_latest());
    let all = Halves::SendTrail.all_read([whole.is_some(), latest.is_some()]);
    let kept = Trail::read(whole.unwrap_or_default(), latest.unwrap_or_default());
    {
        let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
        if !still_asked(&mut asked, me, session, cache::current_session()) {
            return;
        }
        let mut store = store();
        if store.owner.as_deref() == Some(me) {
            return;
        }
        let caught = std::mem::replace(&mut store.trail, kept);
        if store.owner.is_none() {
            for record in caught.records {
                store.trail.add(record);
            }
        }
        store.owner = Some(me.to_owned());
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    // BACKCORD ended without closing: what was written apart goes in the whole
    // trail at once.
    if all {
        save(true, false);
    }
}

/// Adds a record.
pub fn record(record: Record) {
    if store().trail.add(record) {
        changed();
    }
}

/// Takes out the record of message `id`, deleted.
pub fn remove(id: &str) {
    if store().trail.remove(id) {
        changed();
    }
}

/// Empties the trail, on disk too. Nothing on Discord changes.
pub fn clear() {
    store().trail = Trail {
        rewrite: true,
        ..Trail::default()
    };
    VERSION.fetch_add(1, Ordering::Relaxed);
    if let Some(of) = FilesOf::now() {
        backcord_discord::threads::on_its_own("backcord-trail-clear", move || {
            {
                let _writing = TURNS.turn();
                TURNS.let_go_of(&of);
                Halves::SendTrail.delete(&of);
                // Those recorded meanwhile may have been written, and gone.
                store().trail.rewrite = true;
            }
            // Written over, should the file not have let itself be deleted.
            changed();
        });
    }
}

fn changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
    if !cache::keeps_files() {
        return;
    }
    if !SAVING.swap(true, Ordering::AcqRel) {
        let started = backcord_discord::threads::on_its_own("backcord-trail-save", || {
            std::thread::sleep(SAVE_AFTER);
            SAVING.store(false, Ordering::Release);
            write();
        });
        if !started {
            SAVING.store(false, Ordering::Release);
        }
    }
}

/// Writes what isn't in the whole trail there at once, as BACKCORD closes: the
/// next BACKCORD may be one that reads nothing else.
pub fn flush() {
    save(true, SAVING.swap(false, Ordering::AcqRel));
}

/// Writes what changed of the trail.
fn write() {
    save(false, true);
}

/// Writes what changed of the trail, unless it wasn't read yet. To `fold` is
/// to write all of it when some is only written apart, and nothing otherwise,
/// but for a change `waiting`.
fn save(fold: bool, waiting: bool) {
    let _writing = TURNS.turn();
    let (part, of, owner) = {
        let mut store = store();
        if store.owner.is_none() || (fold && !store.trail.fold() && !waiting) {
            return;
        }
        // Whose it is, while it's the store's: left from here on, it's still
        // written as that login's.
        let Some(of) = FilesOf::now() else {
            return;
        };
        (store.trail.part(), of, store.owner.clone())
    };
    if part.keep(&of) {
        TURNS.let_go_of(&of);
        return;
    }
    let mut store = store();
    if store.owner == owner {
        store.trail.rewrite = true;
    } else {
        // Left meanwhile, nobody else has it any more.
        TURNS.put_back((part, of), "backcord-trail-left");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trail still being read as the account is switched was put where the
    /// next account's goes, and written as its own.
    #[test]
    fn what_is_read_across_a_switch_is_nobodys() {
        let mut asked = Some("ann".to_owned());
        assert!(still_asked(&mut asked, "ann", 1, 1));
        // Left, then Bob's is asked for.
        assert!(!still_asked(&mut None, "ann", 1, 1));
        asked = Some("bob".into());
        assert!(!still_asked(&mut asked, "ann", 1, 2));
        assert_eq!(asked.as_deref(), Some("bob"), "his goes on");
        // Linked again as it was read: asked for anew.
        assert!(!still_asked(&mut asked, "bob", 2, 3));
        assert_eq!(asked, None);
    }

    /// A record of message `id` sent `at`, in a server's #general or a DM.
    pub(crate) fn record(id: &str, at: u64, dm: bool) -> Record {
        Record {
            id: id.into(),
            channel: if dm { "21".into() } else { "11".into() },
            guild: (!dm).then(|| "10".into()),
            at,
            content: format!("message {id}"),
            preview: format!("message {id}"),
            place: if dm { "Sam".into() } else { "#general".into() },
            server: (!dm).then(|| "Fake Server".into()),
            recipients: if dm { vec!["31".into()] } else { vec![] },
            ..Default::default()
        }
    }

    #[test]
    fn a_record_says_where_it_went_and_links_to_it() {
        let message = Message {
            id: "175928847299117063".into(),
            channel_id: "11".into(),
            content: "hello\nthere".into(),
            forwarded: true,
            reply: Some(backcord_discord::message::Reply::Unknown { id: "9".into() }),
            ..Default::default()
        };
        let sent = Record::of(
            &message,
            Some("10".into()),
            Some("Fake Server".into()),
            "#general".into(),
            vec!["31".into()],
        );
        assert_eq!(
            sent.link,
            "https://discord.com/channels/10/11/175928847299117063"
        );
        assert_eq!(sent.at, 1_462_015_105_796);
        assert_eq!(sent.preview, "hello there");
        assert_eq!(sent.destination(), "Fake Server › #general");
        assert_eq!(sent.reply.as_deref(), Some("9"));
        assert!(sent.forwarded && sent.recipients.is_empty());
        let long = "a ".repeat(100);
        assert!(preview(&long).chars().count() <= PREVIEW);
    }

    #[test]
    fn the_trail_keeps_each_message_once_and_lets_deleted_ones_go() {
        let mut trail = Trail::default();
        assert!(trail.add(record("1", 1, false)));
        assert!(!trail.add(record("1", 1, false)), "once");
        assert!(trail.add(record("2", 2, true)));
        assert!(trail.remove("1"));
        assert!(!trail.remove("1"));
        assert_eq!(trail.records.len(), 1);
    }

    /// Each message sent wrote all 20,000 again.
    #[test]
    fn only_the_newest_records_are_written_until_an_older_one_goes() {
        let sent = |id: u64| record(&id.to_string(), id, false);
        let mut trail = Trail::read((0..1000).map(sent).collect(), vec![sent(1000)]);
        trail.add(sent(1001));
        assert_eq!(trail.part(), Part::Latest(vec![sent(1000), sent(1001)]));
        // A new one deleted leaves the whole trail as it is.
        assert!(trail.remove("1001"));
        assert_eq!(trail.part(), Part::Latest(vec![sent(1000)]));
        // An older one is only in the whole trail, which goes without it.
        assert!(trail.remove("3"));
        let Part::Whole(whole) = trail.part() else {
            panic!("the whole trail");
        };
        assert_eq!(whole.len(), 1000);
        assert!(!whole.iter().any(|record| record.id == "3"));
        assert_eq!(trail.part(), Part::Latest(vec![]));
        // What's read is what was there, once, after a crash in between too.
        let again = Trail::read(whole, vec![sent(1000)]);
        assert_eq!(again.records, trail.records);
        // Recorded by an earlier BACKCORD, which reads only the whole trail,
        // after those apart: they're put in order.
        let mut mixed = Trail::read(vec![sent(1), sent(3)], vec![sent(2)]);
        assert_eq!(mixed.records, [sent(1), sent(2), sent(3)]);
        assert!(matches!(mixed.part(), Part::Whole(_)));
        // Past so many, all is written once.
        for id in 0..=LATEST as u64 {
            trail.add(sent(2000 + id));
        }
        assert!(matches!(trail.part(), Part::Whole(_)));
        // As BACKCORD closes, all goes in the whole trail.
        assert!(!trail.fold(), "it's all there");
        trail.add(sent(9000));
        assert!(trail.fold());
        assert!(matches!(trail.part(), Part::Whole(whole) if whole == trail.records));
        // The oldest going at the most kept isn't a change to write.
        let mut full = Trail::read((0..MOST as u64).map(sent).collect(), vec![]);
        full.add(sent(MOST as u64));
        assert_eq!(full.part(), Part::Latest(vec![sent(MOST as u64)]));
    }

    #[test]
    fn filters_narrow_by_words_destination_kind_and_period() {
        const DAY: u64 = 24 * 60 * 60 * 1000;
        let now = 100 * DAY;
        let mut photo = record("1", now - DAY / 2, false);
        photo.media = vec!["https://cdn/x.png".into()];
        let mut old_reply = record("2", now - 10 * DAY, true);
        old_reply.reply = Some("7".into());
        let mut forward = record("3", now - 40 * DAY, false);
        forward.forwarded = true;
        let records = [photo, old_reply, forward];
        let kept = |filter: &Filter| -> Vec<&str> {
            records
                .iter()
                .filter(|record| filter.keeps(record, now, now - DAY / 4))
                .map(|record| record.id.as_str())
                .collect()
        };
        assert_eq!(kept(&Filter::default()), ["1", "2", "3"]);
        let words = Filter {
            words: "message 2".into(),
            ..Filter::default()
        };
        assert_eq!(kept(&words), ["2"]);
        let dms = Filter {
            destination: Some("Sam".into()),
            ..Filter::default()
        };
        assert_eq!(kept(&dms), ["2"]);
        for (kind, ids) in [
            (Kind::Text, vec!["2"]),
            (Kind::Media, vec!["1"]),
            (Kind::Forwarded, vec!["3"]),
            (Kind::Replies, vec!["2"]),
        ] {
            let filter = Filter {
                kind,
                ..Filter::default()
            };
            assert_eq!(kept(&filter), ids, "{kind:?}");
        }
        for (period, ids) in [
            (Period::Today, vec![]),
            (Period::Week, vec!["1"]),
            (Period::Month, vec!["1", "2"]),
        ] {
            let filter = Filter {
                period,
                ..Filter::default()
            };
            assert_eq!(kept(&filter), ids, "{period:?}");
        }
    }

    #[test]
    fn protections_and_the_target_keep_messages_from_a_purge() {
        let server = record("1", 1, false);
        let dm = record("2", 1, true);
        let allowed = |protection: &Protection| {
            [&server, &dm]
                .iter()
                .filter(|record| protection.allows(record))
                .map(|record| record.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(allowed(&Protection::default()), ["1", "2"]);
        let only = |target| Protection {
            target,
            ..Protection::default()
        };
        assert_eq!(allowed(&only(Target::Dms)), ["2"]);
        assert_eq!(allowed(&only(Target::Servers)), ["1"]);
        for protection in [
            Protection {
                all_dms: true,
                ..Protection::default()
            },
            Protection {
                channels: vec!["21".into()],
                ..Protection::default()
            },
            Protection {
                users: vec!["31".into()],
                ..Protection::default()
            },
        ] {
            assert_eq!(allowed(&protection), ["1"], "{protection:?}");
        }
    }
}
