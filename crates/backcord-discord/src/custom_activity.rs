//! Custom Activity: a Rich Presence this account shows as it chooses, as
//! Vencord's CustomRPC does: a game, a stream, music, a show or a match,
//! with its two lines, its times, its pictures, its party and two buttons.
//! While sharing the game played is on it goes before what a game says over
//! Rich Presence and what detection finds ([`crate::own_activity`]).
//!
//! A picture is given by its address, such as one on Imgur, which goes
//! through Discord's media proxy as the desktop client asks for it. Discord
//! asks the proxy in an application's name, any application's: without one
//! written, [`PICTURES_APP`]'s. With one written, a picture may also be one
//! of its own Rich Presence images, by name.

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

/// The application pictures and buttons go under when none is written:
/// Discord's own Watch Together.
pub(crate) const PICTURES_APP: &str = "880218394199220334";

/// `address` as the picture itself: an Imgur page's link, of one picture,
/// as its file's; any other as it is.
fn picture_address(address: &str) -> String {
    let address = address.trim();
    let page = ["https://imgur.com/", "https://www.imgur.com/"]
        .iter()
        .find_map(|site| address.strip_prefix(site));
    match page {
        Some(id) if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric()) => {
            format!("https://i.imgur.com/{id}.png")
        }
        _ => address.to_owned(),
    }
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

/// How long until an activity's pictures are asked for again, when Discord
/// couldn't be reached.
const PICTURES_RETRY: std::time::Duration = std::time::Duration::from_secs(60);

/// Gives the activity to show as the one chosen changes, its pictures
/// asked of Discord, until the receiver goes.
pub(crate) fn start(api: Arc<Api>) -> watch::Receiver<Option<Arc<Value>>> {
    let (shown, receiver) = watch::channel(None);
    let mut chosen = CHOSEN.subscribe();
    tokio::spawn(async move {
        // When it was set: a new day, or its pictures asked for again,
        // keeps it.
        let mut since = crate::service::now_ms();
        let mut same = false;
        loop {
            let activity = chosen.borrow_and_update().clone();
            if !std::mem::take(&mut same) {
                since = crate::service::now_ms();
            }
            // Times of day are today's, so they're set again at midnight.
            let daily = activity
                .as_ref()
                .is_some_and(|activity| matches!(activity.times, 2 | 3));
            let mut incomplete = false;
            let value = match activity {
                None => None,
                Some(activity) => {
                    let value = match pictured(&api, &activity, since).await {
                        Ok(value) => value,
                        Err(error) => {
                            tracing::warn!(%error, "Custom Activity: its pictures couldn't be had");
                            incomplete = crate::api::may_work_later(&error);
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
                () = tokio::time::sleep(until_tomorrow(chrono::Local::now())), if daily => {
                    same = true;
                }
                () = tokio::time::sleep(PICTURES_RETRY), if incomplete => same = true,
            }
        }
    });
    receiver
}

/// Whether `text` is a Discord id.
fn snowflake(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<i64>().is_ok()
}

fn web_address(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

/// The activity with its application and pictures, which Discord names.
async fn pictured(api: &Api, activity: &CustomActivity, since: u64) -> Result<Value> {
    let mut value = plain(activity, since, chrono::Local::now());
    let given = activity.app_id.trim();
    let pictured = [&activity.large_image, &activity.small_image]
        .iter()
        .any(|image| !image.trim().is_empty());
    if !snowflake(given) && !pictured && value.get("buttons").is_none() {
        return Ok(value);
    }
    let app = if snowflake(given) {
        given
    } else {
        PICTURES_APP
    };
    value["application_id"] = json!(app);
    let large = picture_address(&activity.large_image);
    let small = picture_address(&activity.small_image);
    let images = [
        (
            "large_image",
            large.as_str(),
            "large_text",
            activity.large_text.trim(),
        ),
        (
            "small_image",
            small.as_str(),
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

/// `activity` as its card would show it, set at `since` (Unix
/// milliseconds), for Settings' preview: none without a name. A picture
/// named within the application is only Discord's to find, so it's left out.
pub fn preview(activity: &CustomActivity, since: u64) -> Option<crate::activity::Activity> {
    if activity.name.trim().is_empty() {
        return None;
    }
    let mut value = plain(activity, since, chrono::Local::now());
    let app = activity.app_id.trim();
    if snowflake(app) {
        value["application_id"] = json!(app);
        value["assets"] = json!({
            "large_image": Some(activity.large_image.trim()).filter(|image| snowflake(image)),
            "small_image": Some(activity.small_image.trim()).filter(|image| snowflake(image)),
        });
    }
    let mut shown = crate::activity::activities(&json!([value]))
        .first()?
        .clone();
    let address = |image: &str| {
        let image = picture_address(image);
        web_address(&image).then(|| Box::from(image))
    };
    if let Some(image) = address(&activity.large_image) {
        shown.large_image = Some(image);
    }
    if let Some(image) = address(&activity.small_image) {
        shown.small_image = Some(image);
    }
    Some(shown)
}

/// How long from `now` until just past the next midnight, at `now`'s place.
fn until_tomorrow(now: chrono::DateTime<chrono::Local>) -> std::time::Duration {
    // A second late, to wake on the new day.
    const PAST: std::time::Duration = std::time::Duration::from_secs(1);
    now.date_naive()
        .succ_opt()
        .and_then(|tomorrow| {
            tomorrow
                .and_time(chrono::NaiveTime::MIN)
                .and_local_timezone(chrono::Local)
                .earliest()
        })
        .and_then(|midnight| (midnight - now).to_std().ok())
        // A day without a midnight here: an hour, and look again.
        .map_or(std::time::Duration::from_secs(3600), |left| left + PAST)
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
            // An end before the start is tomorrow's, or, until it has
            // passed, the start was yesterday's.
            if let Some(mut end) = end {
                const DAY: u64 = 86_400_000;
                if let Some(start) = start.filter(|start| end <= *start) {
                    let now = u64::try_from(now.timestamp_millis()).unwrap_or_default();
                    if now < end {
                        times["start"] = json!(start.saturating_sub(DAY));
                    } else {
                        end += DAY;
                    }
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
    fn takes_a_pictures_link_without_an_application() {
        assert_eq!(
            picture_address(" https://imgur.com/AbC123 "),
            "https://i.imgur.com/AbC123.png"
        );
        let album = "https://imgur.com/a/AbC123";
        assert_eq!(picture_address(album), album);
        let activity = CustomActivity {
            name: "BACKCORD".into(),
            large_image: "https://i.imgur.com/AbC123.png".into(),
            ..Default::default()
        };
        let shown = preview(&activity, 0).expect("a card");
        assert_eq!(
            shown.large_image.as_deref(),
            Some("https://i.imgur.com/AbC123.png")
        );
    }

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

    #[test]
    fn times_of_day_are_set_again_just_past_midnight() {
        let late = chrono::Local
            .with_ymd_and_hms(2026, 11, 29, 23, 59, 0)
            .unwrap();
        assert_eq!(until_tomorrow(late), std::time::Duration::from_secs(60 + 1));
    }

    /// Made again at midnight, or set after it, a night's times jumped to
    /// the next night's.
    #[test]
    fn a_time_over_midnight_goes_on_past_it() {
        let now = chrono::Local
            .with_ymd_and_hms(2026, 11, 29, 0, 30, 0)
            .unwrap();
        let activity = CustomActivity {
            name: "Night".into(),
            times: 3,
            start: "22:00".into(),
            end: "02:00".into(),
            ..Default::default()
        };
        let times = plain(&activity, 0, now)["timestamps"].clone();
        let now = u64::try_from(now.timestamp_millis()).unwrap();
        assert!(times["start"].as_u64().unwrap() <= now);
        let end = times["end"].as_u64().unwrap();
        assert!(now < end && end - now <= 90 * 60_000);
    }

    #[test]
    fn a_number_too_large_is_no_id() {
        assert!(snowflake("1234567890123456789"));
        assert!(!snowflake("99999999999999999999"));
    }
}
