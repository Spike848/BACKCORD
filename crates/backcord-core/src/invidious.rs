//! Invidious Embeds: a YouTube video's card plays in an Invidious
//! instance's embedded player in place of YouTube's own, which keeps
//! Google's tracking out (`web_video.rs` frames it). The instance is the
//! one typed in the plug-in's settings, or else the fastest to answer of
//! the healthiest ones api.invidious.io lists, looked for on a thread of
//! its own as the first video plays. Nothing of the account goes to either: only the
//! video's id, to the instance.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use serde_json::Value;

struct State {
    on: bool,
    /// The instance typed in the settings.
    custom: Option<String>,
    /// The fastest found.
    found: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    on: false,
    custom: None,
    found: None,
});
/// A search for the fastest instance is under way.
static LOOKING: AtomicBool = AtomicBool::new(false);

/// Where the instances are listed, the healthiest first.
const LIST: &str = "https://api.invidious.io/instances.json?sort_by=type,health";
/// How many of the list are timed.
const TRIED_MOST: usize = 8;

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Turns it on or off, with the instance typed, if any.
pub fn set(on: bool, typed: &str) {
    let mut state = state();
    state.on = on;
    state.custom = clean_host(typed);
}

/// Forgets the instance found and looks for the fastest again.
pub fn find_again() {
    state().found = None;
    look_for_fastest();
}

/// The instance YouTube videos play on; none while it's off or none is
/// known yet, when YouTube's own player shows. With none typed, the first
/// video asked for starts the search for the fastest.
pub fn host() -> Option<String> {
    let known = {
        let state = state();
        if !state.on {
            return None;
        }
        state.custom.clone().or_else(|| state.found.clone())
    };
    if known.is_none() {
        look_for_fastest();
    }
    known
}

/// The instance found by itself, and whether a search is under way.
pub fn found() -> (Option<String>, bool) {
    (state().found.clone(), LOOKING.load(Ordering::Relaxed))
}

/// An instance's host as typed, without its scheme or a path: letters,
/// digits, dots and hyphens, with a dot, and a port if it has one.
pub fn clean_host(typed: &str) -> Option<String> {
    let typed = typed.trim().to_lowercase();
    let rest = typed
        .strip_prefix("https://")
        .or_else(|| typed.strip_prefix("http://"))
        .unwrap_or(&typed);
    let host = rest.split(['/', '?', '#']).next()?;
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    let named = name.contains('.')
        && !name.starts_with(['.', '-'])
        && !name.ends_with(['.', '-'])
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-');
    let ported = port.is_none_or(|port| !port.is_empty() && port.parse::<u16>().is_ok());
    (named && ported).then(|| host.to_owned())
}

/// The hosts to time, of api.invidious.io's answer: its HTTPS instances
/// in the order given, the first [`TRIED_MOST`].
pub fn listed(answer: &Value) -> Vec<String> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry[1]["type"] == "https")
        .filter_map(|entry| clean_host(entry[1]["uri"].as_str().or(entry[0].as_str())?))
        .take(TRIED_MOST)
        .collect()
}

fn look_for_fastest() {
    if LOOKING.swap(true, Ordering::Relaxed) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("backcord-invidious".into())
        .spawn(|| {
            let fastest = fastest();
            match &fastest {
                Some(host) => tracing::info!(%host, "Invidious Embeds: instance chosen"),
                None => tracing::warn!("Invidious Embeds: no instance answered"),
            }
            if fastest.is_some() {
                state().found = fastest;
            }
            LOOKING.store(false, Ordering::Relaxed);
        });
    if started.is_err() {
        LOOKING.store(false, Ordering::Relaxed);
    }
}

/// Without Discord there are no cards to play.
#[cfg(not(feature = "discord"))]
fn fastest() -> Option<String> {
    let _ = (LIST, listed(&Value::Null));
    None
}

/// Times each listed instance's embed page, all at once, and gives the
/// first to answer well.
#[cfg(feature = "discord")]
fn fastest() -> Option<String> {
    use std::time::{Duration, Instant};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let client = backcord_discord::net::https_client()
        .user_agent(concat!("BACKCORD/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(6))
        .build()
        .ok()?;
    runtime.block_on(async {
        let answer = client.get(LIST).send().await.ok()?;
        let read = backcord_discord::file_fetch::read(answer, 4 * 1024 * 1024);
        let answer: Value = serde_json::from_slice(&read.await.ok()?).ok()?;
        let mut asked = tokio::task::JoinSet::new();
        for host in listed(&answer) {
            let client = client.clone();
            asked.spawn(async move {
                let began = Instant::now();
                // "Me at the zoo", the first video: every instance has it.
                let page = format!("https://{host}/embed/jNQXAC9IVRw");
                let answer = client.get(page).send().await.ok()?;
                answer
                    .status()
                    .is_success()
                    .then(|| (began.elapsed(), host))
            });
        }
        let mut best: Option<(Duration, String)> = None;
        while let Some(done) = asked.join_next().await {
            if let Ok(Some(timed)) = done
                && best.as_ref().is_none_or(|best| timed.0 < best.0)
            {
                best = Some(timed);
            }
        }
        best.map(|(_, host)| host)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_instance_is_its_host_alone() {
        assert_eq!(
            clean_host(" https://Yewtu.be/ ").as_deref(),
            Some("yewtu.be")
        );
        assert_eq!(
            clean_host("inv.example.org:8443/embed/x").as_deref(),
            Some("inv.example.org:8443")
        );
        for bad in [
            "",
            "localhost",
            "a b.com",
            "x.com:port",
            "evil.com\"><script>",
            ".com",
        ] {
            assert_eq!(clean_host(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_https_instances_are_timed_in_the_order_listed() {
        let answer = json!([
            ["a.example", {"type": "https", "uri": "https://a.example"}],
            ["b.onion", {"type": "onion", "uri": "http://b.onion"}],
            ["c.example", {"type": "https", "uri": "https://c.example/"}],
            ["d.example", {"type": "https"}],
        ]);
        assert_eq!(listed(&answer), ["a.example", "c.example", "d.example"]);
        assert!(listed(&json!({"error": true})).is_empty());
    }
}
