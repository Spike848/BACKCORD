//! Discord's HTTP rate limits, which its API asks every client to keep. Each
//! route belongs to a bucket, named in `X-RateLimit-Bucket`, that allows
//! `X-RateLimit-Remaining` more requests until `X-RateLimit-Reset-After`
//! seconds pass, and a 429 marked global pauses every route. Routes about
//! different channels, servers or webhooks share a bucket's name but not its
//! count. BACKCORD waits rather than sending a request Discord would refuse:
//! refusals count against the account, and too many of them get its address
//! blocked for a while.

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::{Duration, Instant},
};

use reqwest::{Method, StatusCode, header::HeaderMap};
use serde_json::Value;

/// The longest BACKCORD waits on a limit before giving up on the request.
pub const MAX_WAIT: Duration = Duration::from_secs(60);

/// A time in seconds that Discord sent, held between `min` and `max`: a
/// negative, endless or huge one would panic, and zero would spin.
pub fn sent_seconds(seconds: f64, min: Duration, max: Duration) -> Duration {
    if seconds.is_nan() {
        return min;
    }
    Duration::from_secs_f64(seconds.clamp(min.as_secs_f64(), max.as_secs_f64()))
}

/// Counts what happened within the last `span`, up to `limit` times.
pub struct Window {
    limit: usize,
    span: Duration,
    times: VecDeque<Instant>,
}

impl Window {
    pub const fn new(limit: usize, span: Duration) -> Self {
        Self {
            limit,
            span,
            times: VecDeque::new(),
        }
    }

    /// How long until it may happen again, if it already happened `limit`
    /// times within the span.
    pub fn full(&mut self, now: Instant) -> Option<Duration> {
        while self
            .times
            .front()
            .is_some_and(|&time| now.duration_since(time) >= self.span)
        {
            self.times.pop_front();
        }
        (self.times.len() >= self.limit)
            .then(|| self.span.saturating_sub(now.duration_since(self.times[0])))
    }

    /// How many times it happened within the span.
    pub fn count(&mut self, now: Instant) -> usize {
        self.full(now);
        self.times.len()
    }

    pub fn push(&mut self, now: Instant) {
        if self.full(now).is_some() {
            self.times.pop_front();
        }
        self.times.push_back(now);
    }
}

/// Discord blocks an address for an hour or more once 10,000 of its
/// requests in 10 minutes were refused as unauthorized, forbidden or too
/// many. BACKCORD stops asking long before: at a tenth of that, something is
/// going wrong, and after a refused login nothing more can work.
pub struct Refusals {
    /// The refusals counted, and since when Discord refused the login.
    inner: Mutex<(Window, Option<Instant>)>,
}

/// How long a refused login stops requests before one goes to see again:
/// a login Discord really ended is refused again at once (and the gateway
/// signs out), one refused by mistake comes back by itself.
const UNAUTHORIZED_HOLD: Duration = Duration::from_secs(60);

/// How many refusals in [`REFUSAL_SPAN`] stop BACKCORD's requests until fewer
/// are recent.
const REFUSAL_LIMIT: usize = 1000;
const REFUSAL_SPAN: Duration = Duration::from_secs(10 * 60);

impl Default for Refusals {
    fn default() -> Self {
        Self {
            inner: Mutex::new((Window::new(REFUSAL_LIMIT, REFUSAL_SPAN), None)),
        }
    }
}

/// Why BACKCORD didn't send a request.
#[derive(Debug, PartialEq, Eq)]
pub enum Stopped {
    /// Discord refused the login.
    Unauthorized,
    /// Too many requests were refused lately; another may go after this.
    Refused(Duration),
}

impl Refusals {
    /// Whether a request may go.
    pub fn check(&self) -> Result<(), Stopped> {
        let mut inner = self.lock();
        let now = Instant::now();
        match inner.1 {
            Some(since) if now.duration_since(since) < UNAUTHORIZED_HOLD => {
                return Err(Stopped::Unauthorized);
            }
            // One request goes to see, and the rest wait another while:
            // lifted for all, every request queued went at once, each
            // refused, each asking twice whether the login was ended, and
            // Discord counts every refusal against the address. An answer
            // that isn't a refusal lifts it ([`Self::answered`]).
            Some(_) => inner.1 = Some(now),
            None => {}
        }
        match inner.0.full(now) {
            Some(wait) => Err(Stopped::Refused(wait)),
            None => Ok(()),
        }
    }

    /// Whether half the refusals that stop BACKCORD's requests came lately:
    /// a job that sends many waits then, so the rest goes on.
    pub fn many(&self) -> bool {
        self.lock().0.count(Instant::now()) >= REFUSAL_LIMIT / 2
    }

    /// Counts the answer to a request, if Discord refused it.
    pub fn answered(&self, status: StatusCode) {
        if matches!(
            status,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
        ) {
            self.lock().0.push(Instant::now());
        } else if status.is_success() {
            // The login works: the request that went to see came back.
            self.lock().1 = None;
        }
    }

    /// A new login came: a refusal of the one before doesn't stop it.
    pub fn relogin(&self) {
        self.lock().1 = None;
    }

    /// Discord refused the login itself; nothing more goes for a while.
    pub fn unauthorized(&self) {
        self.lock().1 = Some(Instant::now());
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (Window, Option<Instant>)> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Default)]
pub struct Limits {
    inner: Mutex<Inner>,
    /// Wakes the requests waiting as an answer says what's left, for each to
    /// look again: after a refill the rest wait only for the first answer.
    answered: tokio::sync::Notify,
}

#[derive(Default)]
struct Inner {
    /// The bucket each route counts against, as Discord last said: its name
    /// and the route's channel, server or webhook.
    buckets_by_route: HashMap<String, String>,
    buckets: HashMap<String, Bucket>,
    /// Every route waits until then.
    global_until: Option<Instant>,
}

struct Bucket {
    remaining: u64,
    reset: Instant,
    /// It refilled, and one request went to learn by how much.
    probing: bool,
    /// When those on their way went, oldest first: an answer that tells of
    /// a new stretch of the limit may not count them.
    on_way: VecDeque<Instant>,
}

impl Bucket {
    /// What the bucket `before` has left after an answer that says
    /// `remaining` until `reset`. The answer doesn't count the requests
    /// still on their way, which `before` does: taken as it is, each answer
    /// let as many more go, and Discord refused them. Nor may the first
    /// answer after a refill, which `before` knows nothing of: another may
    /// have gone while that one took longer than [`PROBE`].
    fn answered(before: Option<&Self>, remaining: u64, reset: Instant, now: Instant) -> Self {
        let on_way = before.map_or_else(VecDeque::new, |before| before.without_one(now));
        let uncounted = u64::try_from(on_way.len()).unwrap_or(u64::MAX);
        let same = before.filter(|before| {
            let apart = reset
                .saturating_duration_since(before.reset)
                .max(before.reset.saturating_duration_since(reset));
            !before.probing && before.reset > now && apart < SAME_RESET
        });
        Self {
            remaining: same.map_or_else(
                || remaining.saturating_sub(uncounted),
                |before| before.remaining.min(remaining),
            ),
            reset,
            probing: false,
            on_way,
        }
    }

    /// Counts one more on its way.
    fn sent(&mut self, now: Instant) {
        self.on_way
            .retain(|sent| now.saturating_duration_since(*sent) < UNANSWERED);
        self.on_way.push_back(now);
    }

    /// Those still on their way once one was answered.
    fn without_one(&self, now: Instant) -> VecDeque<Instant> {
        self.on_way
            .iter()
            .skip(1)
            .filter(|sent| now.saturating_duration_since(**sent) < UNANSWERED)
            .copied()
            .collect()
    }
}

/// What a route's bucket lets go now, for a job that sends many and would
/// rather choose late what each request does than queue them all here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// Discord hasn't told of the route's bucket yet.
    Unknown,
    /// This many requests may go now.
    Free(usize),
    /// The bucket refilled, by how much only the next answer says: one may
    /// go to learn it, and nobody else until it's answered.
    Refilled,
    /// None may go before this long.
    Wait(Duration),
}

/// How far apart two answers' resets may be and still mean the same one:
/// each came after a delay of its own.
const SAME_RESET: Duration = Duration::from_millis(500);

/// How long the others wait at most for the first answer after a bucket
/// refilled: they go on as it comes ([`Limits::acquire`]).
const PROBE: Duration = Duration::from_millis(300);

/// How long a request with no answer counts as on its way: longer than
/// answers take, and short enough that those a lost connection took with it
/// don't hold the next for long.
const UNANSWERED: Duration = Duration::from_secs(10);

/// The routes whose buckets are kept: past it, those of buckets that
/// refilled [`IDLE`] ago or longer go. Each channel read, written in or
/// opened has several of its own, which days of use added up.
const ROUTES: usize = 1000;
/// How long after a bucket refilled it may be forgotten: a route unknown
/// goes at once, as the first of a refilled bucket does.
const IDLE: Duration = Duration::from_secs(10 * 60);

impl Inner {
    /// Forgets the buckets long refilled, and the routes that counted
    /// against them, once there are [`ROUTES`] routes or more.
    fn forget(&mut self, now: Instant) {
        if self.buckets_by_route.len() < ROUTES {
            return;
        }
        self.buckets
            .retain(|_, bucket| now.saturating_duration_since(bucket.reset) < IDLE);
        let buckets = &self.buckets;
        self.buckets_by_route
            .retain(|_, key| buckets.contains_key(key));
    }
}

impl Limits {
    /// Waits until a request on `route` may go, and counts it against its
    /// bucket. Errors when that would take longer than [`MAX_WAIT`].
    pub async fn acquire(&self, route: &str) -> Result<(), Duration> {
        // When the wait last told ends.
        let mut until: Option<Instant> = None;
        loop {
            // From before looking, so an answer between the two isn't missed.
            let answered = self.answered.notified();
            let now = Instant::now();
            let mut wait = self.reserve(route, now);
            if wait.is_zero() {
                return Ok(());
            }
            if wait <= MAX_WAIT {
                until = Some(now + wait);
            } else if let Some(until) = until.filter(|until| *until > now) {
                // Woken early, it waits the rest of that before it fails.
                wait = until - now;
            } else {
                return Err(wait);
            }
            // Woken early, it reserves as one that just came: nothing goes
            // that the bucket, as answered, doesn't let go.
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = answered => {}
            }
        }
    }

    /// How many requests on `route` may go now. It takes none of them:
    /// [`Self::acquire`] still holds each one.
    pub fn room(&self, route: &str) -> Room {
        self.room_at(route, Instant::now())
    }

    fn room_at(&self, route: &str, now: Instant) -> Room {
        let inner = self.lock();
        if let Some(until) = inner.global_until.filter(|until| *until > now) {
            return Room::Wait(until - now);
        }
        let bucket = inner
            .buckets_by_route
            .get(route)
            .and_then(|key| inner.buckets.get(key));
        match bucket {
            None => Room::Unknown,
            Some(bucket) if bucket.reset <= now => Room::Refilled,
            Some(bucket) if bucket.remaining == 0 => Room::Wait(bucket.reset - now),
            Some(bucket) => Room::Free(usize::try_from(bucket.remaining).unwrap_or(usize::MAX)),
        }
    }

    /// How long a request on `route` must wait; when it needn't, the request
    /// takes one of its bucket's remaining requests.
    fn reserve(&self, route: &str, now: Instant) -> Duration {
        let mut inner = self.lock();
        if let Some(until) = inner.global_until {
            if until > now {
                return until - now;
            }
            inner.global_until = None;
        }
        let Some(key) = inner.buckets_by_route.get(route).cloned() else {
            return Duration::ZERO;
        };
        let Some(bucket) = inner.buckets.get_mut(&key) else {
            return Duration::ZERO;
        };
        if bucket.reset <= now {
            // The bucket refilled; Discord's next answer says by how much.
            // One goes to learn it, and the rest wait a moment for that.
            bucket.remaining = 0;
            bucket.reset = now + PROBE;
            bucket.probing = true;
            bucket.sent(now);
            return Duration::ZERO;
        }
        if bucket.remaining == 0 {
            return bucket.reset - now;
        }
        bucket.remaining -= 1;
        bucket.sent(now);
        Duration::ZERO
    }

    /// Learns the limits from an answer to a request on `route` that
    /// Discord didn't refuse with a 429; see [`Self::limited`] for those.
    pub fn update(&self, route: &str, headers: &HeaderMap) {
        self.update_at(route, StatusCode::OK, headers, &Value::Null, Instant::now());
        self.answered.notify_waiters();
    }

    /// Learns the limits from a 429 on `route`, with its JSON `body`, whose
    /// `retry_after` and `global` say the same as the headers, or say it
    /// when the headers don't.
    pub fn limited(&self, route: &str, headers: &HeaderMap, body: &Value) {
        let status = StatusCode::TOO_MANY_REQUESTS;
        self.update_at(route, status, headers, body, Instant::now());
    }

    fn update_at(
        &self,
        route: &str,
        status: StatusCode,
        headers: &HeaderMap,
        body: &Value,
        now: Instant,
    ) {
        let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        let seconds = |value: Option<f64>| {
            value
                .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                .map(|seconds| {
                    sent_seconds(seconds, Duration::ZERO, Duration::from_secs(24 * 3600))
                })
        };
        let header_seconds = |name: &str| seconds(text(name).and_then(|value| value.parse().ok()));
        let reset = header_seconds("x-ratelimit-reset-after");
        let remaining = text("x-ratelimit-remaining").and_then(|value| value.parse().ok());
        let mut inner = self.lock();
        let key = match text("x-ratelimit-bucket") {
            Some(name) => format!("{name}{}", major(route)),
            // A route Discord named no bucket for counts on its own.
            None => inner
                .buckets_by_route
                .get(route)
                .cloned()
                .unwrap_or_else(|| route.to_owned()),
        };
        if status != StatusCode::TOO_MANY_REQUESTS {
            if let (Some(remaining), Some(reset)) = (remaining, reset) {
                let before = inner.buckets.get(&key);
                let bucket = Bucket::answered(before, remaining, now + reset, now);
                inner.buckets.insert(key.clone(), bucket);
            } else if inner
                .buckets
                .get(&key)
                .is_some_and(|bucket| bucket.reset <= now + PROBE)
            {
                // Its answers name no limit: nothing more waits for one.
                inner.buckets.remove(&key);
            }
            if text("x-ratelimit-bucket").is_some() {
                inner.forget(now);
                inner.buckets_by_route.insert(route.to_owned(), key);
            }
            return;
        }
        // A 429 says how long to wait in its body, more precisely, or its
        // headers; without either, a second.
        let wait = seconds(body["retry_after"].as_f64())
            .or_else(|| header_seconds("retry-after"))
            .into_iter()
            .chain(reset)
            .max()
            .unwrap_or(Duration::from_secs(1));
        let global = body["global"] == true
            || text("x-ratelimit-global") == Some("true")
            || text("x-ratelimit-scope") == Some("global");
        if global {
            inner.global_until = Some(now + wait);
            return;
        }
        inner.forget(now);
        let on_way = inner
            .buckets
            .get(&key)
            .map_or_else(VecDeque::new, |bucket| bucket.without_one(now));
        inner.buckets.insert(
            key.clone(),
            Bucket {
                remaining: 0,
                reset: now + wait,
                probing: false,
                on_way,
            },
        );
        inner.buckets_by_route.insert(route.to_owned(), key);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The start of a route that Discord counts limits by on their own: its
/// channel, server, or webhook and token. Empty for other routes.
fn major(route: &str) -> &str {
    let path = route.split_once(' ').map_or(route, |(_, path)| path);
    let segments = match path.split('/').find(|segment| !segment.is_empty()) {
        Some("channels" | "guilds") => 2,
        Some("webhooks") => 3,
        _ => return "",
    };
    // The path starts with a slash, so the one after the major segments is
    // that many further on.
    let end = path
        .match_indices('/')
        .nth(segments)
        .map_or(path.len(), |(index, _)| index);
    &path[..end]
}

/// A request's route as Discord counts its limits: the method and path, with
/// the ids in it replaced, except the channel, server or webhook it's about,
/// whose limits are its own. Reactions' emoji, and the codes and keys of
/// gifts, invites and streams, are replaced too.
pub fn route(method: &Method, path: &str) -> String {
    let path = path.split_once("/api/v9").map_or(path, |(_, rest)| rest);
    let mut out = format!("{method} ");
    let mut previous = "";
    for (index, segment) in path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .enumerate()
    {
        let major = index == 1 && matches!(previous, "channels" | "guilds" | "webhooks");
        let replaced = if major {
            segment
        } else if previous == "reactions" {
            ":emoji"
        } else if previous == "gift-codes" {
            // One limit for them all, and no code in the log.
            ":code"
        } else if index == 1 && previous == "invites" {
            // As theirs: kept, each invite was a route nothing was known of,
            // which went though the bucket they share was empty.
            ":code"
        } else if index == 1 && previous == "streams" {
            ":key"
        } else if segment.bytes().all(|byte| byte.is_ascii_digit()) {
            ":id"
        } else {
            segment
        };
        out.push('/');
        out.push_str(replaced);
        previous = segment;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;
    use serde_json::json;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    #[test]
    fn names_routes_by_their_major_id() {
        assert_eq!(
            route(&Method::GET, "/api/v9/channels/12/messages/34"),
            "GET /channels/12/messages/:id"
        );
        assert_eq!(
            route(
                &Method::PUT,
                "/channels/12/messages/34/reactions/%F0%9F%91%8D/@me"
            ),
            "PUT /channels/12/messages/:id/reactions/:emoji/@me"
        );
        assert_eq!(
            route(&Method::GET, "/users/56/profile"),
            "GET /users/:id/profile"
        );
        assert_eq!(
            route(&Method::POST, "/entitlements/gift-codes/AbCdEfGh/redeem"),
            "POST /entitlements/gift-codes/:code/redeem"
        );
        assert_eq!(
            route(&Method::GET, "/invites/AbCdEfGh"),
            "GET /invites/:code"
        );
        assert_eq!(
            route(&Method::GET, "/streams/guild%3A1%3A2%3A3/preview"),
            "GET /streams/:key/preview"
        );
        assert_eq!(
            route(&Method::POST, "/channels/12/invites"),
            "POST /channels/12/invites"
        );
    }

    /// A job that sends many asks how many may go, which takes none.
    #[test]
    fn a_route_says_how_many_may_go_now() {
        let limits = Limits::default();
        let now = Instant::now();
        let route = "PATCH /guilds/1/members/:id";
        assert_eq!(limits.room_at(route, now), Room::Unknown);
        let answer = headers(&[
            ("x-ratelimit-bucket", "abc"),
            ("x-ratelimit-remaining", "2"),
            ("x-ratelimit-reset-after", "10"),
        ]);
        limits.update_at(route, StatusCode::OK, &answer, &Value::Null, now);
        assert_eq!(limits.room_at(route, now), Room::Free(2));
        assert_eq!(limits.room_at(route, now), Room::Free(2), "none taken");
        for _ in 0..2 {
            assert_eq!(limits.reserve(route, now), Duration::ZERO);
        }
        let ten = Duration::from_secs(10);
        assert_eq!(limits.room_at(route, now), Room::Wait(ten));
        assert_eq!(limits.room_at(route, now + ten), Room::Refilled);
        // Another server's members have a bucket of their own; a global
        // limit holds them too.
        let other = "PATCH /guilds/2/members/:id";
        assert_eq!(limits.room_at(other, now), Room::Unknown);
        let body = json!({"retry_after": 3.0, "global": true});
        let limited = StatusCode::TOO_MANY_REQUESTS;
        limits.update_at(route, limited, &HeaderMap::new(), &body, now);
        let three = Duration::from_secs(3);
        assert_eq!(limits.room_at(other, now), Room::Wait(three));
    }

    /// An answer that didn't count the requests still on their way gave
    /// their places away again, and Discord refused as many.
    #[test]
    fn an_answer_doesnt_give_back_what_is_on_its_way() {
        let limits = Limits::default();
        let now = Instant::now();
        let route = "GET /channels/1/messages";
        let answer = |remaining, reset, now| {
            limits.update_at(
                route,
                StatusCode::OK,
                &headers(&[
                    ("x-ratelimit-bucket", "abc"),
                    ("x-ratelimit-remaining", remaining),
                    ("x-ratelimit-reset-after", reset),
                ]),
                &Value::Null,
                now,
            );
        };
        answer("3", "5", now);
        for _ in 0..3 {
            assert_eq!(limits.reserve(route, now), Duration::ZERO);
        }
        // The first of the three is answered, a little later.
        let later = now + Duration::from_millis(100);
        answer("2", "4.9", later);
        assert!(!limits.reserve(route, later).is_zero(), "all three count");
        answer("1", "4.9", later);
        answer("0", "4.9", later);

        // The next window's answer counts anew.
        let next = now + Duration::from_millis(4900);
        answer("4", "5", next);
        for _ in 0..4 {
            assert_eq!(limits.reserve(route, next), Duration::ZERO);
        }
        assert!(!limits.reserve(route, next).is_zero());
    }

    /// Each channel has routes and buckets of its own, which were kept for
    /// as long as BACKCORD ran.
    #[test]
    fn buckets_long_refilled_are_forgotten_and_those_in_use_stay() {
        let limits = Limits::default();
        let start = Instant::now();
        let answer = |route: &str, reset: &str, now| {
            limits.update_at(
                route,
                StatusCode::OK,
                &headers(&[
                    ("x-ratelimit-bucket", "abc"),
                    ("x-ratelimit-remaining", "0"),
                    ("x-ratelimit-reset-after", reset),
                ]),
                &Value::Null,
                now,
            );
        };
        let held = "GET /channels/held/messages";
        answer(held, "7200", start);
        for channel in 0..ROUTES * 3 {
            let now = start + Duration::from_secs(channel as u64);
            answer(&format!("GET /channels/{channel}/messages"), "1", now);
        }
        let now = start + Duration::from_secs(ROUTES as u64 * 3);
        {
            let inner = limits.lock();
            assert!(inner.buckets_by_route.len() <= ROUTES);
            assert!(inner.buckets.len() <= ROUTES);
        }
        assert!(!limits.reserve(held, now).is_zero(), "still empty");
        let last = format!("GET /channels/{}/messages", ROUTES * 3 - 1);
        assert_eq!(limits.reserve(&last, now), Duration::ZERO, "it refilled");
        assert!(!limits.reserve(&last, now).is_zero(), "and one went to see");
    }

    #[test]
    fn waits_for_an_empty_bucket_and_a_global_limit() {
        let limits = Limits::default();
        let now = Instant::now();
        let route = "POST /channels/1/messages";
        let ok = StatusCode::OK;
        let limited = StatusCode::TOO_MANY_REQUESTS;
        assert_eq!(
            limits.reserve(route, now),
            Duration::ZERO,
            "unknown routes go"
        );
        limits.update_at(
            route,
            ok,
            &headers(&[
                ("x-ratelimit-bucket", "abc"),
                ("x-ratelimit-remaining", "1"),
                ("x-ratelimit-reset-after", "2.5"),
            ]),
            &Value::Null,
            now,
        );
        assert_eq!(limits.reserve(route, now), Duration::ZERO, "one left");
        assert_eq!(limits.reserve(route, now), Duration::from_millis(2500));
        assert_eq!(
            limits.reserve(route, now + Duration::from_secs(3)),
            Duration::ZERO,
            "refilled"
        );

        // A 429 for the bucket empties it until Discord says.
        limits.update_at(
            route,
            limited,
            &headers(&[
                ("x-ratelimit-bucket", "abc"),
                ("x-ratelimit-remaining", "3"),
                ("retry-after", "4"),
            ]),
            &Value::Null,
            now,
        );
        assert_eq!(limits.reserve(route, now), Duration::from_secs(4));

        // A global one holds every route.
        limits.update_at(
            "GET /users/@me",
            limited,
            &headers(&[("x-ratelimit-global", "true"), ("retry-after", "7")]),
            &Value::Null,
            now,
        );
        assert_eq!(limits.reserve("GET /gateway", now), Duration::from_secs(7));
        assert_eq!(
            limits.reserve("GET /gateway", now + Duration::from_secs(8)),
            Duration::ZERO
        );
    }

    /// Every request waiting went at once when a bucket refilled, and all
    /// but the first few were refused.
    #[test]
    fn one_request_goes_to_learn_a_refilled_bucket() {
        let limits = Limits::default();
        let start = Instant::now();
        let route = "GET /channels/1/messages";
        let answer = |remaining, now| {
            limits.update_at(
                route,
                StatusCode::OK,
                &headers(&[
                    ("x-ratelimit-bucket", "abc"),
                    ("x-ratelimit-remaining", remaining),
                    ("x-ratelimit-reset-after", "5"),
                ]),
                &Value::Null,
                now,
            );
        };
        answer("0", start);
        let refilled = start + Duration::from_secs(5);
        assert_eq!(limits.reserve(route, refilled), Duration::ZERO);
        assert_eq!(limits.reserve(route, refilled), PROBE, "the rest wait");
        // Its answer says how many more may go.
        answer("1", refilled);
        assert_eq!(limits.reserve(route, refilled), Duration::ZERO);
        assert_eq!(limits.reserve(route, refilled), Duration::from_secs(5));

        // One that never comes back holds the rest no longer than that.
        let again = refilled + Duration::from_secs(5);
        assert_eq!(limits.reserve(route, again), Duration::ZERO);
        assert_eq!(limits.reserve(route, again + PROBE), Duration::ZERO);

        // An answer that names no limit lets them all go.
        let last = again + PROBE;
        limits.update_at(route, StatusCode::OK, &HeaderMap::new(), &Value::Null, last);
        for _ in 0..3 {
            assert_eq!(limits.reserve(route, last), Duration::ZERO);
        }
    }

    /// The rest slept the whole of [`PROBE`], however soon the first answer
    /// came. Woken, they go only as far as it lets them.
    #[tokio::test]
    async fn the_rest_go_as_the_first_answer_after_a_refill_comes() {
        let limits = Limits::default();
        let route = "POST /channels/1/attachments";
        let answer = |remaining: &str, reset: &str| {
            limits.update(
                route,
                &headers(&[
                    ("x-ratelimit-bucket", "abc"),
                    ("x-ratelimit-remaining", remaining),
                    ("x-ratelimit-reset-after", reset),
                ]),
            );
        };
        // Refilled already.
        answer("0", "0");
        assert_eq!(limits.acquire(route).await, Ok(()), "one goes to learn");
        let mut waiting: Vec<_> = (0..4).map(|_| Box::pin(limits.acquire(route))).collect();
        let mut gone = || {
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            waiting.retain_mut(|request| request.as_mut().poll(&mut cx).is_pending());
            4 - waiting.len()
        };
        assert_eq!(gone(), 0, "the rest wait for its answer");
        answer("2", "30");
        assert_eq!(gone(), 2, "as many as it says are left, at once");
        // Another's answer wakes them too, and lets none go.
        answer("0", "30");
        assert_eq!(gone(), 2);
    }

    /// With answers that take longer than the wait for the first, a second
    /// went to learn a refilled bucket too, which the first one's answer
    /// doesn't count: one too many went in each stretch, and Discord
    /// refused it.
    #[test]
    fn an_answer_after_a_refill_leaves_room_for_those_on_their_way() {
        let limits = Limits::default();
        let start = Instant::now();
        let route = "PATCH /guilds/1/members/:id";
        let answer = |remaining, now| {
            limits.update_at(
                route,
                StatusCode::OK,
                &headers(&[
                    ("x-ratelimit-bucket", "abc"),
                    ("x-ratelimit-remaining", remaining),
                    ("x-ratelimit-reset-after", "5"),
                ]),
                &Value::Null,
                now,
            );
        };
        let ms = Duration::from_millis;
        answer("0", start);
        let refilled = start + Duration::from_secs(5);
        assert_eq!(limits.room_at(route, refilled), Room::Refilled);
        assert_eq!(limits.reserve(route, refilled), Duration::ZERO);
        assert!(matches!(limits.room_at(route, refilled), Room::Wait(_)));
        // Not answered yet: one more may go, for one that never is.
        let second = refilled + PROBE;
        assert_eq!(limits.room_at(route, second), Room::Refilled);
        assert_eq!(limits.reserve(route, second), Duration::ZERO);
        // The first took one of ten, and the second is still to come.
        let first = refilled + ms(400);
        answer("9", first);
        assert_eq!(limits.room_at(route, first), Room::Free(8));
        answer("8", refilled + ms(700));
        assert_eq!(limits.room_at(route, refilled + ms(700)), Room::Free(8));

        // Four more go as the stretch ends, and come in the next one: the
        // first of their answers says six are left once the rest came.
        let late = refilled + ms(5300);
        for _ in 0..4 {
            assert_eq!(limits.reserve(route, late), Duration::ZERO);
        }
        let next = late + ms(500);
        answer("9", next);
        assert_eq!(limits.room_at(route, next), Room::Free(6));
        // One whose answer never comes is forgotten.
        let long = late + UNANSWERED + ms(1);
        assert_eq!(limits.reserve(route, long), Duration::ZERO);
        answer("9", long + ms(100));
        assert_eq!(limits.room_at(route, long + ms(100)), Room::Free(9));
    }

    #[test]
    fn channels_sharing_a_bucket_count_apart() {
        let limits = Limits::default();
        let now = Instant::now();
        let first = "POST /channels/1/messages";
        let second = "POST /channels/2/messages";
        let answer = |route, remaining| {
            limits.update_at(
                route,
                StatusCode::OK,
                &headers(&[
                    ("x-ratelimit-bucket", "abc"),
                    ("x-ratelimit-remaining", remaining),
                    ("x-ratelimit-reset-after", "5"),
                ]),
                &Value::Null,
                now,
            );
        };
        answer(first, "0");
        answer(second, "4");
        assert_eq!(
            limits.reserve(first, now),
            Duration::from_secs(5),
            "the second channel's answer leaves the first one's count"
        );
        for _ in 0..4 {
            assert_eq!(limits.reserve(second, now), Duration::ZERO);
        }
        assert_eq!(limits.reserve(second, now), Duration::from_secs(5));

        // A 429 in one channel doesn't hold the other.
        let limits = Limits::default();
        answer(second, "4");
        limits.update_at(
            first,
            StatusCode::TOO_MANY_REQUESTS,
            &headers(&[("x-ratelimit-bucket", "abc"), ("retry-after", "3")]),
            &Value::Null,
            now,
        );
        assert_eq!(limits.reserve(first, now), Duration::from_secs(3));
        assert_eq!(limits.reserve(second, now), Duration::ZERO);
    }

    #[test]
    fn a_429_without_a_bucket_still_waits() {
        let limits = Limits::default();
        let now = Instant::now();
        let route = "PUT /channels/1/messages/:id/reactions/:emoji/@me";
        let limited = StatusCode::TOO_MANY_REQUESTS;
        limits.update_at(
            route,
            limited,
            &HeaderMap::new(),
            &json!({"retry_after": 0.75, "global": false}),
            now,
        );
        assert_eq!(limits.reserve(route, now), Duration::from_millis(750));
        assert_eq!(
            limits.reserve("PUT /channels/2/messages/:id/reactions/:emoji/@me", now),
            Duration::ZERO,
            "another channel goes"
        );
        assert_eq!(
            limits.reserve(route, now + Duration::from_secs(1)),
            Duration::ZERO
        );

        // Only the header.
        limits.update_at(
            route,
            limited,
            &headers(&[("retry-after", "2")]),
            &Value::Null,
            now,
        );
        assert_eq!(limits.reserve(route, now), Duration::from_secs(2));

        // Nothing at all: a second.
        let other = "GET /users/:id/profile";
        limits.update_at(other, limited, &HeaderMap::new(), &Value::Null, now);
        assert_eq!(limits.reserve(other, now), Duration::from_secs(1));

        // Global in the body alone holds every route.
        limits.update_at(
            other,
            limited,
            &HeaderMap::new(),
            &json!({"retry_after": 6.0, "global": true}),
            now,
        );
        assert_eq!(limits.reserve("GET /gateway", now), Duration::from_secs(6));
    }

    #[test]
    fn finds_the_major_part_of_a_route() {
        assert_eq!(major("POST /channels/1/messages"), "/channels/1");
        assert_eq!(major("GET /guilds/2"), "/guilds/2");
        assert_eq!(
            major("POST /webhooks/3/token/messages"),
            "/webhooks/3/token"
        );
        assert_eq!(major("GET /users/@me"), "");
    }

    #[test]
    fn a_window_counts_only_what_is_recent() {
        let start = Instant::now();
        let mut window = Window::new(2, Duration::from_secs(10));
        window.push(start);
        assert_eq!(window.full(start), None);
        window.push(start + Duration::from_secs(4));
        assert_eq!(
            window.full(start + Duration::from_secs(5)),
            Some(Duration::from_secs(5)),
            "full until the first is ten seconds old"
        );
        assert_eq!(window.full(start + Duration::from_secs(10)), None);
    }

    /// A refused login stops requests for a minute, then one goes again
    /// to see: a login refused by mistake comes back by itself.
    #[test]
    fn a_refused_login_is_asked_again_after_a_minute() {
        let refusals = Refusals::default();
        refusals.unauthorized();
        assert_eq!(refusals.check(), Err(Stopped::Unauthorized));
        let long_ago = Instant::now()
            .checked_sub(UNAUTHORIZED_HOLD + Duration::from_secs(1))
            .expect("an instant a minute ago");
        refusals.lock().1 = Some(long_ago);
        assert_eq!(refusals.check(), Ok(()), "one goes to see");
        assert_eq!(
            refusals.check(),
            Err(Stopped::Unauthorized),
            "the rest wait for its answer"
        );
        refusals.answered(StatusCode::OK);
        assert_eq!(refusals.check(), Ok(()), "lifted once one is answered");
        assert_eq!(refusals.check(), Ok(()), "and stays lifted");
    }

    #[test]
    fn a_new_login_lifts_the_refusal_of_the_one_before() {
        let refusals = Refusals::default();
        refusals.unauthorized();
        assert_eq!(refusals.check(), Err(Stopped::Unauthorized));
        refusals.relogin();
        assert_eq!(refusals.check(), Ok(()));
    }

    #[test]
    fn many_refusals_hold_long_jobs_before_they_stop_every_request() {
        let refusals = Refusals::default();
        for _ in 0..REFUSAL_LIMIT / 2 - 1 {
            refusals.answered(StatusCode::TOO_MANY_REQUESTS);
        }
        assert!(!refusals.many());
        refusals.answered(StatusCode::FORBIDDEN);
        assert!(refusals.many());
        assert_eq!(refusals.check(), Ok(()), "the window's still go");
    }

    #[test]
    fn refusals_stop_requests_before_discord_blocks_the_address() {
        let refusals = Refusals::default();
        for _ in 0..REFUSAL_LIMIT - 1 {
            refusals.answered(StatusCode::FORBIDDEN);
            refusals.answered(StatusCode::OK);
            refusals.answered(StatusCode::NOT_FOUND);
        }
        assert_eq!(refusals.check(), Ok(()));
        refusals.answered(StatusCode::TOO_MANY_REQUESTS);
        assert!(
            matches!(refusals.check(), Err(Stopped::Refused(wait)) if wait > Duration::from_secs(9 * 60))
        );

        let refusals = Refusals::default();
        refusals.answered(StatusCode::UNAUTHORIZED);
        assert_eq!(
            refusals.check(),
            Ok(()),
            "one refused request isn't a refused login"
        );
        refusals.unauthorized();
        assert_eq!(refusals.check(), Err(Stopped::Unauthorized));
    }
}
