//! The voice regions nearest this network, and where a voice server is.
//!
//! Discord's client asks its latency service which regions are near, nearest
//! first, and names them as it joins a call: a call it starts goes to a
//! server in one of them, when the channel's region is left automatic.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Discord's latency service: regions near the asking network, nearest
/// first, each with addresses to measure.
const LATENCY: &str = "https://latency.discord.media/rtc";

static NEAREST: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// The regions nearest, nearest first, once [`refresh`] has heard; none
/// before.
pub fn nearest() -> Vec<String> {
    NEAREST
        .read()
        .map(|regions| regions.clone())
        .unwrap_or_default()
}

/// Asks the latency service which regions are near, once a run; again at
/// the next call after it couldn't be asked.
pub fn refresh() {
    static ASKED: AtomicBool = AtomicBool::new(false);
    if ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    tokio::spawn(async {
        match ask().await {
            Ok(regions) if !regions.is_empty() => {
                tracing::info!(?regions, "the nearest voice regions");
                if let Ok(mut nearest) = NEAREST.write() {
                    *nearest = regions;
                }
            }
            Ok(_) => tracing::info!("the latency service named no voice region"),
            Err(error) => {
                tracing::info!(
                    error = format!("{error:#}"),
                    "could not ask which voice regions are near"
                );
                ASKED.store(false, Ordering::Relaxed);
            }
        }
    });
}

async fn ask() -> anyhow::Result<Vec<String>> {
    let client = crate::net::configure(reqwest::Client::builder().timeout(Duration::from_secs(5)))
        .build()?;
    let answer = client.get(LATENCY).send().await?.error_for_status()?;
    let body = crate::file_fetch::read(answer, crate::file_fetch::ANSWER).await?;
    let body: serde_json::Value = serde_json::from_slice(&body)?;
    Ok(regions(&body))
}

/// The regions a latency answer names, in its order.
fn regions(body: &serde_json::Value) -> Vec<String> {
    body.as_array()
        .into_iter()
        .flatten()
        .filter_map(|region| region["region"].as_str())
        .map(str::to_owned)
        .take(5)
        .collect()
}

/// Where a voice server named `endpoint` is: its short name, as
/// "c-mxp06-1a2b3c4d" from "c-mxp06-1a2b3c4d.discord.media:443", and the
/// city its airport code or region name stands for, when known.
pub fn place(endpoint: &str) -> (String, Option<&'static str>) {
    let host = endpoint
        .rsplit("://")
        .next()
        .unwrap_or(endpoint)
        .split([':', '/'])
        .find(|part| !part.is_empty())
        .unwrap_or(endpoint);
    let short = host.split('.').next().unwrap_or(host).to_owned();
    let lower = short.to_ascii_lowercase();
    // Servers named by an airport: "c-mxp06-…".
    let code = lower.strip_prefix("c-").and_then(|rest| rest.get(..3));
    let city = code
        .and_then(city_of_airport)
        // Servers named by their region: "milan1234…", "us-east5…".
        .or_else(|| {
            city_of_region(lower.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-'))
        });
    (short, city)
}

fn city_of_airport(code: &str) -> Option<&'static str> {
    Some(match code {
        "mxp" | "lin" => "Milan",
        "fco" => "Rome",
        "fra" => "Frankfurt",
        "ams" => "Amsterdam",
        "rtm" => "Rotterdam",
        "mrs" => "Marseille",
        "cdg" | "par" => "Paris",
        "bru" => "Brussels",
        "lhr" | "lon" => "London",
        "mad" => "Madrid",
        "lis" => "Lisbon",
        "zrh" => "Zurich",
        "vie" => "Vienna",
        "waw" => "Warsaw",
        "prg" => "Prague",
        "bud" => "Budapest",
        "otp" | "buh" => "Bucharest",
        "sof" => "Sofia",
        "ath" => "Athens",
        "ist" => "Istanbul",
        "arn" | "sto" => "Stockholm",
        "hel" => "Helsinki",
        "cph" => "Copenhagen",
        "osl" => "Oslo",
        "dub" => "Dublin",
        "svo" | "mow" => "Moscow",
        "iad" => "Washington",
        "ewr" | "jfk" => "New York",
        "atl" => "Atlanta",
        "mia" => "Miami",
        "ord" => "Chicago",
        "dfw" => "Dallas",
        "lax" => "Los Angeles",
        "sjc" => "San Jose",
        "sea" => "Seattle",
        "gru" => "São Paulo",
        "sin" => "Singapore",
        "hkg" => "Hong Kong",
        "nrt" | "hnd" | "tyo" => "Tokyo",
        "icn" => "Seoul",
        "syd" => "Sydney",
        "bom" => "Mumbai",
        "jnb" => "Johannesburg",
        "dxb" => "Dubai",
        _ => return None,
    })
}

fn city_of_region(region: &str) -> Option<&'static str> {
    Some(match region {
        "milan" => "Milan",
        "rotterdam" => "Rotterdam",
        "frankfurt" => "Frankfurt",
        "marseille" => "Marseille",
        "paris" => "Paris",
        "brussels" => "Brussels",
        "madrid" => "Madrid",
        "stockholm" => "Stockholm",
        "london" => "London",
        "bucharest" => "Bucharest",
        "russia" => "Moscow",
        "india" => "Mumbai",
        "japan" => "Tokyo",
        "singapore" => "Singapore",
        "hongkong" => "Hong Kong",
        "sydney" => "Sydney",
        "southafrica" => "Johannesburg",
        "brazil" => "São Paulo",
        "south-korea" => "Seoul",
        "us-east" => "New York",
        "us-central" => "Chicago",
        "us-south" => "Dallas",
        "us-west" => "Los Angeles",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_servers_name_says_its_city() {
        assert_eq!(
            place("c-mxp06-1a2b3c4d.discord.media:443"),
            ("c-mxp06-1a2b3c4d".into(), Some("Milan"))
        );
        assert_eq!(
            place("c-fra04-aa.discord.media"),
            ("c-fra04-aa".into(), Some("Frankfurt"))
        );
        assert_eq!(
            place("rotterdam1234.discord.media:443"),
            ("rotterdam1234".into(), Some("Rotterdam"))
        );
        assert_eq!(
            place("wss://us-east5.discord.media"),
            ("us-east5".into(), Some("New York"))
        );
        assert_eq!(
            place("c-zzz01-aa.discord.media"),
            ("c-zzz01-aa".into(), None)
        );
    }

    #[test]
    fn the_latency_answer_names_regions_nearest_first() {
        let body = json!([{"region": "milan", "ips": []}, {"region": "frankfurt", "ips": []}, {"ips": []}]);
        assert_eq!(regions(&body), ["milan", "frankfurt"]);
        assert!(regions(&json!({})).is_empty());
    }
}
