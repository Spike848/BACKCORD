//! What Discord changed, noticed by BACKCORD as it runs: gateway events and
//! opcodes it doesn't know, answers it can't read, fields it needs that are
//! gone or of another type, requests refused in a way not seen before on
//! their route, and kinds (of messages, channels, components, relationships)
//! newer than it. Settings' "What Discord changed" lists them.
//!
//! Only names and shapes are kept: an event's name and its fields', a route with every id
//! taken out, a status, an error code, a field's name and its JSON type.
//! Never a value, an id, a person's name, a message or a token. It holds by
//! construction: the fields and places are BACKCORD's own words, a route
//! keeps only the words in [`ROUTE_WORDS`], an event's name only capitals, a new
//! event's fields only names in small letters ([`plain`]), and a number only what's small enough to be a kind or a code ([`What::safe`]).
//!
//! It asks Discord nothing and sends nothing. Whoever reads a payload calls
//! here only once it failed to, so what works costs nothing; what fails costs
//! a lookup in a map of at most [`MOST`]. The file, `discord-changes.json`, is
//! written by the kept files' thread, at most once per [`EVERY`] and as
//! BACKCORD ends.

use std::{
    cell::RefCell,
    collections::HashMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const FILE: &str = "discord-changes.json";
/// The most changes kept: past it, the one last seen the longest ago goes.
const MOST: usize = 200;
/// The file is written at most this often while BACKCORD runs.
const EVERY: Duration = Duration::from_secs(60);
/// What a name, a route or a place reads when it can't be told safely.
const UNNAMED: &str = "(unnamed)";
/// The largest number kept as an opcode or a kind, and as an error code: an
/// id is far larger.
const MOST_KIND: u64 = 9_999;
const MOST_CODE: u64 = 99_999_999;
/// The error code of a body that isn't as Discord wants it.
const INVALID_FORM_BODY: u64 = 50035;
/// The most fields kept of a new event, and the most items looked at in each
/// of its lists.
const MOST_FIELDS: usize = 64;
const MOST_ITEMS: usize = 16;

/// A JSON value's type, or that it isn't there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Missing,
    Null,
    Bool,
    Number,
    Text,
    List,
    Object,
}

impl Shape {
    fn of(value: Option<&Value>) -> Self {
        match value {
            None => Self::Missing,
            Some(Value::Null) => Self::Null,
            Some(Value::Bool(_)) => Self::Bool,
            Some(Value::Number(_)) => Self::Number,
            Some(Value::String(_)) => Self::Text,
            Some(Value::Array(_)) => Self::List,
            Some(Value::Object(_)) => Self::Object,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Null => "null",
            Self::Bool => "true/false",
            Self::Number => "number",
            Self::Text => "text",
            Self::List => "list",
            Self::Object => "object",
        }
    }
}

/// A field of a new event, by its path in it (`voice_states[].user_id`), and
/// its type: never what it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    path: String,
    shape: Shape,
}

impl Field {
    fn of(path: &str, value: &Value) -> Self {
        Self {
            path: path.to_owned(),
            shape: Shape::of(Some(value)),
        }
    }

    /// Whether it may be kept: each step is a field's name, or [`UNNAMED`].
    fn safe(&self) -> bool {
        self.path.split('.').count() <= 3
            && self.path.split('.').all(|step| {
                let name = step.strip_suffix("[]").unwrap_or(step);
                step == "[]" || name == UNNAMED || plain(name)
            })
    }
}

/// Whether `name` reads as a field's, `like_this`: no id, code or token does.
fn plain(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
}

/// The fields of an event's `data`, two levels deep.
fn shapes(data: &Value) -> Vec<Field> {
    let mut found = Vec::new();
    shapes_in(data, "", true, &mut found);
    found
}

/// Adds the fields of `value`, which is at `path`, and those one level
/// `deeper`.
fn shapes_in(value: &Value, path: &str, deeper: bool, found: &mut Vec<Field>) {
    match value {
        Value::Object(fields) => {
            // One with ids for names is a map, whose names may be anyone's.
            let map = fields
                .keys()
                .any(|name| name.starts_with(|first: char| first.is_ascii_digit()));
            for (name, inner) in fields.iter().take(MOST_FIELDS) {
                let name = if !map && plain(name) { name } else { UNNAMED };
                let path = if path.is_empty() {
                    name.to_owned()
                } else {
                    format!("{path}.{name}")
                };
                learn(found, Field::of(&path, inner));
                if deeper {
                    shapes_in(inner, &path, false, found);
                }
            }
        }
        Value::Array(items) => {
            let path = format!("{path}[]");
            for item in items.iter().take(MOST_ITEMS) {
                learn(found, Field::of(&path, item));
                if item.is_object() {
                    shapes_in(item, &path, deeper, found);
                }
            }
        }
        _ => {}
    }
}

/// Adds `field` to those `found`, once and while there's room.
fn learn(found: &mut Vec<Field>, field: Field) {
    if found.len() < MOST_FIELDS && !found.contains(&field) {
        found.push(field);
    }
}

/// One thing Discord changed.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// A gateway event BACKCORD doesn't know, by its name.
    Event(String),
    /// A gateway opcode it doesn't know.
    Opcode(u64),
    /// A voice or stream gateway's.
    VoiceOpcode(u64),
    /// Something that isn't what BACKCORD reads there: a route, or a place.
    Unreadable(String),
    /// A field BACKCORD needs, gone or of another type.
    Field {
        place: String,
        field: String,
        wanted: Shape,
        found: Shape,
    },
    /// A route that refused a request with a status and code BACKCORD has no
    /// words for.
    Refused {
        route: String,
        status: u16,
        code: Option<u64>,
    },
    /// A kind newer than BACKCORD: of what, and its number.
    Kind { of: String, number: u64 },
}

impl What {
    /// What happened, in English, for the interface to translate.
    pub fn title(&self) -> &'static str {
        match self {
            Self::Event(_) => "New event",
            Self::Opcode(_) => "New gateway message",
            Self::VoiceOpcode(_) => "New call message",
            Self::Unreadable(_) => "Answer BACKCORD can't read",
            Self::Field {
                found: Shape::Missing,
                ..
            } => "Field gone",
            Self::Field { .. } => "Field of another type",
            Self::Refused { .. } => "Request refused in a new way",
            Self::Kind { .. } => "New kind",
        }
    }

    /// Its names and shapes, as code says them: the same in every language.
    pub fn detail(&self) -> String {
        match self {
            Self::Event(name) => name.clone(),
            Self::Opcode(op) | Self::VoiceOpcode(op) => format!("op {op}"),
            Self::Unreadable(place) => place.clone(),
            Self::Field {
                place,
                field,
                wanted,
                found,
            } => format!("{place}: {field}, {} -> {}", wanted.name(), found.name()),
            Self::Refused {
                route,
                status,
                code: Some(code),
            } => format!("{route}: {status}, code {code}"),
            Self::Refused { route, status, .. } => format!("{route}: {status}"),
            Self::Kind { of, number } => format!("{of} {number}"),
        }
    }

    /// Whether it may be kept: nothing in it is long or odd enough to be
    /// more than a name or a code. Asked of all that comes in, the file's too.
    fn safe(&self) -> bool {
        let small = |number: &u64| *number <= MOST_KIND;
        match self {
            Self::Event(name) => named(name),
            Self::Opcode(op) | Self::VoiceOpcode(op) => small(op),
            Self::Unreadable(place) => worded(place),
            Self::Field { place, field, .. } => worded(place) && worded(field),
            Self::Refused { route, code, .. } => {
                worded(route) && code.is_none_or(|code| code <= MOST_CODE)
            }
            Self::Kind { of, number } => worded(of) && small(number),
        }
    }
}

/// Whether `text` has a run of more digits than a version or a status has: an
/// id does.
fn long_number(text: &str) -> bool {
    text.split(|letter: char| !letter.is_ascii_digit())
        .any(|digits| digits.len() > 3)
}

/// Whether `name` reads as an event's: SOMETHING_LIKE_THIS_V2.
fn named(name: &str) -> bool {
    name == UNNAMED
        || (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
            && !long_number(name)
}

/// Whether `words` can be a place, a field or a route of BACKCORD's own.
fn worded(words: &str) -> bool {
    words == UNNAMED
        || (1..=160).contains(&words.len())
            && words
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b" _-./:@".contains(&byte))
            && !long_number(words)
}

/// A change, and when it was seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub what: What,
    /// When it was first and last seen, in milliseconds since 1970.
    pub first: u64,
    pub last: u64,
    pub count: u64,
    /// Discord's build number when it was first seen, or as soon after as
    /// BACKCORD knew it; 0 until then.
    #[serde(default)]
    pub build: u64,
    /// A new event's fields, all those seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
}

impl Change {
    /// Its fields and their types, as code says them; empty for none.
    pub fn fields_text(&self) -> String {
        let fields: Vec<String> = self
            .fields
            .iter()
            .map(|field| format!("{}: {}", field.path, field.shape.name()))
            .collect();
        fields.join(", ")
    }
}

/// The file.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    looked: u64,
    changes: Vec<Change>,
}

#[derive(Debug, Default)]
struct Book {
    changes: HashMap<What, Change>,
    /// When the page was last opened.
    looked: u64,
    /// Where it's kept, once what it had was read.
    file: Option<PathBuf>,
    dirty: bool,
    written: Option<Instant>,
}

impl Book {
    /// Counts `what` as seen `now`, with Discord's `build`, 0 when not known.
    fn note(&mut self, what: What, now: u64, build: u64) {
        if !what.safe() {
            return;
        }
        if let Some(change) = self.changes.get_mut(&what) {
            change.last = now;
            change.count = change.count.saturating_add(1);
            if change.build == 0 {
                change.build = build;
            }
        } else {
            self.keep_newest(MOST - 1);
            let change = Change {
                what: what.clone(),
                first: now,
                last: now,
                count: 1,
                build,
                fields: Vec::new(),
            };
            self.changes.insert(what, change);
        }
        self.touched();
    }

    /// Something changed: written now, or once [`EVERY`] has passed.
    fn touched(&mut self) {
        self.dirty = true;
        if self.written.is_none_or(|at| at.elapsed() >= EVERY) {
            self.write();
        }
    }

    /// Adds to a change what `fields` it came with.
    fn shaped(&mut self, what: &What, fields: Vec<Field>) {
        let Some(change) = self.changes.get_mut(what) else {
            return;
        };
        let known = change.fields.len();
        for field in fields.into_iter().filter(Field::safe) {
            learn(&mut change.fields, field);
        }
        self.dirty |= change.fields.len() != known;
    }

    /// Lets go of a change BACKCORD follows now.
    fn forget(&mut self, what: &What) {
        if self.changes.remove(what).is_some() {
            self.touched();
        }
    }

    /// Lets those last seen the longest ago go, down to `most`.
    fn keep_newest(&mut self, most: usize) {
        while self.changes.len() > most {
            let oldest = self
                .changes
                .values()
                .min_by_key(|change| change.last)
                .map(|change| change.what.clone());
            let Some(oldest) = oldest else {
                return;
            };
            self.changes.remove(&oldest);
        }
    }

    /// Takes in what the file had, under what was seen meanwhile.
    fn take(&mut self, kept: Kept) {
        self.looked = self.looked.max(kept.looked);
        for mut old in kept.changes {
            // One noted before BACKCORD knew it's of no use isn't new either.
            let ignored = matches!(&old.what, What::Event(name) if ignored(name));
            if !old.what.safe() || ignored {
                continue;
            }
            let fields = std::mem::take(&mut old.fields);
            let what = old.what.clone();
            if let Some(change) = self.changes.get_mut(&old.what) {
                change.first = change.first.min(old.first);
                change.last = change.last.max(old.last);
                change.count = change.count.saturating_add(old.count);
                if old.build != 0 {
                    change.build = old.build;
                }
            } else {
                self.changes.insert(old.what.clone(), old);
            }
            self.shaped(&what, fields);
        }
        // Once all are in, whichever order the file has them in.
        self.keep_newest(MOST);
    }

    fn newest_first(&self) -> Vec<Change> {
        let mut changes: Vec<Change> = self.changes.values().cloned().collect();
        changes.sort_by(|a, b| {
            (b.last, b.first)
                .cmp(&(a.last, a.first))
                .then_with(|| a.what.detail().cmp(&b.what.detail()))
        });
        changes
    }

    /// Hands the file to the thread that writes the kept ones.
    fn write(&mut self) {
        let Some(file) = &self.file else {
            return;
        };
        if !self.dirty {
            return;
        }
        let kept = Kept {
            looked: self.looked,
            changes: self.newest_first(),
        };
        let written = serde_json::to_vec(&kept)
            .map_err(std::io::Error::from)
            .and_then(|bytes| crate::kept_file::write_soon(file, bytes));
        if let Err(error) = written {
            tracing::debug!(%error, "what Discord changed wasn't kept");
        }
        self.dirty = false;
        self.written = Some(Instant::now());
    }
}

static BOOK: LazyLock<Mutex<Book>> = LazyLock::new(Mutex::default);

thread_local! {
    /// A test's own book, as tests share one process.
    static OWN: RefCell<Option<Book>> = const { RefCell::new(None) };
}

fn with<T>(act: impl FnOnce(&mut Book) -> T) -> T {
    OWN.with(|own| match own.borrow_mut().as_mut() {
        Some(book) => act(book),
        None => act(&mut BOOK.lock().unwrap_or_else(PoisonError::into_inner)),
    })
}

/// An empty book for this thread alone, kept nowhere: for tests.
#[doc(hidden)]
pub fn on_this_thread_alone() {
    OWN.with(|own| *own.borrow_mut() = Some(Book::default()));
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

fn note(what: What) {
    let now = now_ms();
    let build = crate::client::known_build_number();
    with(|book| book.note(what, now, build));
}

/// Keeps the changes in `root` from now on, on top of those it has: read on a
/// thread of its own, as a slow disk may hold it a while.
pub fn start(root: &Path) {
    let file = root.join(FILE);
    let read = move || {
        let kept = crate::kept_file::read(&file);
        with(|book| {
            book.take(kept);
            book.file = Some(file);
            book.write();
        });
    };
    if let Err(error) = std::thread::Builder::new()
        .name("discord-changes".into())
        .spawn(read)
    {
        tracing::debug!(%error, "what Discord changed isn't kept");
    }
}

/// Writes what the file doesn't have yet, as BACKCORD ends.
pub fn finish() {
    with(Book::write);
}

/// The changes, the newest first.
pub fn list() -> Vec<Change> {
    with(|book| book.newest_first())
}

/// The page opens: when it did last, 0 for never, which tells what's new.
pub fn look() -> u64 {
    let now = now_ms();
    with(|book| {
        // What's never been looked at has nothing to write.
        book.dirty |= !book.changes.is_empty();
        std::mem::replace(&mut book.looked, now)
    })
}

/// Forgets them all, in the file too.
pub fn clear() {
    with(|book| {
        book.changes.clear();
        book.dirty = true;
        book.write();
    });
}

/// `changes` as text to paste where they get fixed: as anonymous as they are.
/// `version` is BACKCORD's.
pub fn report(version: &str, changes: &[Change]) -> String {
    let day = |ms: u64| {
        i64::try_from(ms)
            .ok()
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|at| at.format("%Y-%m-%d").to_string())
            .unwrap_or_default()
    };
    let mut report = format!(
        "What Discord changed, as BACKCORD {version} noticed. Discord build now: {}\n",
        crate::client::known_build_number()
    );
    for change in changes {
        let fields = match change.fields_text() {
            none if none.is_empty() => none,
            fields => format!(" | fields {fields}"),
        };
        let _ = writeln!(
            report,
            "- {}: {} | {} to {}, {} times, build {}{fields}",
            change.what.title(),
            change.what.detail(),
            day(change.first),
            day(change.last),
            change.count,
            change.build,
        );
    }
    report
}

/// Gateway events Discord's own client listens to and BACKCORD has no use
/// for: known, so nothing changed.
const IGNORED_EVENTS: &[&str] = &[
    "APPLICATION_COMMAND_PERMISSIONS_UPDATE",
    "AUTHENTICATOR_CREATE",
    "AUTHENTICATOR_DELETE",
    "AUTHENTICATOR_UPDATE",
    "AUTH_SESSION_CHANGE",
    "AUTO_MODERATION_ACTION_EXECUTION",
    "AUTO_MODERATION_MENTION_RAID_DETECTION",
    "AUTO_MODERATION_RULE_CREATE",
    "AUTO_MODERATION_RULE_DELETE",
    "AUTO_MODERATION_RULE_UPDATE",
    "BURST_CREDIT_BALANCE_UPDATE",
    "CHANNEL_PINS_ACK",
    "CHANNEL_PINS_UPDATE",
    "CHANNEL_STATUSES",
    "CHANNEL_UNREAD_UPDATE",
    "CHANNEL_UPDATE_PARTIAL",
    "CONSOLE_COMMAND_UPDATE",
    "CREATOR_MONETIZATION_RESTRICTIONS_UPDATE",
    "DM_SETTINGS_UPSELL_SHOW",
    "EMBEDDED_ACTIVITY_UPDATE",
    "ENTITLEMENT_CREATE",
    "ENTITLEMENT_DELETE",
    "ENTITLEMENT_UPDATE",
    "FORUM_UNREADS",
    "GAME_INVITE_CREATE",
    "GAME_INVITE_DELETE",
    "GAME_INVITE_DELETE_MANY",
    "GAME_RELATIONSHIP_ADD",
    "GAME_RELATIONSHIP_REMOVE",
    "GENERIC_PUSH_NOTIFICATION_SENT",
    "GIFT_CODE_CREATE",
    "GIFT_CODE_UPDATE",
    "GUILD_APPLICATION_COMMAND_COUNTS_UPDATE",
    "GUILD_APPLIED_BOOSTS_UPDATE",
    "GUILD_DIRECTORY_ENTRY_CREATE",
    "GUILD_DIRECTORY_ENTRY_DELETE",
    "GUILD_DIRECTORY_ENTRY_UPDATE",
    "GUILD_FEATURE_ACK",
    "GUILD_INTEGRATIONS_UPDATE",
    "INTEGRATION_CREATE",
    "INTEGRATION_DELETE",
    "INTEGRATION_UPDATE",
    "INVITE_CREATE",
    "INVITE_DELETE",
    "LAST_MESSAGES",
    "LIBRARY_APPLICATION_UPDATE",
    "LOBBY_CREATE",
    "LOBBY_DELETE",
    "LOBBY_MEMBER_CONNECT",
    "LOBBY_MEMBER_DISCONNECT",
    "LOBBY_MEMBER_UPDATE",
    "LOBBY_MESSAGE",
    "LOBBY_UPDATE",
    "NOTIFICATION_CENTER_ITEMS_ACK",
    "NOTIFICATION_CENTER_ITEM_COMPLETED",
    "NOTIFICATION_CENTER_ITEM_CREATE",
    "NOTIFICATION_CENTER_ITEM_DELETE",
    "OAUTH2_TOKEN_REVOKE",
    "PAYMENT_UPDATE",
    "PRESENCES_REPLACE",
    "PRIVATE_CHANNEL_INTEGRATION_CREATE",
    "PRIVATE_CHANNEL_INTEGRATION_DELETE",
    "PRIVATE_CHANNEL_INTEGRATION_UPDATE",
    // Undocumented; by its name, that a reaction's push notification went.
    // The reaction itself comes as MESSAGE_REACTION_ADD.
    "REACTION_NOTIFICATION_SENT",
    "RECENT_MENTION_DELETE",
    "SPEED_TEST_CREATE",
    "SPEED_TEST_DELETE",
    "SPEED_TEST_SERVER_UPDATE",
    "SPEED_TEST_UPDATE",
    "SUBSCRIPTION_CREATE",
    "SUBSCRIPTION_DELETE",
    "SUBSCRIPTION_UPDATE",
    "THREAD_MEMBER_LIST_UPDATE",
    "USER_ACHIEVEMENT_UPDATE",
    "USER_CONNECTIONS_LINK_CALLBACK",
    "USER_MERGE_OPERATION_COMPLETED",
    "USER_NON_CHANNEL_ACK",
    "USER_PAYMENT_BROWSER_CHECKOUT_DONE",
    "USER_PAYMENT_CLIENT_ADD",
    "USER_PAYMENT_SOURCES_UPDATE",
    "USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_CREATE",
    "USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_UPDATE",
    "USER_SETTINGS_UPDATE",
    "USER_SUBSCRIPTIONS_UPDATE",
    "VIRTUAL_CURRENCY_BALANCE_UPDATE",
];

fn ignored(name: &str) -> bool {
    IGNORED_EVENTS.contains(&name)
}

/// A gateway event BACKCORD doesn't handle came.
pub fn event(name: &str) {
    event_with(name, &Value::Null);
}

/// The same, with its `data`, whose fields' names and types are kept.
pub fn event_with(name: &str, data: &Value) {
    if ignored(name) {
        return;
    }
    let name = if named(name) { name } else { UNNAMED };
    let what = What::Event(name.to_owned());
    note(what.clone());
    let fields = shapes(data);
    with(|book| book.shaped(&what, fields));
}

/// An event told as new could be read after all: it isn't new any longer.
pub(crate) fn event_read(name: &str) {
    let what = What::Event(name.to_owned());
    with(|book| book.forget(&what));
}

/// A gateway message with an opcode BACKCORD doesn't act on came. Those it
/// only sends never do.
pub(crate) fn opcode(op: u64) {
    note(What::Opcode(op));
}

/// The last opcode of the voice gateway BACKCORD knows of, used or not.
pub(crate) const LAST_VOICE_OPCODE: u64 = 31;

/// A message on a call's or a stream's gateway with an opcode past
/// [`LAST_VOICE_OPCODE`] came.
pub(crate) fn voice_opcode(op: u64) {
    note(What::VoiceOpcode(op));
}

/// A binary message on a call's or a stream's gateway couldn't be read.
pub(crate) fn unreadable_voice(op: u8) {
    if u64::from(op) > LAST_VOICE_OPCODE {
        voice_opcode(op.into());
    } else {
        note(What::Unreadable(format!("voice op {op}")));
    }
}

/// What came from `place` isn't JSON.
pub(crate) fn unreadable(place: &'static str) {
    note(What::Unreadable(place.to_owned()));
}

/// An answer from `place`, a route as [`route`] gives it, isn't a list, or has
/// none as `field`: `found` is what's there, if anything is.
pub(crate) fn not_a_list(place: &'static str, field: Option<&'static str>, found: Option<&Value>) {
    note(What::Field {
        place: place.to_owned(),
        field: field.unwrap_or("whole answer").to_owned(),
        wanted: Shape::List,
        found: Shape::of(found),
    });
}

/// An answer from `path` isn't the JSON BACKCORD reads there.
pub(crate) fn unreadable_answer(path: &str) {
    note(What::Unreadable(route(path)));
}

/// A kind newer than BACKCORD came: of `of`, its number.
pub(crate) fn kind(of: &'static str, number: u64) {
    note(What::Kind {
        of: of.to_owned(),
        number,
    });
}

/// What's at `path` in `value`, its keys split by dots.
fn at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(value, |value, key| value.get(key))
}

/// BACKCORD couldn't read `value`, a `place`: which of the fields it needs are
/// gone or changed. Whether any did.
pub(crate) fn fields(place: &'static str, value: &Value, wanted: &[(&'static str, Shape)]) -> bool {
    let mut changed = false;
    for (field, wanted) in wanted {
        let found = Shape::of(at(value, field));
        if found != *wanted {
            changed = true;
            note(What::Field {
                place: place.to_owned(),
                field: (*field).to_owned(),
                wanted: *wanted,
                found,
            });
        }
    }
    changed
}

/// [`fields`], told as unreadable when those are all as they were.
pub(crate) fn broken(place: &'static str, value: &Value, wanted: &[(&'static str, Shape)]) {
    if !fields(place, value, wanted) {
        unreadable(place);
    }
}

/// The text an answer from `place`, a route as [`route`] gives it, must have as
/// `field`.
pub(crate) fn text<'a>(
    place: &'static str,
    answer: &'a Value,
    field: &'static str,
) -> Option<&'a str> {
    let text = answer[field].as_str();
    if text.is_none() {
        fields(place, answer, &[(field, Shape::Text)]);
    }
    text
}

/// Discord's error codes BACKCORD acts on, or that tell of what the person
/// asked rather than of how: those from 10000 on, "Unknown something", are
/// too, on a 404.
const KNOWN_CODES: &[u64] = &[
    20011, 20013, 20042, 30001, 30003, 30007, 30008, 30018, 30019, 40002, 40003, 40007, 40011,
    40012, 40032, 40069, 50001, 50013, 50020, 50045, 50050, 50051, 50054, 50097, 50164, 50270,
    60003, 60005, 60008, 70007, 70009, 80000, 80004, 80007, 100021, 100023, 100024, 101988, 110000,
    160014, 228980, 637268,
];

/// The errors of a form's field that tell of its type rather than of what the
/// person wrote in it.
const SHAPE_ERRORS: &[&str] = &[
    "BASE_TYPE_BAD_TYPE",
    "BASE_TYPE_REQUIRED",
    "BOOLEAN_TYPE_CONVERT",
    "DICT_TYPE_CONVERT",
    "ENUM_TYPE_COERCE",
    "LIST_TYPE_CONVERT",
    "MODEL_TYPE_CONVERT",
    "NUMBER_TYPE_COERCE",
    "STRING_TYPE_CONVERT",
    "UNION_TYPE_CHOICES",
];

/// Whether a refused form's `errors` have one of [`SHAPE_ERRORS`], at most
/// `deep` levels in.
fn misshapen(errors: &Value, deep: usize) -> bool {
    if deep == 0 {
        return false;
    }
    match errors {
        Value::Object(fields) => {
            fields
                .get("code")
                .and_then(Value::as_str)
                .is_some_and(|code| SHAPE_ERRORS.contains(&code))
                || fields.values().any(|value| misshapen(value, deep - 1))
        }
        Value::Array(list) => list.iter().any(|value| misshapen(value, deep - 1)),
        _ => false,
    }
}

/// Whether `path` is a stream's preview, `/streams/KEY/preview`.
fn is_stream_preview(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or_default();
    path.contains("/streams/") && path.ends_with("/preview")
}

/// Discord refused a request: kept when it answers as if the route weren't
/// there, or its body weren't right, and BACKCORD doesn't know the code.
pub(crate) fn refused(method: &str, path: &str, status: u16, body: &Value) {
    let code = body["code"].as_u64();
    let known = code.is_some_and(|code| KNOWN_CODES.contains(&code));
    let new = match status {
        410 => true,
        // A code of 0, or none, is the route's own "404: Not Found".
        // A stream without a preview yet answers the same: nothing changed.
        404 if is_stream_preview(path) => false,
        404 => !known && !code.is_some_and(|code| (10_000..20_000).contains(&code)),
        400 if body["captcha_key"].is_array() => false,
        400 if code == Some(INVALID_FORM_BODY) => misshapen(&body["errors"], 12),
        400 => !known,
        _ => false,
    };
    if !new {
        return;
    }
    let method = match method {
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" => method,
        _ => "OTHER",
    };
    note(What::Refused {
        route: format!("{method} {}", route(path)),
        status,
        code: code.filter(|code| *code <= MOST_CODE),
    });
}

/// The words of Discord's routes that BACKCORD asks: any other part of a path
/// may be an id, a code, a token or a name, and is taken out.
const ROUTE_WORDS: &[&str] = &[
    "@me",
    "access-token",
    "ack",
    "ack-bulk",
    "activities",
    "age-verification",
    "agreements",
    "analytics",
    "answers",
    "application-command-index",
    "application-directory-static",
    "applications",
    "assets",
    "attachments",
    "audit-logs",
    "auth",
    "authorize",
    "authorize-ip",
    "auto-moderation",
    "autocomplete",
    "avatars",
    "badges",
    "balance",
    "bans",
    "billing",
    "bot",
    "bulk-ban",
    "bulk-delete",
    "bulk-leave",
    "call",
    "callback",
    "cancel",
    "categories",
    "channels",
    "claim-reward",
    "claimed",
    "clan",
    "codes-verification",
    "collectibles-categories",
    "collectibles-products",
    "collectibles-purchases",
    "collectibles-shop",
    "commands",
    "conditional",
    "configuration",
    "connections",
    "consent",
    "content-inventory",
    "credentials",
    "crosspost",
    "custom-call-sounds",
    "delete",
    "disable",
    "dismiss",
    "dismissible-content",
    "email",
    "email-settings",
    "emojis",
    "enable",
    "enroll",
    "entitlements",
    "exceptions",
    "experiments",
    "expire",
    "external-assets",
    "family-center",
    "finish",
    "followers",
    "forgot",
    "friend-suggestions",
    "games",
    "gifs",
    "gift-codes",
    "gifts",
    "guilds",
    "harvest",
    "heartbeat",
    "hydrate",
    "hypesquad",
    "id",
    "ignore",
    "incident-actions",
    "instances",
    "integrations",
    "interaction-data",
    "interactions",
    "invites",
    "items",
    "leave",
    "link-code",
    "linked-users",
    "login",
    "logout",
    "member",
    "member-counts",
    "member-ids",
    "member-verification",
    "members",
    "members-search",
    "mentions",
    "menu",
    "message",
    "message-requests",
    "messages",
    "metadata",
    "mfa",
    "new-member-action",
    "new-member-actions",
    "new-member-welcome",
    "notes",
    "notification-center",
    "notify",
    "oauth2",
    "onboarding",
    "onboarding-responses",
    "one-time-login",
    "online",
    "outbox",
    "passwordless",
    "payment-sources",
    "payments",
    "payouts",
    "permissions",
    "phone",
    "phone-verifications",
    "pincode",
    "pins",
    "polls",
    "pomelo-attempt",
    "post-data",
    "powerups",
    "premium",
    "preview",
    "profile",
    "prune",
    "public",
    "public-keys",
    "published-listings",
    "purchase",
    "quests",
    "reactions",
    "read-states",
    "recipients",
    "redeem",
    "refresh-urls",
    "regions",
    "register",
    "relationships",
    "remote-auth",
    "reporting",
    "request-review",
    "requests",
    "resend",
    "reset",
    "revert",
    "review",
    "reward-code",
    "ring",
    "roles",
    "rpc",
    "rules",
    "safety-hub",
    "saved-messages",
    "scheduled-events",
    "science",
    "search",
    "select",
    "send",
    "send-soundboard-sound",
    "sessions",
    "settings",
    "settings-proto",
    "skus",
    "sms",
    "soundboard-default-sounds",
    "soundboard-sounds",
    "stage-instances",
    "start",
    "static",
    "sticker-packs",
    "stickers",
    "stop-ringing",
    "store",
    "streams",
    "subscription-plans",
    "subscription-slots",
    "subscriptions",
    "suggest",
    "suggested-games",
    "summaries",
    "supplemental-data",
    "suspended",
    "teams",
    "templates",
    "thread-members",
    "threads",
    "tokens",
    "top-soundboard-sounds",
    "totp",
    "transfer",
    "trending",
    "trending-gifs",
    "typing",
    "unique-username",
    "user",
    "username-attempt-unauthed",
    "users",
    "v2",
    "valid-collectibles-gift-recipient",
    "vanity-url",
    "verify",
    "verify-code",
    "video-progress",
    "view-backup-codes-challenge",
    "virtual-currency",
    "voice",
    "voice-channel-effects",
    "voice-states",
    "voice-status",
    "void",
    "webauthn",
    "webhooks",
    "welcome-screen",
    "widget",
    "widgets",
    "wishlists",
];

/// What the part after these names is always someone's: a code or an emoji
/// can read as any word.
const NAMES_NEXT: &[&str] = &["gift-codes", "invites", "reactions", "streams", "templates"];

/// Whether the part `at` of a route is where someone's word goes, whatever it
/// reads: a code, an emoji, a token, a file's name, or a linked account's id,
/// which on some services is its username.
fn someones(parts: &[&str], at: usize) -> bool {
    let before = |back: usize| at.checked_sub(back).map(|at| parts[at]);
    if before(1).is_some_and(|name| NAMES_NEXT.contains(&name)) {
        return true;
    }
    match before(2) {
        // `/webhooks/{id}/{token}` and `/interactions/{id}/{token}`.
        Some("webhooks" | "interactions") => return true,
        // `/users/@me/connections/{service}/{id}`.
        Some("connections") if parts[0] == "users" => return true,
        _ => {}
    }
    // `/attachments/{the uploaded file's path}`, in as many parts as it has.
    parts[0] == "attachments" && at > 0 && (at, parts[at]) != (1, "refresh-urls")
}

/// `path` with all but [`ROUTE_WORDS`] taken out: `/guilds/:x/members/:x`.
fn route(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let mut parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if parts.first() == Some(&"api") {
        parts.remove(0);
        let version = |part: &&str| {
            part.strip_prefix('v').is_some_and(|number| {
                (1..=2).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
            })
        };
        if parts.first().is_some_and(version) {
            parts.remove(0);
        }
    }
    let mut route = String::new();
    for (at, &part) in parts.iter().enumerate().take(12) {
        let known = ROUTE_WORDS.contains(&part) && !someones(&parts, at);
        route.push('/');
        route.push_str(if known { part } else { ":x" });
    }
    if route.is_empty() {
        route.push('/');
    }
    route
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn whats() -> Vec<What> {
        list().into_iter().map(|change| change.what).collect()
    }

    #[test]
    fn a_route_keeps_only_the_words_backcord_knows() {
        for (path, kept) in [
            ("/api/v9/guilds/123/members/456", "/guilds/:x/members/:x"),
            ("/channels/1/messages/2/ack", "/channels/:x/messages/:x/ack"),
            ("/invites/messages", "/invites/:x"),
            ("/guilds/templates/friends", "/guilds/templates/:x"),
            ("/webhooks/12/s3cr3t?wait=true", "/webhooks/:x/:x"),
            (
                "/channels/1/messages/2/reactions/%F0%9F%91%8D/@me",
                "/channels/:x/messages/:x/reactions/:x/@me",
            ),
            ("/streams/guild:1:2:3/preview", "/streams/:x/preview"),
            // Words someone chose that a route has too.
            (
                "/users/@me/connections/spotify/games/access-token",
                "/users/@me/connections/:x/:x/access-token",
            ),
            (
                "/users/@me/connections/steam/preview",
                "/users/@me/connections/:x/:x",
            ),
            ("/connections/twitch/authorize", "/connections/:x/authorize"),
            (
                "/channels/1/messages/2/reactions/games/0/3",
                "/channels/:x/messages/:x/reactions/:x/:x/:x",
            ),
            ("/guilds/1/templates/science", "/guilds/:x/templates/:x"),
            (
                "/entitlements/gift-codes/store/redeem",
                "/entitlements/gift-codes/:x/redeem",
            ),
            ("/webhooks/12/messages", "/webhooks/:x/:x"),
            (
                "/interactions/12/token/callback",
                "/interactions/:x/:x/callback",
            ),
            ("/attachments/refresh-urls", "/attachments/refresh-urls"),
            ("/attachments/games/notes/science", "/attachments/:x/:x/:x"),
            ("/channels/1/attachments", "/channels/:x/attachments"),
            ("", "/"),
        ] {
            assert_eq!(route(path), kept, "{path}");
        }
    }

    #[test]
    fn a_change_is_counted_and_an_ignored_event_isnt_one() {
        on_this_thread_alone();
        event("GUILD_INTEGRATIONS_UPDATE");
        assert!(list().is_empty());
        event("SOMETHING_NEW_V2");
        event("SOMETHING_NEW_V2");
        let changes = list();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].what, What::Event("SOMETHING_NEW_V2".into()));
        assert_eq!(changes[0].count, 2);
        assert!(changes[0].first <= changes[0].last);
        clear();
        assert!(list().is_empty());
    }

    #[test]
    fn a_new_events_fields_are_kept_two_levels_deep() {
        on_this_thread_alone();
        let data = json!({"guild_id": "1", "states": [{"user": {"id": "2"}}, {"user": null}],
            "ids": ["3"], "by_id": {"4": {"nick": "ann"}, "ann": 1}});
        event_with("SOMETHING_NEW", &data);
        event_with("SOMETHING_NEW", &data);
        event_with("SOMETHING_NEW", &json!({"guild_id": null}));
        let changes = list();
        assert_eq!((changes.len(), changes[0].count), (1, 3));
        let text = changes[0].fields_text();
        let mut fields: Vec<&str> = text.split(", ").collect();
        fields.sort_unstable();
        assert_eq!(
            fields,
            [
                "by_id.(unnamed): number",
                "by_id.(unnamed): object",
                "by_id: object",
                "guild_id: null",
                "guild_id: text",
                "ids: list",
                "ids[]: text",
                "states: list",
                "states[].user: null",
                "states[].user: object",
                "states[]: object",
            ]
        );
        assert!(report("1", &changes).contains("| fields "));
        event_read("SOMETHING_NEW");
        assert!(list().is_empty());
    }

    /// Those BACKCORD reads aren't among those it ignores.
    #[test]
    fn no_event_is_both_read_and_ignored() {
        for name in IGNORED_EVENTS {
            assert!(named(name), "{name}");
            assert!(
                matches!(
                    crate::event::Event::parse(name),
                    crate::event::Event::Other(_)
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn every_route_word_and_place_may_be_kept() {
        for word in ROUTE_WORDS.iter().chain(NAMES_NEXT) {
            assert!(worded(word), "{word}");
        }
        for word in NAMES_NEXT {
            assert!(ROUTE_WORDS.contains(word), "{word}");
        }
    }

    #[test]
    fn a_field_gone_or_of_another_type_is_told_apart() {
        on_this_thread_alone();
        let wanted = [("id", Shape::Text), ("author.id", Shape::Text)];
        assert!(!fields(
            "message",
            &json!({"id": "1", "author": {"id": "2"}}),
            &wanted
        ));
        assert!(list().is_empty());
        assert!(fields("message", &json!({"id": 1, "author": {}}), &wanted));
        let whats = whats();
        let field = |field: &str, found| What::Field {
            place: "message".into(),
            field: field.into(),
            wanted: Shape::Text,
            found,
        };
        assert_eq!(whats.len(), 2);
        assert!(whats.contains(&field("id", Shape::Number)));
        assert!(whats.contains(&field("author.id", Shape::Missing)));
        broken("application", &json!({"id": "1"}), &[("id", Shape::Text)]);
        assert!(self::whats().contains(&What::Unreadable("application".into())));
    }

    #[test]
    fn only_refusals_backcord_has_no_words_for_are_kept() {
        on_this_thread_alone();
        let path = "/api/v9/guilds/123456789012345678/members-search";
        let no = [
            (404, json!({"code": 10007, "message": "Unknown Member"})),
            (404, json!({"code": 50001})),
            (400, json!({"captcha_key": ["captcha-required"]})),
            (400, json!({"code": 50013})),
            (
                400,
                json!({"code": 50035, "errors": {"nick": {"_errors": [
                    {"code": "BASE_TYPE_BAD_LENGTH", "message": "Too long."}]}}}),
            ),
            (403, json!({"code": 999_999})),
            (429, json!({})),
            (500, json!({})),
        ];
        for (status, body) in &no {
            refused("POST", path, *status, body);
        }
        // A stream has no preview until its first one is sent.
        refused(
            "GET",
            "/streams/guild:1:2:3/preview?version=4",
            404,
            &json!({"code": 0, "message": "404: Not Found"}),
        );
        assert!(whats().is_empty());
        refused(
            "POST",
            path,
            404,
            &json!({"code": 0, "message": "404: Not Found"}),
        );
        refused("POST", path, 410, &Value::Null);
        refused("POST", path, 400, &json!({"code": 50999}));
        let shape = json!({"code": 50035, "errors": {"query": {"0": {"_errors": [
            {"code": "LIST_TYPE_CONVERT", "message": "Only iterables"}]}}}});
        refused("POST", path, 400, &shape);
        let mut kept: Vec<_> = whats().iter().map(What::detail).collect();
        kept.sort();
        let route = "POST /guilds/:x/members-search";
        assert_eq!(
            kept,
            [
                format!("{route}: 400, code 50035"),
                format!("{route}: 400, code 50999"),
                format!("{route}: 404, code 0"),
                format!("{route}: 410"),
            ]
        );
    }

    #[test]
    fn the_one_last_seen_the_longest_ago_makes_room() {
        let mut book = Book::default();
        for number in 0..MOST as u64 {
            book.note(What::Opcode(number), number + 1, 7);
        }
        book.note(What::Opcode(0), 1_000, 7);
        book.note(What::Opcode(5_000), 1_001, 7);
        assert_eq!(book.changes.len(), MOST);
        assert!(book.changes.contains_key(&What::Opcode(0)));
        assert!(!book.changes.contains_key(&What::Opcode(1)));
        assert_eq!(book.newest_first()[0].what, What::Opcode(5_000));
    }

    /// A full file read under changes seen meanwhile leaves the newest of
    /// both, whatever its order: each it put in had pushed one out, the
    /// newer too.
    #[test]
    fn a_full_file_leaves_the_newest_of_all() {
        let most = MOST as u64;
        let old = |number: u64| Change {
            what: What::Opcode(number),
            first: 1,
            last: 100 + number,
            count: 1,
            build: 7,
            fields: Vec::new(),
        };
        for newest_first in [true, false] {
            let mut book = Book::default();
            // Older than all of the file but its two oldest.
            book.note(What::Event("SEEN_MEANWHILE".into()), 102, 7);
            let mut changes: Vec<Change> = (0..most).map(old).collect();
            if newest_first {
                changes.reverse();
            }
            book.take(Kept { looked: 0, changes });
            assert_eq!(book.changes.len(), MOST);
            let kept = |what: What| book.changes.contains_key(&what);
            assert!(!kept(What::Opcode(0)), "the oldest of all goes");
            assert!(kept(What::Event("SEEN_MEANWHILE".into())));
            assert!((1..most).all(|number| kept(What::Opcode(number))));
        }
    }

    /// Discord's build number is read a while after the gateway connects.
    #[test]
    fn a_build_learned_later_is_filled_in_once() {
        let mut book = Book::default();
        let build = |book: &Book| book.newest_first()[0].build;
        book.note(What::Opcode(99), 1, 0);
        assert_eq!(build(&book), 0);
        book.note(What::Opcode(99), 2, 500);
        assert_eq!(build(&book), 500);
        book.note(What::Opcode(99), 3, 600);
        assert_eq!(build(&book), 500, "the build it was first seen in");
        // The file's is older, unless it never knew it.
        for (kept, shown) in [(0, 500), (400, 400)] {
            book.take(Kept {
                looked: 0,
                changes: vec![Change {
                    what: What::Opcode(99),
                    first: 1,
                    last: 1,
                    count: 1,
                    build: kept,
                    fields: Vec::new(),
                }],
            });
            assert_eq!(build(&book), shown);
        }
    }

    #[test]
    fn what_the_file_had_adds_up_with_what_was_seen_meanwhile() {
        let mut book = Book::default();
        book.note(What::Opcode(99), 50, 0);
        let old = |what: What| Change {
            what,
            first: 10,
            last: 20,
            count: 3,
            build: 7,
            fields: vec![
                Field {
                    path: "voice_states[].user_id".into(),
                    shape: Shape::Text,
                },
                Field {
                    path: "ann said hello".into(),
                    shape: Shape::Text,
                },
            ],
        };
        let kept = Kept {
            looked: 15,
            changes: vec![
                old(What::Opcode(99)),
                old(What::Event("NEW_THING".into())),
                // A file someone wrote in by hand.
                old(What::Event("ann said hello".into())),
                // Known since to be of no use.
                old(What::Event("REACTION_NOTIFICATION_SENT".into())),
            ],
        };
        let kept = serde_json::to_vec(&kept).unwrap();
        book.take(serde_json::from_slice(&kept).unwrap());
        let changes = book.newest_first();
        assert_eq!(changes.len(), 2);
        assert_eq!((changes[0].first, changes[0].last), (10, 50));
        assert_eq!((changes[0].count, changes[0].build), (4, 7));
        for change in &changes {
            assert_eq!(change.fields_text(), "voice_states[].user_id: text");
        }
        assert_eq!(book.looked, 15);
    }

    /// Whatever comes in, what's kept and what's copied have none of it.
    #[test]
    fn no_value_ever_lands_in_the_store() {
        on_this_thread_alone();
        let id = "123456789012345678";
        let secrets = [
            id,
            "ann",
            "hello there",
            "MTIz.abc.def",
            "ann@example.com",
            "AbCdEf",
            "ANN_SECRET",
        ];
        for secret in &secrets[..6] {
            event(secret);
        }
        event(&format!("EVENT_{id}"));
        event_with(
            "NEW_THING",
            &json!({
                id: "ann", "ann": {"hello there": "ann", "AbCdEf": 1}, "user": {"note": "hello there"},
                "ann@example.com": [secrets], "list": [{"MTIz.abc.def": "ANN_SECRET", "name": "ann"}],
            }),
        );
        event("");
        let number: u64 = id.parse().unwrap();
        opcode(number);
        voice_opcode(number);
        kind("message type", number);
        unreadable_answer(&format!("/users/{id}/ann/MTIz.abc.def?token=AbCdEf"));
        unreadable_answer("/invites/AbCdEf");
        let body = json!({
            "code": number,
            "message": "hello there ann",
            "errors": {"ann@example.com": {"_errors": [{"code": "ANN_SECRET"}]}},
        });
        for status in [400, 404, 410] {
            refused("ann", &format!("/webhooks/{id}/AbCdEf"), status, &body);
        }
        let message = json!({
            "id": number,
            "author": {"id": ["ann"], "username": "ann"},
            "content": "hello there",
        });
        let wanted = [("id", Shape::Text), ("author.id", Shape::Text)];
        broken("message", &message, &wanted);
        assert_eq!(text("/users/@me/channels", &message, "id"), None);

        let changes = list();
        assert!(changes.len() > 5, "{changes:?}");
        let kept = serde_json::to_string(&changes).unwrap() + &report("1.0", &changes);
        for secret in secrets {
            // Its own words may hold "ann", as "channels" does.
            let mut words = kept.split(|letter: char| !letter.is_alphanumeric());
            let found = if secret == "ann" {
                words.any(|word| word == "ann")
            } else {
                kept.contains(secret)
            };
            assert!(!found, "{secret} in {kept}");
        }
    }
}
