//! BACKCORD's own DevTools, kept in memory only: the app's events, what
//! the gateways said and were told, the HTTP requests made and the
//! websockets opened, and the experiments Discord assigned. Nothing here is
//! ever sent anywhere or written to disk: each list is a ring that forgets
//! its oldest, and the panel's trash button empties it.
//!
//! Secrets never get in: tokens, authorization and cookie headers,
//! passwords, tickets and keys are replaced before anything is kept, a
//! session id keeps only its last four characters, and long path segments
//! (a webhook's or an interaction's token) and gifts' codes are hidden.
//!
//! While the panel is closed ([`set_open`]) the gateways and HTTP keep only
//! the last [`CLOSED_KEPT`] entries, their names and sizes, no payloads:
//! close to nothing to keep. Open, they keep [`KEPT`] each, with payloads
//! of at most [`PAYLOAD`] bytes, all payloads together at most [`BUDGET`].

use std::{
    collections::VecDeque,
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::SystemTime,
};

use serde_json::Value;

/// The most entries kept of each list while the panel is open.
pub const KEPT: usize = 2000;
/// The most kept of the gateways' and HTTP's while it's closed.
pub const CLOSED_KEPT: usize = 200;
/// The most of one payload kept, pretty-printed.
pub const PAYLOAD: usize = 16 * 1024;
/// The most bytes of payloads kept together, the dispatcher's and the
/// network's.
pub const BUDGET: usize = 8 * 1024 * 1024;
/// What replaces a secret.
pub const HIDDEN: &str = "[redacted]";

static OPEN: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);
/// How many times what's kept has changed.
static CHANGES: AtomicU64 = AtomicU64::new(0);

fn next_id() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// How many times what's kept has changed: another number than before, and
/// there's something new to draw.
pub fn changes() -> u64 {
    CHANGES.load(Ordering::Acquire)
}

/// Counts a change, once it's there to be read.
fn changed() {
    CHANGES.fetch_add(1, Ordering::Release);
}

/// The panel opened or closed: open, payloads are kept.
pub fn set_open(open: bool) {
    OPEN.store(open, Ordering::Relaxed);
}

pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// The dispatcher paused, keeping nothing new, or going on.
pub fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::Relaxed);
}

pub fn is_paused() -> bool {
    PAUSED.load(Ordering::Relaxed)
}

/// How many entries a ring keeps now.
fn kept() -> usize {
    if is_open() { KEPT } else { CLOSED_KEPT }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The newest `most` of `entries` that `shows` takes, oldest first, and how
/// many it takes in all: only those given back are copied.
fn newest<T: Clone>(
    entries: &VecDeque<T>,
    most: usize,
    shows: impl Fn(&T) -> bool,
) -> (Vec<T>, usize) {
    let mut taken = entries.iter().rev().filter(|entry| shows(entry));
    let mut newest: Vec<T> = taken.by_ref().take(most).cloned().collect();
    let total = newest.len() + taken.count();
    newest.reverse();
    (newest, total)
}

// --- Redaction ---------------------------------------------------------

/// Whether a JSON key or header names a secret.
pub fn secret(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.contains("token")
        || key.contains("authorization")
        || key.contains("password")
        || key.contains("secret")
        || key.contains("cookie")
        || key == "ticket"
        || key == "captcha_key"
        || key == "key_package"
        || key == "fingerprint"
        || key == "backup_codes"
        || key == "key"
        || key.ends_with("_key")
}

/// A session id as kept: its last four characters.
fn tail(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let kept: String = chars[chars.len().saturating_sub(4)..].iter().collect();
    format!("…{kept}")
}

/// What's kept of `value` under `key`.
fn kept_value(key: &str, value: &Value) -> Option<Value> {
    if (secret(key) || key == "linked_users" || key == "gift_code") && !value.is_null() {
        return Some(Value::String(HIDDEN.to_owned()));
    }
    if key.eq_ignore_ascii_case("session_id")
        && let Some(id) = value.as_str()
    {
        return Some(Value::String(tail(id)));
    }
    None
}

/// Whether a request to `path` says who someone is: signing in, two-factor
/// codes, a phone's; or how they pay. Its fields name no secret (`data`
/// holds a password or a code), so none of its body is kept.
fn signs_in(path: &str) -> bool {
    ["/auth/", "/mfa/", "/phone-verifications/", BILLING]
        .iter()
        .any(|part| path.contains(part))
}

/// What the paths about subscriptions and payments have in them: neither
/// their bodies nor the ids in them are kept or logged.
const BILLING: &str = "/billing/";

/// Whether `path` is Family Center's: who a teen talks to, or the code that
/// links them. Neither the bodies sent there nor the answers are kept.
fn family(path: &str) -> bool {
    path.contains("/family-center/") || path.contains("/linked-users")
}

/// Whether the answer from `path` holds a code to use: a gift's, or the one
/// that signs in to an app.
fn gives_code(path: &str) -> bool {
    path.contains("/gift-codes") || path.contains("/oauth2/authorize")
}

/// Whether `text` has a webhook's address, which anyone may post with.
fn names_webhook(text: &str) -> bool {
    text.contains("/api/webhooks/") || text.contains("/webhooks/") && text.contains("discord")
}

/// Writes `value` pretty-printed into `out`, its secrets hidden, until
/// `out` holds `cap` bytes; says whether it all fit.
fn write_json(value: &Value, indent: usize, out: &mut String, cap: usize) -> bool {
    if out.len() > cap {
        return false;
    }
    let pad = |out: &mut String, depth: usize| {
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    match value {
        Value::Object(map) if !map.is_empty() => {
            out.push_str("{\n");
            for (index, (key, item)) in map.iter().enumerate() {
                pad(out, indent + 1);
                out.push_str(&Value::String(key.clone()).to_string());
                out.push_str(": ");
                let fit = match kept_value(key, item) {
                    Some(kept) => write_json(&kept, indent + 1, out, cap),
                    None => write_json(item, indent + 1, out, cap),
                };
                if !fit {
                    return false;
                }
                if index + 1 < map.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            pad(out, indent);
            out.push('}');
        }
        Value::Array(items) if !items.is_empty() => {
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                pad(out, indent + 1);
                if !write_json(item, indent + 1, out, cap) {
                    return false;
                }
                if index + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            pad(out, indent);
            out.push(']');
        }
        Value::String(text) if names_webhook(text) => {
            out.push_str(&Value::String(HIDDEN.to_owned()).to_string());
        }
        other => out.push_str(&other.to_string()),
    }
    out.len() <= cap
}

/// `value` pretty-printed, secrets hidden, cut at `cap` bytes.
pub fn redact_json(value: &Value, cap: usize) -> String {
    let mut out = String::new();
    if !write_json(value, 0, &mut out, cap) {
        let mut end = cap.min(out.len());
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push_str("\n… (cut short)");
    }
    out
}

/// A body as kept: JSON pretty-printed with its secrets hidden, other text
/// cut short, and form fields that name secrets hidden.
pub fn redact_body(body: &[u8], cap: usize) -> String {
    if let Ok(value) = serde_json::from_slice::<Value>(body) {
        return redact_json(&value, cap);
    }
    let text = String::from_utf8_lossy(body);
    if text.contains('=') && !text.contains(' ') {
        // A form: hide the fields that name secrets.
        let fields: Vec<String> = text
            .split('&')
            .map(|field| match field.split_once('=') {
                Some((key, _)) if secret(key) => format!("{key}={HIDDEN}"),
                _ => field.to_owned(),
            })
            .collect();
        return cut(&fields.join("&"), cap);
    }
    cut(&text, cap)
}

fn cut(text: &str, cap: usize) -> String {
    if text.len() <= cap {
        return text.to_owned();
    }
    let mut end = cap;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… (cut short)", &text[..end])
}

/// A header as kept.
pub fn redact_header(name: &str, value: &str) -> String {
    if secret(name) || name.eq_ignore_ascii_case("x-super-properties") {
        HIDDEN.to_owned()
    } else {
        value.to_owned()
    }
}

/// A URL's path as kept: a long segment that isn't a number, as a
/// webhook's or an interaction's token, hidden, and so is a gift's code,
/// which anyone may redeem; the query's secret fields hidden.
pub fn redact_path(path: &str) -> String {
    let (path, query) = path
        .split_once('?')
        .map_or((path, None), |(path, query)| (path, Some(query)));
    // Of billing, neither what was asked about nor how.
    let billing = path.contains(BILLING);
    let query = query.filter(|_| !billing);
    let mut previous = "";
    let segments: Vec<&str> = path
        .split('/')
        .map(|segment| {
            let gift = previous == "gift-codes" && !segment.is_empty();
            previous = segment;
            let long = segment.len() > 32 && !segment.bytes().all(|byte| byte.is_ascii_digit());
            let paid =
                billing && !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit());
            if gift || long || paid {
                HIDDEN
            } else {
                segment
            }
        })
        .collect();
    let mut kept = segments.join("/");
    if let Some(query) = query {
        kept.push('?');
        kept.push_str(&redact_body(query.as_bytes(), 512));
    }
    kept
}

// --- Events ------------------------------------------------------------

/// What an event is, for the Events tab's chips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something done or something that happened.
    Event,
    /// A screen, panel or popup seen.
    Impression,
    /// A connection's life: gateways and voice connecting, reconnecting.
    Network,
}

/// One of BACKCORD's own events: its snake_case name, where it came from,
/// and what it carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEvent {
    pub id: u64,
    pub at: SystemTime,
    pub kind: Kind,
    pub name: &'static str,
    pub location: String,
    pub properties: Vec<(&'static str, String)>,
}

static EVENTS: LazyLock<Mutex<VecDeque<AppEvent>>> = LazyLock::new(Mutex::default);

/// Notes event `name` of `kind` from `location`, with `properties`;
/// those that name secrets are hidden.
pub fn event(
    kind: Kind,
    name: &'static str,
    location: &str,
    properties: &[(&'static str, String)],
) {
    let properties = properties
        .iter()
        .map(|(key, value)| {
            let value = if secret(key) {
                HIDDEN.to_owned()
            } else if key.eq_ignore_ascii_case("session_id") {
                tail(value)
            } else {
                value.clone()
            };
            (*key, value)
        })
        .collect();
    let mut events = lock(&EVENTS);
    events.push_back(AppEvent {
        id: next_id(),
        at: SystemTime::now(),
        kind,
        name,
        location: location.to_owned(),
        properties,
    });
    while events.len() > KEPT {
        events.pop_front();
    }
    changed();
}

/// The events kept, oldest first.
pub fn events() -> Vec<AppEvent> {
    lock(&EVENTS).iter().cloned().collect()
}

/// The newest `most` events that `shows` takes, oldest first, and how many
/// it takes in all.
pub fn newest_events(most: usize, shows: impl Fn(&AppEvent) -> bool) -> (Vec<AppEvent>, usize) {
    newest(&lock(&EVENTS), most, shows)
}

// --- Dispatcher --------------------------------------------------------

/// Where a dispatcher entry came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The Discord gateway, to BACKCORD.
    Gateway,
    /// BACKCORD, to the Discord gateway.
    GatewayOut,
    /// A voice or stream gateway, to BACKCORD.
    VoiceIn,
    /// BACKCORD, to a voice or stream gateway.
    VoiceOut,
}

/// One message through a gateway: its name (a dispatch's `t`, or an op's),
/// its sequence number and op, its size, and its payload, kept while the
/// panel is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: u64,
    pub at: SystemTime,
    pub source: Source,
    pub name: String,
    pub seq: Option<u64>,
    pub op: Option<u64>,
    pub bytes: usize,
    pub payload: Option<Arc<str>>,
}

/// A ring of entries with payloads, which keeps fewer and no payloads
/// while the panel is closed, and drops the oldest payloads past its
/// budget.
struct Ring<T> {
    entries: VecDeque<T>,
    held: usize,
}

impl<T> Default for Ring<T> {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            held: 0,
        }
    }
}

trait Weighed {
    /// The bytes of payloads it holds.
    fn weight(&self) -> usize;
    /// Lets go of its payloads.
    fn lighten(&mut self);
}

impl<T: Weighed> Ring<T> {
    fn push(&mut self, entry: T, kept: usize, budget: usize) {
        self.held += entry.weight();
        self.entries.push_back(entry);
        while self.entries.len() > kept {
            if let Some(old) = self.entries.pop_front() {
                self.held -= old.weight();
            }
        }
        // Over the budget, the oldest payloads go first.
        let mut index = 0;
        while self.held > budget && index < self.entries.len() {
            let entry = &mut self.entries[index];
            self.held -= entry.weight();
            entry.lighten();
            index += 1;
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.held = 0;
    }
}

impl Weighed for Message {
    fn weight(&self) -> usize {
        self.payload.as_ref().map_or(0, |payload| payload.len())
    }

    fn lighten(&mut self) {
        self.payload = None;
    }
}

static MESSAGES: LazyLock<Mutex<Ring<Message>>> = LazyLock::new(Mutex::default);

/// The gateway's op names.
pub fn gateway_op(op: u64) -> String {
    let name = match op {
        0 => "DISPATCH",
        1 => "HEARTBEAT",
        2 => "IDENTIFY",
        3 => "PRESENCE_UPDATE",
        4 => "VOICE_STATE_UPDATE",
        6 => "RESUME",
        7 => "RECONNECT",
        8 => "REQUEST_GUILD_MEMBERS",
        9 => "INVALID_SESSION",
        10 => "HELLO",
        11 => "HEARTBEAT_ACK",
        13 => "CALL_CONNECT",
        14 => "GUILD_SUBSCRIPTIONS",
        18 => "STREAM_CREATE",
        19 => "STREAM_DELETE",
        20 => "STREAM_WATCH",
        21 => "STREAM_PING",
        22 => "STREAM_SET_PAUSED",
        24 => "REQUEST_APPLICATION_COMMANDS",
        37 => "GUILD_SUBSCRIPTIONS_BULK",
        _ => return format!("OP_{op}"),
    };
    name.to_owned()
}

/// The voice gateway's op names.
pub fn voice_op(op: u64) -> String {
    let name = match op {
        0 => "IDENTIFY",
        1 => "SELECT_PROTOCOL",
        2 => "READY",
        3 => "HEARTBEAT",
        4 => "SESSION_DESCRIPTION",
        5 => "SPEAKING",
        6 => "HEARTBEAT_ACK",
        7 => "RESUME",
        8 => "HELLO",
        9 => "RESUMED",
        11 => "CLIENTS_CONNECT",
        12 => "VIDEO",
        13 => "CLIENT_DISCONNECT",
        14 => "CODECS",
        15 => "MEDIA_SINK_WANTS",
        16 => "VOICE_BACKEND_VERSION",
        18 => "CLIENT_FLAGS",
        20 => "CLIENT_PLATFORM",
        21 => "DAVE_PREPARE_TRANSITION",
        22 => "DAVE_EXECUTE_TRANSITION",
        23 => "DAVE_TRANSITION_READY",
        24 => "DAVE_PREPARE_EPOCH",
        25 => "DAVE_MLS_EXTERNAL_SENDER",
        26 => "DAVE_MLS_KEY_PACKAGE",
        27 => "DAVE_MLS_PROPOSALS",
        28 => "DAVE_MLS_COMMIT_WELCOME",
        29 => "DAVE_MLS_ANNOUNCE_COMMIT_TRANSITION",
        30 => "DAVE_MLS_WELCOME",
        31 => "DAVE_MLS_INVALID_COMMIT_WELCOME",
        _ => return format!("OP_{op}"),
    };
    name.to_owned()
}

/// Notes a message through a gateway. Its payload, `data`, is printed and
/// kept only while the panel is open; nothing is while it's paused.
pub fn message(
    source: Source,
    name: String,
    seq: Option<u64>,
    op: Option<u64>,
    bytes: usize,
    data: Option<&Value>,
) {
    if is_paused() {
        return;
    }
    let payload = data
        .filter(|_| is_open())
        .map(|data| Arc::from(redact_json(data, PAYLOAD)));
    lock(&MESSAGES).push(
        Message {
            id: next_id(),
            at: SystemTime::now(),
            source,
            name,
            seq,
            op,
            bytes,
            payload,
        },
        kept(),
        BUDGET * 3 / 4,
    );
    changed();
}

/// The gateways' messages kept, oldest first.
pub fn messages() -> Vec<Message> {
    lock(&MESSAGES).entries.iter().cloned().collect()
}

/// The newest `most` of the gateways' messages that `shows` takes, oldest
/// first, and how many it takes in all.
pub fn newest_messages(most: usize, shows: impl Fn(&Message) -> bool) -> (Vec<Message>, usize) {
    newest(&lock(&MESSAGES).entries, most, shows)
}

// --- Network -----------------------------------------------------------

/// An HTTP request, or a websocket opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub id: u64,
    pub at: Option<SystemTime>,
    /// `GET`, `POST`…, or `WS` for a websocket.
    pub method: String,
    pub host: String,
    pub path: String,
    pub status: Option<u16>,
    pub millis: Option<u64>,
    pub bytes: Option<u64>,
    /// Discord's rate limit bucket and what's left of it.
    pub bucket: Option<String>,
    pub remaining: Option<String>,
    pub error: Option<String>,
    pub request_headers: Vec<(String, String)>,
    pub response_headers: Vec<(String, String)>,
    pub request_body: Option<Arc<str>>,
    pub response_body: Option<Arc<str>>,
}

impl Weighed for Request {
    fn weight(&self) -> usize {
        self.request_body.as_ref().map_or(0, |body| body.len())
            + self.response_body.as_ref().map_or(0, |body| body.len())
    }

    fn lighten(&mut self) {
        self.request_body = None;
        self.response_body = None;
        self.request_headers.clear();
        self.response_headers.clear();
    }
}

static REQUESTS: LazyLock<Mutex<Ring<Request>>> = LazyLock::new(Mutex::default);

/// The headers as kept, while the panel is open.
pub fn headers<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Vec<(String, String)> {
    if !is_open() {
        return Vec::new();
    }
    headers
        .into_iter()
        .map(|(name, value)| {
            let value = String::from_utf8_lossy(value);
            (name.to_owned(), redact_header(name, &value))
        })
        .collect()
}

/// A body as kept, while the panel is open.
pub fn body(body: &[u8]) -> Option<Arc<str>> {
    is_open().then(|| Arc::from(redact_body(body, PAYLOAD)))
}

/// Notes a request sent, or a websocket opening, returning its id for
/// [`answered`]. Its path is redacted here.
pub fn request(mut request: Request) -> u64 {
    request.id = next_id();
    request.at = Some(SystemTime::now());
    if request.request_body.is_some() && (signs_in(&request.path) || family(&request.path)) {
        request.request_body = Some(Arc::from(HIDDEN));
    }
    request.path = redact_path(&request.path);
    let id = request.id;
    lock(&REQUESTS).push(request, kept(), BUDGET / 4);
    changed();
    id
}

/// What came of request `id`, as `answer` changes it.
pub fn answered(id: u64, answer: impl FnOnce(&mut Request)) {
    let mut requests = lock(&REQUESTS);
    let ring = &mut *requests;
    if let Some(request) = ring
        .entries
        .iter_mut()
        .rev()
        .find(|request| request.id == id)
    {
        let before = request.weight();
        answer(request);
        if request.response_body.is_some()
            && (request.path.contains(BILLING)
                || gives_code(&request.path)
                || family(&request.path))
        {
            request.response_body = Some(Arc::from(HIDDEN));
        }
        ring.held = ring.held - before + request.weight();
        changed();
    }
}

/// The requests kept, oldest first.
pub fn requests() -> Vec<Request> {
    lock(&REQUESTS).entries.iter().cloned().collect()
}

/// The newest `most` requests that `shows` takes, oldest first, and how
/// many it takes in all.
pub fn newest_requests(most: usize, shows: impl Fn(&Request) -> bool) -> (Vec<Request>, usize) {
    newest(&lock(&REQUESTS).entries, most, shows)
}

/// How many events, gateway messages and requests are kept now.
pub fn counts() -> [usize; 3] {
    let events = lock(&EVENTS).len();
    let messages = lock(&MESSAGES).entries.len();
    let requests = lock(&REQUESTS).entries.len();
    [events, messages, requests]
}

/// Notes a websocket opening to `url`, returning its id and when it
/// started, for [`opened`].
pub fn websocket(url: &str) -> (u64, std::time::Instant) {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, ""), |(host, path)| (host, path));
    let id = request(Request {
        method: "WS".to_owned(),
        host: host.to_owned(),
        path: format!("/{path}"),
        ..Request::default()
    });
    (id, std::time::Instant::now())
}

/// What came of websocket `id`, started at `started`: open, or the error.
pub fn opened(id: u64, started: std::time::Instant, error: Option<String>) {
    answered(id, |request| {
        request.millis = Some(started.elapsed().as_millis() as u64);
        request.status = error.is_none().then_some(101);
        request.error = error;
    });
}

/// A request's id, carried in its response for the body read later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId(pub u64);

// --- Experiments -------------------------------------------------------

/// An experiment Discord assigned this account in READY: its name's hash,
/// the revision, the bucket, whether it's an override, and the population.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Experiment {
    pub hash: u64,
    pub revision: i64,
    pub bucket: i64,
    pub overridden: bool,
    pub population: i64,
}

#[derive(Default)]
struct Assigned {
    experiments: Vec<Experiment>,
    guild_experiments: usize,
}

static EXPERIMENTS: LazyLock<Mutex<Assigned>> = LazyLock::new(Mutex::default);

/// Keeps the experiments READY assigned: `experiments`, each
/// `[hash, revision, bucket, override, population, …]`, and how many
/// server experiments came.
pub fn ready(data: &Value) {
    let experiments: Vec<Experiment> = data["experiments"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|item| {
                    let item = item.as_array()?;
                    Some(Experiment {
                        hash: item.first()?.as_u64()?,
                        revision: item.get(1).and_then(Value::as_i64).unwrap_or(0),
                        bucket: item.get(2).and_then(Value::as_i64).unwrap_or(0),
                        overridden: item.get(3).and_then(Value::as_i64).unwrap_or(0) != 0,
                        population: item.get(4).and_then(Value::as_i64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let guild_experiments = data["guild_experiments"].as_array().map_or(0, Vec::len);
    if experiments.is_empty() && guild_experiments == 0 {
        return;
    }
    *lock(&EXPERIMENTS) = Assigned {
        experiments,
        guild_experiments,
    };
    changed();
}

/// Whether READY assigned any experiment.
pub fn assigned() -> bool {
    !lock(&EXPERIMENTS).experiments.is_empty()
}

/// The experiments READY assigned, and how many server experiments came.
pub fn experiments() -> (Vec<Experiment>, usize) {
    let assigned = lock(&EXPERIMENTS);
    (assigned.experiments.clone(), assigned.guild_experiments)
}

/// This process's memory in use, in bytes, where the system says.
pub fn memory() -> Option<u64> {
    let pid = sysinfo::get_current_pid().ok()?;
    let mut system = sysinfo::System::new();
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::Some(&[pid]),
        false,
        sysinfo::ProcessRefreshKind::nothing().with_memory(),
    );
    system.process(pid).map(sysinfo::Process::memory)
}

/// The bytes of payloads the dispatcher and the network hold now.
pub fn held() -> usize {
    lock(&MESSAGES).held + lock(&REQUESTS).held
}

// --- Clearing ----------------------------------------------------------

/// A list the trash button empties.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Events,
    Messages,
    Requests,
}

pub fn clear(list: List) {
    match list {
        List::Events => lock(&EVENTS).clear(),
        List::Messages => lock(&MESSAGES).clear(),
        List::Requests => lock(&REQUESTS).clear(),
    }
    changed();
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn answers_with_a_code_to_use_are_hidden() {
        assert!(gives_code("/api/v9/users/@me/entitlements/gift-codes"));
        assert!(gives_code("/api/v9/oauth2/authorize?client_id=1"));
        assert!(!gives_code("/api/v9/users/@me/entitlements/gifts"));
        let bought = json!({"entitlements": [], "gift_code": "PLACEHOLDER"});
        assert!(!redact_json(&bought, PAYLOAD).contains("PLACEHOLDER"));
    }

    #[test]
    fn secrets_never_get_into_a_payload() {
        let identify = json!({
            "op": 2,
            "d": {
                "token": "mfa.SECRET-TOKEN",
                "session_id": "abcdef123456",
                "properties": {"os": "Windows"},
                "headers": {"Authorization": "Bot SECRET", "X-Discord-MFA-Authorization": "SECRET"},
                "secret_key": [1, 2, 3],
                "password": "hunter2",
                "nested": [{"access_token": "SECRET"}],
            }
        });
        let printed = redact_json(&identify, PAYLOAD);
        assert!(!printed.contains("SECRET"), "{printed}");
        assert!(!printed.contains("hunter2"));
        assert!(printed.contains("\"os\": \"Windows\""));
        assert!(
            printed.contains("…3456"),
            "the session id's tail: {printed}"
        );
        assert!(!printed.contains("abcdef"));
        assert!(printed.contains(HIDDEN));
    }

    #[test]
    fn a_sign_ins_body_and_a_webhooks_address_are_hidden() {
        assert!(signs_in("/api/v9/mfa/finish"));
        assert!(signs_in("/api/v9/users/@me/mfa/totp/enable"));
        assert!(signs_in("/api/v9/auth/login"));
        assert!(!signs_in("/api/v9/channels/1/messages"));
        assert!(family("/api/v9/family-center/@me/link-code"));
        assert!(family("/api/v9/users/@me/linked-users"));
        assert!(!family("/api/v9/users/@me"));
        let update = json!({"linked_users": [{"user_id": "PLACEHOLDER"}]});
        assert!(!redact_json(&update, PAYLOAD).contains("PLACEHOLDER"));
        let message = json!({
            "content": "https://discord.com/api/webhooks/1/PLACEHOLDER",
            "nonce": "1",
        });
        let printed = redact_json(&message, PAYLOAD);
        assert!(!printed.contains("PLACEHOLDER"), "{printed}");
        assert!(printed.contains("nonce"));
    }

    #[test]
    fn headers_bodies_and_paths_hide_their_secrets() {
        assert_eq!(redact_header("Authorization", "token"), HIDDEN);
        assert_eq!(redact_header("authorization", "token"), HIDDEN);
        assert_eq!(redact_header("Cookie", "__dcfduid=1"), HIDDEN);
        assert_eq!(redact_header("X-Super-Properties", "eyJ"), HIDDEN);
        assert_eq!(redact_header("X-RateLimit-Bucket", "abc"), "abc");
        let body = redact_body(
            br#"{"login":"me","password":"hunter2","token":"T"}"#,
            PAYLOAD,
        );
        assert!(
            !body.contains("hunter2") && !body.contains("\"T\""),
            "{body}"
        );
        assert_eq!(
            redact_body(b"grant=1&token=SECRET", 100),
            format!("grant=1&token={HIDDEN}")
        );
        let interaction = "aW50ZXJhY3Rpb246MTIzNDU2Nzg5MDEyMzQ1Njc4OTA6c2VjcmV0dG9rZW4";
        let path = redact_path(&format!(
            "/api/v9/interactions/123456789012345678/{interaction}/callback"
        ));
        assert_eq!(
            path,
            format!("/api/v9/interactions/123456789012345678/{HIDDEN}/callback")
        );
        assert_eq!(
            redact_path("/api/v9/channels/1/messages?limit=50"),
            "/api/v9/channels/1/messages?limit=50"
        );
        assert_eq!(
            redact_path("/api/v9/entitlements/gift-codes/AbCdEfGhIjKlMnOp/redeem"),
            format!("/api/v9/entitlements/gift-codes/{HIDDEN}/redeem")
        );
        assert_eq!(
            redact_path("/api/v9/users/@me/billing/payments/123/void?limit=5"),
            format!("/api/v9/users/@me/billing/payments/{HIDDEN}/void")
        );
        assert!(signs_in("/api/v9/users/@me/billing/subscriptions"));
        assert_eq!(
            redact_path("/api/v9/users/@me/entitlements/gift-codes"),
            "/api/v9/users/@me/entitlements/gift-codes"
        );
    }

    #[test]
    fn a_long_payload_is_cut_short() {
        let big = json!({"guilds": vec!["x".repeat(100); 1000]});
        let printed = redact_json(&big, 1024);
        assert!(printed.len() < 1100, "{}", printed.len());
        assert!(printed.ends_with("… (cut short)"));
        assert_eq!(cut("héllo", 2), "h… (cut short)");
    }

    #[derive(Debug)]
    struct Weight(usize);

    impl Weighed for Weight {
        fn weight(&self) -> usize {
            self.0
        }
        fn lighten(&mut self) {
            self.0 = 0;
        }
    }

    #[test]
    fn a_ring_keeps_its_count_and_its_budget() {
        let mut ring = Ring::<Weight>::default();
        // Closed: the last few, whatever comes.
        for _ in 0..CLOSED_KEPT + 50 {
            ring.push(Weight(0), CLOSED_KEPT, 100);
        }
        assert_eq!(ring.entries.len(), CLOSED_KEPT);
        for _ in 0..KEPT + 50 {
            ring.push(Weight(0), KEPT, 100);
        }
        assert_eq!(ring.entries.len(), KEPT, "open, it keeps more");
        ring.clear();
        // Past the budget, the oldest let go of their payloads.
        for _ in 0..5 {
            ring.push(Weight(40), KEPT, 100);
        }
        assert!(ring.held <= 100, "{}", ring.held);
        assert_eq!(ring.entries[0].0, 0);
        assert_eq!(ring.entries[4].0, 40);
        assert_eq!(
            ring.held,
            ring.entries.iter().map(|entry| entry.0).sum::<usize>()
        );
    }

    /// The newest that show are those of the whole list copied and cut to as
    /// many, as the panel once did, and so is their count.
    #[test]
    fn the_newest_that_show_are_those_of_the_whole_list() {
        let entries: VecDeque<u32> = (0..1000).collect();
        for most in [0, 1, 300, 1000, 5000] {
            for every in [1, 3, 7, 2000] {
                let shows = |entry: &u32| entry % every == 1 % every;
                let whole: Vec<u32> = entries.iter().copied().filter(shows).collect();
                let skip = whole.len().saturating_sub(most);
                let (taken, total) = newest(&entries, most, shows);
                assert_eq!(total, whole.len(), "{most} of every {every}");
                assert_eq!(taken, whole[skip..], "{most} of every {every}");
            }
        }
    }

    /// Whatever comes is counted, an answer to a request already there too,
    /// or the panel wouldn't draw it.
    #[test]
    fn everything_kept_counts_as_a_change() {
        let count = |what: &str, work: &dyn Fn()| {
            let before = changes();
            work();
            assert!(changes() > before, "{what}");
        };
        count("an event", &|| event(Kind::Event, "counted", "Test", &[]));
        count("a message", &|| {
            message(Source::Gateway, "COUNTED".into(), None, None, 0, None);
        });
        count("a request and its answer", &|| {
            let before = changes();
            let id = request(Request::default());
            assert!(changes() > before);
            let before = changes();
            answered(id, |request| request.status = Some(200));
            assert!(changes() > before);
        });
    }

    /// What a list of the panel copies at each drawing of it: the whole ring
    /// and then its newest 300, as it did, beside those 300 alone.
    #[test]
    #[ignore = "measures what the panel's lists cost; run it by name with --ignored --nocapture"]
    fn devtools_list_cost() {
        let entries: VecDeque<Request> = (0..KEPT)
            .map(|at| Request {
                id: at as u64,
                method: "GET".into(),
                host: "discord.com".into(),
                path: format!("/api/v9/channels/{at}/messages"),
                request_headers: vec![("x-name".into(), "a value".into()); 12],
                response_headers: vec![("x-name".into(), "a value".into()); 20],
                ..Request::default()
            })
            .collect();
        let median = |work: &dyn Fn() -> usize| {
            let mut times: Vec<_> = (0..60)
                .map(|_| {
                    let started = std::time::Instant::now();
                    std::hint::black_box(work());
                    started.elapsed()
                })
                .collect();
            times.sort();
            times[times.len() / 2]
        };
        let whole = median(&|| {
            let all: Vec<Request> = entries.iter().cloned().collect();
            let skip = all.len() - 300;
            std::hint::black_box(all.into_iter().skip(skip).collect::<Vec<_>>()).len()
        });
        let few = median(&|| newest(&entries, 300, |_| true).0.len());
        println!("{KEPT} requests kept, 300 shown (median): whole ring {whole:?}, newest {few:?}");
    }

    #[test]
    fn events_hide_secret_properties_and_clear() {
        event(
            Kind::Event,
            "devtools_test_event",
            "Test",
            &[
                ("token", "SECRET".into()),
                ("session_id", "abcdef9876".into()),
                ("device", "Mic".into()),
            ],
        );
        let kept = events();
        let noted = kept
            .iter()
            .rev()
            .find(|event| event.name == "devtools_test_event")
            .expect("kept");
        assert_eq!(noted.properties[0].1, HIDDEN);
        assert_eq!(noted.properties[1].1, "…9876");
        assert_eq!(noted.properties[2].1, "Mic");
    }

    #[test]
    fn what_the_gateways_and_http_keep_has_no_secrets() {
        set_open(true);
        message(
            Source::GatewayOut,
            gateway_op(2),
            None,
            Some(2),
            100,
            Some(&json!({"token": "SECRET-TOKEN", "properties": {"os": "Linux"}})),
        );
        let id = request(Request {
            method: "POST".into(),
            host: "discord.com".into(),
            path: "/api/v9/auth/login".into(),
            request_headers: headers([
                ("authorization", b"SECRET-TOKEN".as_slice()),
                ("content-type", b"application/json".as_slice()),
            ]),
            request_body: body(br#"{"login":"me","password":"SECRET"}"#),
            ..Request::default()
        });
        answered(id, |request| {
            request.status = Some(200);
            request.response_body = body(br#"{"token":"SECRET-TOKEN","user_id":"1"}"#);
        });
        let kept = messages();
        let identify = kept
            .iter()
            .rev()
            .find(|message| message.name == "IDENTIFY")
            .expect("kept");
        let payload = identify.payload.as_deref().expect("open: its payload");
        assert!(
            !payload.contains("SECRET") && payload.contains("Linux"),
            "{payload}"
        );
        let login = requests()
            .into_iter()
            .find(|request| request.id == id)
            .expect("kept");
        assert_eq!(login.status, Some(200));
        assert_eq!(
            login.request_headers[0],
            ("authorization".into(), HIDDEN.into())
        );
        for body in [&login.request_body, &login.response_body] {
            let body = body.as_deref().expect("open: its body");
            assert!(!body.contains("SECRET"), "{body}");
        }
    }

    #[test]
    fn op_names_and_experiments() {
        assert_eq!(voice_op(4), "SESSION_DESCRIPTION");
        assert_eq!(voice_op(99), "OP_99");
        assert_eq!(gateway_op(2), "IDENTIFY");
        ready(
            &json!({"experiments": [[4_130_837_190u64, 3, 1, 0, 12, 4, 0, 0]], "guild_experiments": [[1], [2]]}),
        );
        let (experiments, guild) = experiments();
        assert_eq!(guild, 2);
        assert_eq!(experiments[0].hash, 4_130_837_190);
        assert_eq!((experiments[0].revision, experiments[0].bucket), (3, 1));
        assert!(assigned());
    }
}
