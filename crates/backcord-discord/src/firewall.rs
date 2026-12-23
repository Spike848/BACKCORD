//! Security's Hardening for BACKCORD's own HTTP requests: a firewall that
//! blocks by address, and in-memory logs of what it blocked and of the
//! requests it saw. Nothing goes to disk, and only addresses (without their
//! query), methods and times are kept: never bodies, headers or logins.
//!
//! Two places ask it. Every client [`crate::net::configure`] builds gets a
//! custom proxy while the firewall or the request log is on: reqwest asks it
//! for each new connection, with only the scheme and host (`https://host/`),
//! and a blocked one goes to a dead local proxy, so it fails at once. The
//! Discord API's requests (`api.rs`) ask it again for each request, with
//! the whole address and the method, and a blocked one isn't sent.
//!
//! The rules go in order: an exact allowed address, an exact blocked one,
//! the wildcard blocklist, then the blocked patterns (unless an allowed
//! pattern matches too).

use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use regex::Regex;

/// The wildcard blocklist unless changed: Discord's telemetry, marketing
/// and error reports, and YouTube's tracking. The plug-in it ports also
/// blocks `https://*/api/v*/applications/detectable`, which is left out: BACKCORD's
/// game detection reads that list.
pub const WILDCARDS: [&str; 8] = [
    "https://*/api/v*/science",
    "https://*/api/v*/auth/location-metadata",
    "https://*/api/v*/premium-marketing",
    "https://*/api/v*/scheduled-maintenances/upcoming.json",
    "https://*/error-reporting-proxy/*",
    "https://www.youtube.com/youtubei/v*/next?*",
    "https://www.youtube.com/s/desktop/*",
    "https://www.youtube.com/youtubei/v*/log_event?*",
];
/// The blocked and allowed patterns unless changed, regular expressions
/// read without regard to case.
pub const BLOCKED_PATTERNS: [&str; 8] = [
    "sentry",
    "google",
    "tracking",
    "stats",
    r"\.spotify",
    "pagead",
    "analytics",
    "doubleclick",
];
pub const ALLOWED_PATTERNS: [&str; 8] = [
    // Discord's own API: a server's Insights, an emoji's name or a search
    // may say any of the words above. The wildcards still block its telemetry.
    r"^https://discord\.com/api/",
    "videoplayback",
    "discord-attachments",
    "googleapis",
    "search",
    "api.spotify",
    // Media Presence's stats.fm source, which `stats` would block.
    r"api\.stats\.fm",
    "discord.com/assets/sentry.",
];

/// The most lines, and bytes, an exact list keeps.
pub const EXACT_LINES: usize = 200;
pub const EXACT_BYTES: usize = 64 * 1024;
/// The most entries the block log keeps, and how close together two of the
/// same rule must come to count as one.
pub const BLOCK_LOG: usize = 100;
const GROUPED: u64 = 10_000;
/// The request log's limits as offered, and unless changed.
pub const REQUEST_LOG_FEWEST: usize = 100;
pub const REQUEST_LOG_MOST: usize = 10_000;
pub const REQUEST_LOG_DEFAULT: usize = 2000;

/// Where a blocked connection goes: nothing listens there (the discard
/// port), so it fails at once.
const DEAD: &str = "http://127.0.0.1:9";
/// What a blocked request says.
pub const BLOCKED: &str = "BACKCORD's request firewall blocked this request.";

/// The firewall's and the logs' settings, as written in Settings.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub firewall: bool,
    pub record_blocks: bool,
    pub record_requests: bool,
    /// One address a line; none for each of these is its default.
    pub blocked_urls: String,
    pub allowed_urls: String,
    pub wildcards: Option<String>,
    pub blocked_patterns: Option<String>,
    pub allowed_patterns: Option<String>,
    /// How long requests stay in the log; none until cleared.
    pub retention: Option<Duration>,
    pub limit: usize,
}

/// Which rule blocked a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Kind {
    Url,
    Wildcard,
    Pattern,
}

/// What the firewall says of an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    /// The rule that blocked it, as written.
    Blocked(Kind, String),
}

/// The rules, read from [`Settings`].
#[derive(Debug, Default)]
pub struct Rules {
    pub firewall: bool,
    pub record_blocks: bool,
    pub record_requests: bool,
    allowed_urls: HashSet<String>,
    /// The origins (`scheme://host:port`) of `allowed_urls`, for the
    /// connection hook, which sees no path.
    allowed_origins: HashSet<String>,
    blocked_urls: HashSet<String>,
    wildcards: Vec<(String, Regex)>,
    blocked: Vec<(String, Regex)>,
    allowed: Vec<Regex>,
    retention: Option<Duration>,
    limit: usize,
}

impl Rules {
    pub fn new(settings: &Settings) -> Self {
        let lines = |text: &str| -> Vec<String> {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let written = |text: &Option<String>, default: &[&str]| -> Vec<String> {
            match text {
                Some(text) => lines(text),
                None => default.iter().map(|line| (*line).to_owned()).collect(),
            }
        };
        let exact = |text: &str| -> HashSet<String> {
            text.get(..EXACT_BYTES.min(text.len()))
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .filter(|line| valid_exact(line))
                .take(EXACT_LINES)
                .filter_map(exact)
                .collect()
        };
        let allowed_urls = exact(&settings.allowed_urls);
        let allowed_origins = allowed_urls.iter().filter_map(|url| origin(url)).collect();
        Self {
            firewall: settings.firewall,
            record_blocks: settings.record_blocks,
            record_requests: settings.record_requests,
            allowed_urls,
            allowed_origins,
            blocked_urls: exact(&settings.blocked_urls),
            wildcards: written(&settings.wildcards, &WILDCARDS)
                .into_iter()
                .filter_map(|rule| wildcard(&rule).map(|regex| (rule, regex)))
                .collect(),
            blocked: written(&settings.blocked_patterns, &BLOCKED_PATTERNS)
                .into_iter()
                .filter_map(|rule| pattern(&rule).map(|regex| (rule, regex)))
                .collect(),
            allowed: written(&settings.allowed_patterns, &ALLOWED_PATTERNS)
                .iter()
                .filter_map(|rule| pattern(rule))
                .collect(),
            retention: settings.retention,
            limit: settings.limit.clamp(REQUEST_LOG_FEWEST, REQUEST_LOG_MOST),
        }
    }

    /// What the firewall says of `url`: allowed while it's off.
    pub fn verdict(&self, url: &str) -> Verdict {
        if !self.firewall {
            return Verdict::Allowed;
        }
        let exact = exact(url).unwrap_or_default();
        if self.allowed_urls.contains(&exact) {
            return Verdict::Allowed;
        }
        if self.blocked_urls.contains(&exact) {
            return Verdict::Blocked(Kind::Url, exact);
        }
        if let Some((rule, _)) = self.wildcards.iter().find(|(_, regex)| regex.is_match(url)) {
            return Verdict::Blocked(Kind::Wildcard, rule.clone());
        }
        if let Some((rule, _)) = self.blocked.iter().find(|(_, regex)| regex.is_match(url))
            && !self.allowed.iter().any(|regex| regex.is_match(url))
        {
            return Verdict::Blocked(Kind::Pattern, rule.clone());
        }
        Verdict::Allowed
    }

    /// What the firewall says of a connection to `url`, which the hook
    /// sees as `scheme://host/` only: allowed when an address of the
    /// allowed list is on that host, else as [`Self::verdict`] says. Without
    /// this, a pattern matching the host blocked the connection of a request
    /// the allowed list let through.
    pub fn connection_verdict(&self, url: &str) -> Verdict {
        if self.firewall && origin(url).is_some_and(|origin| self.allowed_origins.contains(&origin))
        {
            return Verdict::Allowed;
        }
        self.verdict(url)
    }

    /// What the firewall says of a WebSocket to `url`: only the exact lists
    /// apply, as their `ws` and `wss` lines are for these. The patterns
    /// stay for requests, where they always applied.
    pub fn socket_verdict(&self, url: &str) -> Verdict {
        if !self.firewall {
            return Verdict::Allowed;
        }
        let exact = exact(url).unwrap_or_default();
        if !self.allowed_urls.contains(&exact) && self.blocked_urls.contains(&exact) {
            return Verdict::Blocked(Kind::Url, exact);
        }
        Verdict::Allowed
    }
}

/// `url`'s origin, `scheme://host:port`.
fn origin(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    parsed.host_str()?;
    Some(parsed.origin().ascii_serialization())
}

/// `url` as the exact lists compare it: without its query or fragment.
pub fn exact(url: &str) -> Option<String> {
    let mut parsed = url::Url::parse(url.trim()).ok()?;
    parsed.set_query(None);
    parsed.set_fragment(None);
    Some(parsed.to_string())
}

/// Whether `line` can go in an exact list: an `http`, `https`, `ws` or
/// `wss` address with a host and no `?`, `#` or `*`.
pub fn valid_exact(line: &str) -> bool {
    !line.contains(['?', '#', '*'])
        && url::Url::parse(line).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https" | "ws" | "wss") && url.host_str().is_some()
        })
}

/// What's wrong with an exact list as written, if anything.
pub fn exact_problem(text: &str) -> Option<String> {
    if text.len() > EXACT_BYTES {
        return Some(format!(
            "Past {} KiB the list is ignored.",
            EXACT_BYTES / 1024
        ));
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() > EXACT_LINES {
        return Some(format!("Past {EXACT_LINES} lines the list is ignored."));
    }
    lines.iter().position(|line| !valid_exact(line)).map(|at| {
        format!(
            "Line {} isn't an http, https, ws or wss address without ? # or *: it's ignored.",
            at + 1
        )
    })
}

/// The patterns written in `text` that aren't regular expressions.
pub fn invalid_patterns(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && pattern(line).is_none())
        .collect()
}

/// A wildcard rule as a regular expression: `*` stands for anything, the
/// rest for itself, the whole address matched without regard to case.
pub fn wildcard(rule: &str) -> Option<Regex> {
    let parts: Vec<String> = rule.trim().split('*').map(regex::escape).collect();
    regex::RegexBuilder::new(&format!("^{}$", parts.join(".*")))
        .case_insensitive(true)
        .build()
        .ok()
}

fn pattern(rule: &str) -> Option<Regex> {
    regex::RegexBuilder::new(rule.trim())
        .case_insensitive(true)
        .size_limit(1 << 20)
        .build()
        .ok()
}

/// A block the firewall made, or several of the same rule close together.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Blocked {
    pub kind: Kind,
    pub rule: String,
    /// When the last came, in ms since 1970.
    pub at: u64,
    pub count: u32,
}

/// A request the firewall saw.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Seen {
    /// Its address, without the query or fragment.
    pub url: String,
    /// "GET", "POST"…, or none when only the connection was seen.
    pub method: Option<String>,
    pub blocked: bool,
    /// What made it: "Discord API", "Discord files", "Connection" or
    /// "WebSocket".
    pub source: &'static str,
    /// When, in ms since 1970.
    pub at: u64,
}

/// The block log: the newest last.
#[derive(Debug, Default)]
pub struct BlockLog(pub VecDeque<Blocked>);

impl BlockLog {
    /// Notes a block by `rule` at `now`: counted with the last of the same
    /// rule if it came within ten seconds, else a new entry, the oldest
    /// going past [`BLOCK_LOG`].
    pub fn note(&mut self, kind: Kind, rule: &str, now: u64) {
        if let Some(last) = self
            .0
            .iter_mut()
            .rev()
            .find(|entry| entry.kind == kind && entry.rule == rule)
            .filter(|entry| now.saturating_sub(entry.at) <= GROUPED)
        {
            last.count += 1;
            last.at = now;
            return;
        }
        self.0.push_back(Blocked {
            kind,
            rule: rule.to_owned(),
            at: now,
            count: 1,
        });
        while self.0.len() > BLOCK_LOG {
            self.0.pop_front();
        }
    }
}

/// The request log: the newest last.
#[derive(Debug, Default)]
pub struct RequestLog(pub VecDeque<Seen>);

impl RequestLog {
    /// Adds `seen`, then lets go of what's older than `retention` and of
    /// the oldest past `limit`.
    pub fn note(&mut self, seen: Seen, retention: Option<Duration>, limit: usize) {
        let now = seen.at;
        self.0.push_back(seen);
        self.prune(now, retention, limit);
    }

    pub fn prune(&mut self, now: u64, retention: Option<Duration>, limit: usize) {
        if let Some(retention) = retention {
            let oldest = now.saturating_sub(retention.as_millis() as u64);
            while self.0.front().is_some_and(|seen| seen.at < oldest) {
                self.0.pop_front();
            }
        }
        while self.0.len() > limit {
            self.0.pop_front();
        }
    }
}

static RULES: RwLock<Option<Rules>> = RwLock::new(None);
static BLOCKS: Mutex<BlockLog> = Mutex::new(BlockLog(VecDeque::new()));
static REQUESTS: Mutex<RequestLog> = Mutex::new(RequestLog(VecDeque::new()));
/// Counts changes to either log, so a page showing them reads them again
/// only when they changed.
static VERSION: AtomicU64 = AtomicU64::new(0);

/// Takes the firewall's and the logs' settings from now on. A log turned
/// off is emptied.
pub fn set(settings: &Settings) {
    let rules = Rules::new(settings);
    if !rules.record_requests {
        lock(&REQUESTS).0.clear();
    } else {
        lock(&REQUESTS).prune(now_ms(), rules.retention, rules.limit);
    }
    if !rules.record_blocks {
        lock(&BLOCKS).0.clear();
    }
    *RULES
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(rules);
    VERSION.fetch_add(1, Ordering::Relaxed);
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// Whether clients get the firewall's proxy: the firewall or the request
/// log is on. Read as each client is built.
pub fn hooked() -> bool {
    RULES
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .is_some_and(|rules| rules.firewall || rules.record_requests)
}

/// Whether `url` may go, as the firewall says; noted in the logs as they
/// ask.
pub fn check(method: Option<&str>, url: &url::Url, source: &'static str) -> bool {
    judge(method, url, source, Rules::verdict)
}

/// [`check`] for a WebSocket about to open; see [`Rules::socket_verdict`].
pub(crate) fn check_socket(url: &url::Url) -> bool {
    judge(None, url, "WebSocket", Rules::socket_verdict)
}

/// [`check`] with `verdict` as the rule that decides.
fn judge(
    method: Option<&str>,
    url: &url::Url,
    source: &'static str,
    verdict: impl FnOnce(&Rules, &str) -> Verdict,
) -> bool {
    let rules = RULES
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(rules) = rules.as_ref() else {
        return true;
    };
    if !rules.firewall && !rules.record_requests {
        return true;
    }
    // BadgeFarmer's `/science`, while it's on, as NoTrack's Allow Badge
    // Tracking lets it through.
    let verdict = if crate::badge_farm::tracking_allowed(url.as_str()) {
        Verdict::Allowed
    } else {
        verdict(rules, url.as_str())
    };
    let now = now_ms();
    let blocked = verdict != Verdict::Allowed;
    if let Verdict::Blocked(kind, rule) = &verdict {
        tracing::debug!(source, ?kind, "the request firewall blocked a request");
        if rules.record_blocks {
            lock(&BLOCKS).note(*kind, rule, now);
            VERSION.fetch_add(1, Ordering::Relaxed);
        }
    }
    if rules.record_requests {
        lock(&REQUESTS).note(
            Seen {
                url: exact(url.as_str()).unwrap_or_default(),
                method: method.map(str::to_owned),
                blocked,
                source,
                at: now,
            },
            rules.retention,
            rules.limit,
        );
        VERSION.fetch_add(1, Ordering::Relaxed);
    }
    !blocked
}

/// The firewall's proxy: for a connection it blocks, a dead one; for the
/// rest none, so the real proxy (if any) or a straight connection is used.
pub(crate) fn proxy() -> reqwest::Proxy {
    reqwest::Proxy::custom(|url| {
        (!judge(None, url, "Connection", Rules::connection_verdict))
            .then(|| url::Url::parse(DEAD).expect("a fixed address"))
    })
}

/// The block log, the newest first.
pub fn blocks() -> Vec<Blocked> {
    lock(&BLOCKS).0.iter().rev().cloned().collect()
}

pub fn clear_blocks() {
    lock(&BLOCKS).0.clear();
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// The request log, the newest first, without what's past its retention.
pub fn requests() -> Vec<Seen> {
    // The rules before the log, as `judge` takes them.
    let rules = RULES
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut log = lock(&REQUESTS);
    if let Some(rules) = rules.as_ref() {
        log.prune(now_ms(), rules.retention, rules.limit);
    }
    log.0.iter().rev().cloned().collect()
}

pub fn clear_requests() {
    lock(&REQUESTS).0.clear();
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Changes whenever either log does.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(settings: Settings) -> Rules {
        Rules::new(&Settings {
            firewall: true,
            ..settings
        })
    }

    fn blocked(rules: &Rules, url: &str) -> bool {
        rules.verdict(url) != Verdict::Allowed
    }

    #[test]
    fn the_defaults_block_telemetry_and_trackers_but_not_what_backcord_needs() {
        let rules = rules(Settings::default());
        assert_eq!(
            rules.verdict("https://discord.com/api/v9/science"),
            Verdict::Blocked(Kind::Wildcard, "https://*/api/v*/science".into())
        );
        assert!(blocked(
            &rules,
            "https://discord.com/error-reporting-proxy/web"
        ));
        assert!(blocked(
            &rules,
            "https://www.youtube.com/youtubei/v1/log_event?alt=json"
        ));
        assert!(blocked(
            &rules,
            "https://o64374.ingest.sentry.io/api/1/envelope/"
        ));
        assert!(blocked(&rules, "https://www.google-analytics.com/collect"));
        assert!(blocked(&rules, "https://open.spotify.com/"));
        // Allowed patterns win over blocked ones.
        assert!(!blocked(
            &rules,
            "https://www.googleapis.com/youtube/v3/videos"
        ));
        assert!(!blocked(&rules, "https://api.spotify.com/v1/me/player"));
        assert!(!blocked(&rules, "https://discord.com/assets/sentry.abc.js"));
        // What BACKCORD itself needs goes, game detection's list among it.
        assert!(!blocked(&rules, "https://discord.com/api/v9/users/@me"));
        assert!(!blocked(
            &rules,
            "https://discord.com/api/v9/applications/detectable"
        ));
        assert!(!blocked(
            &rules,
            "https://cdn.discordapp.com/avatars/1/a.png"
        ));
        // Off, nothing is blocked.
        let off = Rules::new(&Settings::default());
        assert!(!blocked(&off, "https://discord.com/api/v9/science"));
    }

    /// A server's Insights, and a reaction whose emoji's name holds one of
    /// the blocked words, were stopped as trackers.
    #[test]
    fn discords_api_goes_whatever_words_its_addresses_hold() {
        let rules = rules(Settings::default());
        assert!(!blocked(
            &rules,
            "https://discord.com/api/v9/guilds/10/analytics/overview/visitors"
        ));
        assert!(!blocked(
            &rules,
            "https://discord.com/api/v9/channels/11/messages/12/reactions/stats:61/@me"
        ));
        // Its telemetry stays blocked, and another site can't pass for it.
        assert!(blocked(&rules, "https://discord.com/api/v9/science"));
        assert!(blocked(
            &rules,
            "https://evil.example/analytics?https://discord.com/api/"
        ));
    }

    #[test]
    fn media_presence_sources_go_through_the_defaults() {
        let rules = rules(Settings::default());
        assert!(!blocked(
            &rules,
            "https://api.stats.fm/api/v1/users/x/streams/current"
        ));
        assert!(blocked(&rules, "https://stats.example.com/collect"));
    }

    #[test]
    fn an_allowed_address_lets_its_host_connect_and_sockets_see_the_exact_lists() {
        let rules = rules(Settings {
            allowed_urls: "https://api.stats.example/v1/now".into(),
            blocked_urls: "wss://gateway.discord.gg/".into(),
            ..Settings::default()
        });
        // The hook sees the host alone: allowed for that address's sake.
        assert_eq!(
            rules.connection_verdict("https://api.stats.example/"),
            Verdict::Allowed
        );
        assert!(rules.verdict("https://api.stats.example/") != Verdict::Allowed);
        assert!(rules.connection_verdict("https://other.stats.example/") != Verdict::Allowed);
        // A WebSocket: the exact lists, not the patterns.
        assert_eq!(
            rules.socket_verdict("wss://gateway.discord.gg/?v=9&encoding=json"),
            Verdict::Blocked(Kind::Url, "wss://gateway.discord.gg/".into())
        );
        assert_eq!(
            rules.socket_verdict("wss://dealer.spotify.com/"),
            Verdict::Allowed
        );
        let off = Rules::new(&Settings {
            blocked_urls: "wss://gateway.discord.gg/".into(),
            ..Settings::default()
        });
        assert_eq!(
            off.socket_verdict("wss://gateway.discord.gg/"),
            Verdict::Allowed
        );
    }

    #[test]
    fn exact_lists_come_first_and_ignore_the_query() {
        let rules = rules(Settings {
            blocked_urls: "https://discord.com/api/v9/users/@me\nnot an address\nhttps://x.com/a?b"
                .into(),
            allowed_urls: "https://discord.com/api/v9/science".into(),
            ..Settings::default()
        });
        assert_eq!(
            rules.verdict("https://discord.com/api/v9/users/@me?with=1"),
            Verdict::Blocked(Kind::Url, "https://discord.com/api/v9/users/@me".into())
        );
        assert!(!blocked(&rules, "https://discord.com/api/v9/science"));
        // A line with ? isn't taken.
        assert!(!blocked(&rules, "https://x.com/a"));
        assert!(exact_problem("https://ok.com/\nftp://no.com/").is_some());
        assert_eq!(
            exact_problem("https://ok.com/a\nwss://gateway.discord.gg/"),
            None
        );
        let many = "https://a.com/\n".repeat(EXACT_LINES + 1);
        assert!(exact_problem(&many).is_some());
    }

    #[test]
    fn invalid_patterns_are_ignored_and_named() {
        let rules = rules(Settings {
            blocked_patterns: Some("(unclosed\ntracker".into()),
            allowed_patterns: Some(String::new()),
            wildcards: Some(String::new()),
            ..Settings::default()
        });
        assert!(blocked(&rules, "https://TRACKER.example/"));
        assert!(!blocked(&rules, "https://example.com/(unclosed"));
        assert_eq!(invalid_patterns("(unclosed\nok"), ["(unclosed"]);
    }

    #[test]
    fn the_block_log_groups_a_rule_within_ten_seconds() {
        let mut log = BlockLog::default();
        log.note(Kind::Pattern, "sentry", 1_000);
        log.note(Kind::Pattern, "sentry", 9_000);
        log.note(Kind::Wildcard, "https://*/api/v*/science", 9_500);
        log.note(Kind::Pattern, "sentry", 30_000);
        let counts: Vec<u32> = log.0.iter().map(|entry| entry.count).collect();
        assert_eq!(counts, [2, 1, 1]);
        for at in 0..(BLOCK_LOG as u64 + 20) {
            log.note(Kind::Url, &at.to_string(), 100_000);
        }
        assert_eq!(log.0.len(), BLOCK_LOG);
    }

    #[test]
    fn the_request_log_keeps_its_retention_and_limit() {
        let seen = |at: u64| Seen {
            url: format!("https://discord.com/{at}"),
            method: None,
            blocked: false,
            source: "Connection",
            at,
        };
        let mut log = RequestLog::default();
        let minute = Some(Duration::from_secs(60));
        log.note(seen(0), minute, 2000);
        log.note(seen(30_000), minute, 2000);
        log.note(seen(90_000), minute, 2000);
        let kept: Vec<u64> = log.0.iter().map(|seen| seen.at).collect();
        assert_eq!(kept, [30_000, 90_000]);
        for at in 0..10 {
            log.note(seen(100_000 + at), None, REQUEST_LOG_FEWEST.min(3));
        }
        assert_eq!(log.0.len(), 3);
        assert_eq!(log.0.back().map(|seen| seen.at), Some(100_009));
        // The limit offered is kept within its bounds.
        let rules = rules(Settings {
            limit: 5,
            ..Settings::default()
        });
        assert_eq!(rules.limit, REQUEST_LOG_FEWEST);
    }
}
