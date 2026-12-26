//! Identity on Discord (see `crate::identity`): a random identity made and
//! put on this account's main profile, and its username changed too when
//! the password came with it.

use std::sync::Arc;

use backcord_discord::{file_fetch, service::Discord};

use super::*;
use crate::chat::{PickedPicture, ProfileChange};
use crate::identity::{IdentityAnswer, IdentityAsk, IdentityDone};

/// The most usernames checked for a free one: the identity's and those like
/// it, then other random ones. Discord's own limit on checking them usually
/// ends it first: its "slow down" stops the search, said in a note.
const TRIES: usize = 200;

/// The Pinterest search the avatars come from.
const PFP_SEARCH: &str = "dox pfp";
/// Pictures tried before falling back to the one drawn here.
const PFP_TRIES: usize = 3;
/// The most read of one, far more than its 736 pixel copy takes.
const PFP_LARGEST: usize = 32 * 1024 * 1024;
/// The avatar's side, in pixels.
const PFP_SIDE: u32 = 512;
/// Pinterest answers its search to a browser.
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// The pictures the search found, asked once a run and each used once.
static FOUND: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The pictures Pinterest's search finds, their 736 pixel copies.
async fn pinterest_search(client: &reqwest::Client) -> anyhow::Result<Vec<String>> {
    let data = serde_json::json!({
        "options": { "query": PFP_SEARCH, "scope": "pins", "page_size": 50 },
        "context": {},
    });
    let source = format!("/search/pins/?q={}", PFP_SEARCH.replace(' ', "%20"));
    let url = reqwest::Url::parse_with_params(
        "https://www.pinterest.com/resource/BaseSearchResource/get/",
        [("source_url", source.as_str()), ("data", &data.to_string())],
    )?;
    let answer = client
        .get(url)
        .header("Accept", "application/json")
        .header("X-Requested-With", "XMLHttpRequest")
        .header("X-Pinterest-PWS-Handler", "www/search/[scope].js")
        .send()
        .await?
        .error_for_status()?;
    let answer = file_fetch::read(answer, file_fetch::ANSWER).await?;
    let answer: serde_json::Value = serde_json::from_slice(&answer)?;
    let data = &answer["resource_response"]["data"];
    let results = data["results"].as_array().or_else(|| data.as_array());
    let found: Vec<String> = results
        .into_iter()
        .flatten()
        .filter_map(|pin| {
            let images = &pin["images"];
            images["736x"]["url"]
                .as_str()
                .or_else(|| images["orig"]["url"].as_str())
                .map(str::to_owned)
        })
        .collect();
    anyhow::ensure!(!found.is_empty(), "Pinterest found no pictures");
    Ok(found)
}

/// A picture from the search, cropped square to a PNG.
async fn pinterest_avatar() -> anyhow::Result<Vec<u8>> {
    use rand::seq::SliceRandom;
    let client = backcord_discord::net::https_client()
        .user_agent(BROWSER)
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let kept = FOUND.lock().map(|found| found.clone()).unwrap_or_default();
    let mut urls = if kept.is_empty() {
        pinterest_search(&client).await?
    } else {
        kept
    };
    urls.shuffle(&mut rand::rng());
    let mut last = anyhow::anyhow!("Pinterest found no pictures");
    for _ in 0..PFP_TRIES {
        let Some(url) = urls.pop() else { break };
        let picture = async {
            let answer = client.get(&url).send().await?.error_for_status()?;
            let bytes = file_fetch::read(answer, PFP_LARGEST).await?;
            // Decoding and resizing are slow work, kept off the async workers.
            tokio::task::spawn_blocking(move || {
                let square = image::load_from_memory(&bytes)?.resize_to_fill(
                    PFP_SIDE,
                    PFP_SIDE,
                    image::imageops::FilterType::Lanczos3,
                );
                let mut png = std::io::Cursor::new(Vec::new());
                square.write_to(&mut png, image::ImageFormat::Png)?;
                anyhow::Ok(png.into_inner())
            })
            .await?
        }
        .await;
        match picture {
            Ok(png) => {
                if let Ok(mut found) = FOUND.lock() {
                    *found = urls;
                }
                return Ok(png);
            }
            Err(error) => last = error,
        }
    }
    if let Ok(mut found) = FOUND.lock() {
        *found = urls;
    }
    Err(last)
}

pub(super) fn command(ask: IdentityAsk, discord: &Discord, events: &UnboundedSender<Event>) {
    let (discord, sent) = (discord.clone(), events.clone());
    let IdentityAsk::Randomize { password } = ask;
    tokio::spawn(async move {
        let mut identity = crate::identity::random(&mut rand::rng());
        let mut done = IdentityDone {
            display_name: identity.display_name.clone(),
            ..IdentityDone::default()
        };
        // The avatar from Pinterest's search; the one drawn here without.
        match pinterest_avatar().await {
            Ok(png) => identity.avatar = png,
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "Identity took the avatar drawn here: no picture from Pinterest"
                );
                done.notes
                    .push("Pinterest didn't answer: the avatar is one drawn here.".to_owned());
            }
        }
        if let Some(password) = password.filter(|password| !password.is_empty()) {
            let mut free = None;
            // Checking failed, which a note already says.
            let mut check_failed = false;
            let names =
                crate::identity::username_candidates(&mut rand::rng(), &identity.username, TRIES);
            for name in names {
                match discord.username_taken(&name).await {
                    Ok(false) => {
                        free = Some(name);
                        break;
                    }
                    Ok(true) => {}
                    Err(error) => {
                        let why = in_words(&error);
                        done.notes.push(format!("Couldn't check usernames: {why}"));
                        check_failed = true;
                        break;
                    }
                }
            }
            match free {
                Some(name) => match discord
                    .stepping_up(|| discord.change_username(&name, &password))
                    .await
                {
                    Ok(()) => done.username = Some(name),
                    Err(error) => {
                        let why = in_words(&error);
                        done.notes
                            .push(format!("The username didn't change: {why}"));
                    }
                },
                None if !check_failed => {
                    done.notes
                        .push("No free username like it was found; the username stays.".to_owned());
                }
                None => {}
            }
        }
        let change = ProfileChange {
            name: Some(identity.display_name),
            bio: Some(identity.bio),
            pronouns: Some(identity.pronouns),
            accent: Some(Some(identity.accent)),
            avatar: Some(Some(PickedPicture {
                mime: "image/png",
                data: Arc::from(identity.avatar),
                preview: Arc::default(),
                studio: None,
            })),
            ..ProfileChange::default()
        };
        let (user, profile) = super::own_profile::main_bodies(&change);
        let saved = discord.save_main_profile(&user, &profile, None).await;
        let result = match saved {
            Ok(_) => Ok(done),
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "Identity couldn't change the profile"
                );
                Err(match &done.username {
                    Some(name) => format!(
                        "Your username is now {name}, but the profile didn't change: {error}"
                    ),
                    None => format!("The profile didn't change: {error}"),
                })
            }
        };
        let _ = sent.send(Event::Identity(IdentityAnswer::Done(result)));
    });
}
