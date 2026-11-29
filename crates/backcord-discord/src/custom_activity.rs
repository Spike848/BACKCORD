//! Custom Activity: a Rich Presence this account shows as it chooses, as
//! Vencord's CustomRPC does: a game, a stream, music, a show or a match,
//! with its two lines, its times, its pictures, its party and two buttons.
//! While sharing the game played is on it goes before what a game says over
//! Rich Presence and what detection finds ([`crate::own_activity`]).
//!
//! Pictures need an application's id, from Discord's Developer Portal: an
//! image's name is one of the application's own Rich Presence images, an
//! image's address goes through Discord's media proxy as the desktop client
//! asks for it.

use std::sync::{Arc, LazyLock};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::api::Api;

/// What the activity shows, as Settings' Extra Features write it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomActivity {
    /// The application's id, for its pictures; empty for none.
    pub app_id: String,
    /// The activity's name, as "Playing <name>": none shows without it.
    pub name: String,
    /// Discord's activity type: 0 playing, 1 streaming, 2 listening,
    /// 3 watching, 5 competing.
    pub kind: u8,
    pub details: String,
    pub details_url: String,
    pub state: String,
    pub state_url: String,
    /// A Twitch or YouTube address, while streaming.
    pub stream_url: String,
    /// Its times: 0 none, 1 since it was set, 2 the time of day (since
    /// midnight), 3 from `start` to `end`, each `HH:MM` today.
    pub times: u8,
    pub start: String,
    pub end: String,
    pub large_image: String,
    pub large_text: String,
    pub small_image: String,
    pub small_text: String,
    pub button_one: String,
    pub button_one_url: String,
    pub button_two: String,
    pub button_two_url: String,
    /// The party's size and most, as written: both numbers above none to
    /// show.
    pub party_size: String,
    pub party_max: String,
}

/// The activity chosen, none while it's off.
static CHOSEN: LazyLock<watch::Sender<Option<CustomActivity>>> =
    LazyLock::new(|| watch::channel(None).0);

/// Shows `activity`, or none.
pub fn set_custom_activity(activity: Option<CustomActivity>) {
    let activity = activity.filter(|activity| !activity.name.trim().is_empty());
    CHOSEN.send_if_modified(|old| {
        if *old == activity {
            false
        } else {
            *old = activity;
            true
        }
    });
}

/// Gives the activity to show as the one chosen changes, its pictures
/// asked of Discord, until the receiver goes.
pub(crate) fn start(api: Arc<Api>) -> watch::Receiver<Option<Arc<Value>>> {
    let (shown, receiver) = watch::channel(None);
    let mut chosen = CHOSEN.subscribe();
    tokio::spawn(async move {
        loop {
            let activity = chosen.borrow_and_update().clone();
            let value = match activity {
                None => None,
                Some(activity) => {
                    let since = crate::service::now_ms();
                    let value = match pictured(&api, &activity, since).await {
                        Ok(value) => value,
                        Err(error) => {
                            tracing::warn!(%error, "Custom Activity: its pictures couldn't be had");
                            plain(&activity, since, chrono::Local::now())
                        }
                    };
                    Some(Arc::new(value))
                }
            };
            shown.send_replace(value);
            tokio::select! {
                () = shown.closed() => return,
                result = chosen.changed() => if result.is_err() { return; },
            }
        }
    });
    receiver
}

/// Whether `text` is a Discord id.
fn snowflake(text: &str) -> bool {
    !text.is_empty() && text.len() <= 20 && text.bytes().all(|b| b.is_ascii_digit())
}

fn web_address(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

/// The activity with its application and pictures, which Discord names.
async fn pictured(api: &Api, activity: &CustomActivity, since: u64) -> Result<Value> {
    let mut value = plain(activity, since, chrono::Local::now());
    let app = activity.app_id.trim();
    if !snowflake(app) {
        return Ok(value);
    }
    value["application_id"] = json!(app);
    let images = [
        (
            "large_image",
            activity.large_image.trim(),
            "large_text",
            activity.large_text.trim(),
        ),
        (
            "small_image",
            activity.small_image.trim(),
            "small_text",
            activity.small_text.trim(),
        ),
    ];
    let addresses: Vec<&str> = images
        .iter()
        .map(|(_, image, ..)| *image)
        .filter(|image| web_address(image))
        .collect();
    let external = if addresses.is_empty() {
        Vec::new()
    } else {
        let answer = api.rpc_external_assets(app, &addresses).await?;
        answer
            .as_array()
            .context("invalid external assets")?
            .iter()
            .filter_map(|asset| {
                Some((
                    asset["url"].as_str()?.to_owned(),
                    format!("mp:{}", asset["external_asset_path"].as_str()?),
                ))
            })
            .collect()
    };
    let named = images
        .iter()
        .any(|(_, image, ..)| !image.is_empty() && !web_address(image) && !snowflake(image));
    let own = if named {
        let answer = api.rpc_assets(app).await?;
        answer
            .as_array()
            .context("invalid application assets")?
            .iter()
            .filter_map(|asset| {
                Some((
                    asset["name"].as_str()?.to_owned(),
                    asset["id"].as_str()?.to_owned(),
                ))
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut assets = json!({});
    for (key, image, text_key, text) in images {
        if image.is_empty() {
            continue;
        }
        let found = if web_address(image) {
            external
                .iter()
                .find(|(url, _)| url == image)
                .map(|(_, key)| key.clone())
        } else if snowflake(image) {
            Some(image.to_owned())
        } else {
            own.iter()
                .find(|(name, _)| name == image)
                .map(|(_, id)| id.clone())
        };
        if let Some(found) = found {
            assets[key] = json!(found);
            if !text.is_empty() {
                assets[text_key] = json!(text);
            }
        }
    }
    if assets.as_object().is_some_and(|assets| !assets.is_empty()) {
        value["assets"] = assets;
    }
    Ok(value)
}

/// `HH:MM` today, at `now`'s place, in Unix milliseconds.
fn today_at(text: &str, now: chrono::DateTime<chrono::Local>) -> Option<u64> {
    let time = chrono::NaiveTime::parse_from_str(text.trim(), "%H:%M").ok()?;
    let at = now.date_naive().and_time(time);
    let at = at.and_local_timezone(chrono::Local).earliest()?;
    u64::try_from(at.timestamp_millis()).ok()
}

/// The activity without its application or pictures, set at `since`
/// (Unix milliseconds), its times as at `now`.
fn plain(activity: &CustomActivity, since: u64, now: chrono::DateTime<chrono::Local>) -> Value {
    let kind = match activity.kind {
        kind @ (0 | 1 | 2 | 3 | 5) => kind,
        _ => 0,
    };
    let mut value = json!({"name": activity.name.trim(), "type": kind, "flags": 1});
    for (key, text) in [
        ("details", &activity.details),
        ("details_url", &activity.details_url),
        ("state", &activity.state),
        ("state_url", &activity.state_url),
    ] {
        let text = text.trim();
        let address = key.ends_with("_url");
        if !text.is_empty() && (!address || web_address(text)) {
            value[key] = json!(text);
        }
    }
    if kind == 1 && web_address(activity.stream_url.trim()) {
        value["url"] = json!(activity.stream_url.trim());
    }
    let midnight = today_at("00:00", now);
    let timestamps = match activity.times {
        1 => Some(json!({"start": since})),
        2 => midnight.map(|start| json!({"start": start})),
        3 => {
            let (start, end) = (today_at(&activity.start, now), today_at(&activity.end, now));
            let mut times = json!({});
            if let Some(start) = start {
                times["start"] = json!(start);
            }
            // An end before the start is tomorrow's.
            if let Some(mut end) = end {
                if start.is_some_and(|start| end <= start) {
                    end += 86_400_000;
                }
                times["end"] = json!(end);
            }
            (start.is_some() || end.is_some()).then_some(times)
        }
        _ => None,
    };
    if let Some(timestamps) = timestamps {
        value["timestamps"] = timestamps;
    }
    let buttons: Vec<(&str, &str)> = [
        (activity.button_one.trim(), activity.button_one_url.trim()),
        (activity.button_two.trim(), activity.button_two_url.trim()),
    ]
    .into_iter()
    .filter(|(label, url)| !label.is_empty() && web_address(url))
    .collect();
    if !buttons.is_empty() {
        value["buttons"] = json!(buttons.iter().map(|(label, _)| label).collect::<Vec<_>>());
        value["metadata"] =
            json!({"button_urls": buttons.iter().map(|(_, url)| url).collect::<Vec<_>>()});
    }
    let number = |text: &str| text.trim().parse::<u32>().ok().filter(|number| *number > 0);
    if let (Some(size), Some(max)) = (number(&activity.party_size), number(&activity.party_max))
        && max >= size
    {
        value["party"] = json!({"size": [size, max]});
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn shows_what_is_written_as_discord_takes_an_activity() {
        let now = chrono::Local
            .with_ymd_and_hms(2026, 11, 29, 15, 0, 0)
            .unwrap();
        let activity = CustomActivity {
            name: " BACKCORD ".into(),
            kind: 3,
            details: "Line one".into(),
            state: "Line two".into(),
            state_url: "not an address".into(),
            times: 3,
            start: "14:00".into(),
            end: "13:00".into(),
            button_one: "Site".into(),
            button_one_url: "https://example.com".into(),
            button_two: "No address".into(),
            party_size: "2".into(),
            party_max: "4".into(),
            ..Default::default()
        };
        let value = plain(&activity, 5, now);
        assert_eq!(value["name"], "BACKCORD");
        assert_eq!(value["type"], 3);
        assert_eq!(value["details"], "Line one");
        assert!(value.get("state_url").is_none(), "only addresses");
        let start = value["timestamps"]["start"].as_u64().unwrap();
        let end = value["timestamps"]["end"].as_u64().unwrap();
        assert_eq!(
            end - start,
            23 * 3_600_000,
            "an end before the start is tomorrow's"
        );
        assert_eq!(value["buttons"], json!(["Site"]));
        assert_eq!(
            value["metadata"]["button_urls"],
            json!(["https://example.com"])
        );
        assert_eq!(value["party"]["size"], json!([2, 4]));
        assert!(value.get("url").is_none(), "only while streaming");
    }

    #[test]
    fn since_it_was_set_and_the_time_of_day() {
        let now = chrono::Local
            .with_ymd_and_hms(2026, 11, 29, 15, 0, 0)
            .unwrap();
        let mut activity = CustomActivity {
            name: "Game".into(),
            times: 1,
            kind: 9,
            ..Default::default()
        };
        let value = plain(&activity, 42, now);
        assert_eq!(value["timestamps"]["start"], 42);
        assert_eq!(value["type"], 0, "an unknown type plays");
        activity.times = 2;
        let midnight = plain(&activity, 42, now)["timestamps"]["start"]
            .as_u64()
            .unwrap();
        assert_eq!(
            u64::try_from(now.timestamp_millis()).unwrap() - midnight,
            15 * 3_600_000
        );
    }
}
