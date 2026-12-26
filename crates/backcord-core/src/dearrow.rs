//! DeArrow: YouTube links' previews show the title the DeArrow community
//! voted for, less clickbaity than the original, as Equicord's Dearrow
//! does. Each video is asked of DeArrow's public API once a run, without a
//! key, on a thread of its own, and only while the plug-in is on; the
//! timeline asks again for its rows as answers come ([`version`]).

use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

use serde_json::Value;

static ON: AtomicBool = AtomicBool::new(false);
/// Counts each answer kept.
static VERSION: AtomicU64 = AtomicU64::new(0);
/// Each video asked for: none while its answer hasn't come, then its title
/// if DeArrow has one.
static TITLES: LazyLock<Mutex<HashMap<String, Option<Option<String>>>>> =
    LazyLock::new(Mutex::default);
/// The asking thread's queue, once started.
static ASKS: Mutex<Option<mpsc::Sender<String>>> = Mutex::new(None);

/// The most videos kept; past it, the answers are forgotten.
const KEPT_MOST: usize = 2000;

/// Turns it on or off.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
    VERSION.fetch_add(1, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Changes as answers come, so what shows them is made again.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// The YouTube video `url` opens, by its id.
pub fn video_id(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    let id = match host {
        "youtu.be" => path.split(['?', '#', '/']).next()?,
        "youtube.com" | "music.youtube.com" => {
            if let Some(after) = path
                .strip_prefix("shorts/")
                .or_else(|| path.strip_prefix("embed/"))
                .or_else(|| path.strip_prefix("live/"))
            {
                after.split(['?', '#', '/']).next()?
            } else {
                let query = path.strip_prefix("watch?")?;
                query
                    .split(['&', '#'])
                    .find_map(|pair| pair.strip_prefix("v="))?
            }
        }
        _ => return None,
    };
    let valid = id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    valid.then(|| id.to_owned())
}

/// The title DeArrow's `branding` answer gives: the first the community
/// wrote that isn't the original, voted for or locked.
pub fn branded_title(answer: &Value) -> Option<String> {
    answer["titles"].as_array()?.iter().find_map(|title| {
        let trusted = title["locked"] == true || title["votes"].as_i64().unwrap_or(-1) >= 0;
        if title["original"] == true || !trusted {
            return None;
        }
        // DeArrow marks words to keep as written with a `>`.
        let text: String = title["title"]
            .as_str()?
            .split_whitespace()
            .map(|word| word.strip_prefix('>').unwrap_or(word))
            .collect::<Vec<_>>()
            .join(" ");
        (!text.is_empty()).then_some(text)
    })
}

/// DeArrow's title for the YouTube video `url` opens, once known; asking
/// for it the first time. None while it's off.
pub fn title(url: &str) -> Option<String> {
    if !on() {
        return None;
    }
    let id = video_id(url)?;
    let mut titles = TITLES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(known) = titles.get(&id) {
        return known.clone().flatten();
    }
    if titles.len() >= KEPT_MOST {
        titles.clear();
    }
    titles.insert(id.clone(), None);
    drop(titles);
    ask(id);
    None
}

fn ask(id: String) {
    let mut asks = ASKS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(sender) = asks.as_ref()
        && sender.send(id.clone()).is_ok()
    {
        return;
    }
    let (sender, receiver) = mpsc::channel();
    let started = std::thread::Builder::new()
        .name("backcord-dearrow".into())
        .spawn(move || run(receiver));
    if started.is_ok() && sender.send(id).is_ok() {
        *asks = Some(sender);
    }
}

fn keep(id: &str, title: Option<String>) {
    let mut titles = TITLES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    titles.insert(id.to_owned(), Some(title));
    drop(titles);
    VERSION.fetch_add(1, Ordering::Relaxed);
}

fn run(asks: mpsc::Receiver<String>) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return tracing::warn!(%error, "DeArrow can't start"),
    };
    let client = backcord_discord::net::https_client()
        .user_agent(concat!("BACKCORD/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(10))
        .build();
    let Ok(client) = client else { return };
    while let Ok(id) = asks.recv() {
        let answer = runtime.block_on(async {
            let url = reqwest::Url::parse_with_params(
                "https://sponsor.ajay.app/api/branding",
                [("videoID", id.as_str())],
            )
            .ok()?;
            let response = client.get(url).send().await.ok()?;
            // No branding yet is a 404.
            if !response.status().is_success() {
                return Some(Value::Null);
            }
            let read = backcord_discord::file_fetch::read(response, 1024 * 1024);
            serde_json::from_slice::<Value>(&read.await.ok()?).ok()
        });
        match answer {
            Some(answer) => keep(&id, branded_title(&answer)),
            // Asked again the next time it shows.
            None => {
                let mut titles = TITLES
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                titles.remove(&id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_video_in_youtube_links() {
        let id = Some("dQw4w9WgXcQ".to_owned());
        assert_eq!(
            video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1"),
            id
        );
        assert_eq!(video_id("https://youtu.be/dQw4w9WgXcQ?si=x"), id);
        assert_eq!(video_id("https://youtube.com/shorts/dQw4w9WgXcQ"), id);
        assert_eq!(
            video_id("https://m.youtube.com/watch?feature=a&v=dQw4w9WgXcQ"),
            id
        );
        assert_eq!(video_id("https://example.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(video_id("https://www.youtube.com/watch?v=short"), None);
    }

    #[test]
    fn takes_the_first_trusted_title_that_isnt_the_original() {
        let answer = json!({"titles": [
            {"title": "Original", "original": true, "votes": 5, "locked": false},
            {"title": "Downvoted", "original": false, "votes": -1, "locked": false},
            {"title": "The >iPhone review", "original": false, "votes": 0, "locked": false},
        ]});
        assert_eq!(branded_title(&answer).as_deref(), Some("The iPhone review"));
        assert_eq!(branded_title(&json!({"titles": []})), None);
        assert_eq!(branded_title(&Value::Null), None);
    }

    #[test]
    fn nothing_is_asked_while_off() {
        set_on(false);
        assert_eq!(title("https://youtu.be/dQw4w9WgXcQ"), None);
        assert!(TITLES.lock().unwrap().is_empty());
    }
}
