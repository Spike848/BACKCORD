//! Member Export's Include profiles: each exported member's profile asked
//! of Discord, one after another, through the account's API (which waits
//! out Discord's rate limits), for their bio and badges, and the servers
//! and friends they share with this account that the same answer gives;
//! with how far it got, and Stop. Backy Scanner's Export and analyse runs
//! the same export.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::Value;

use crate::activity_host::{api, on_runtime};

/// A member's bio and badges, by the badges' descriptions; and what they
/// share with this account, as the same answer says: the servers, by id,
/// and the friends, by id and name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub bio: String,
    pub badges: Vec<String>,
    pub mutual_servers: Vec<String>,
    pub mutual_friends: Vec<(String, String)>,
}

static STOP: AtomicBool = AtomicBool::new(false);
/// How many are done, of how many, while it runs.
static PROGRESS: Mutex<Option<(usize, usize)>> = Mutex::new(None);

/// How many profiles are done, of how many, while they're asked for.
pub fn progress() -> Option<(usize, usize)> {
    *PROGRESS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Stops asking: the members done so far keep their profiles.
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

/// A profile as `GET /users/{id}/profile` answers it.
pub fn read(profile: &Value) -> Profile {
    let bio = profile["user_profile"]["bio"]
        .as_str()
        .or_else(|| profile["user"]["bio"].as_str())
        .unwrap_or_default()
        .to_owned();
    let badges = profile["badges"]
        .as_array()
        .map(|badges| {
            badges
                .iter()
                .filter_map(|badge| {
                    badge["description"]
                        .as_str()
                        .or_else(|| badge["id"].as_str())
                })
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let list = |key: &str| profile[key].as_array().cloned().unwrap_or_default();
    let mutual_servers = list("mutual_guilds")
        .iter()
        .filter_map(|guild| guild["id"].as_str())
        .map(str::to_owned)
        .collect();
    let mutual_friends = list("mutual_friends")
        .iter()
        .filter_map(|friend| {
            let id = friend["id"].as_str()?;
            let name = friend["global_name"]
                .as_str()
                .or_else(|| friend["username"].as_str())
                .unwrap_or(id);
            Some((id.to_owned(), name.to_owned()))
        })
        .collect();
    Profile {
        bio,
        badges,
        mutual_servers,
        mutual_friends,
    }
}

/// The profiles of `users`, in `guild` when there's one, until done or
/// stopped; those Discord refused are left out.
pub async fn fetch(users: Vec<String>, guild: Option<String>) -> HashMap<String, Profile> {
    STOP.store(false, Ordering::Relaxed);
    *PROGRESS.lock().unwrap_or_else(|p| p.into_inner()) = Some((0, users.len()));
    let fetched = on_runtime(async move {
        let api = api()?;
        let mut profiles = HashMap::new();
        for (done, user) in users.iter().enumerate() {
            if STOP.load(Ordering::Relaxed) {
                break;
            }
            match api.profile(user, guild.as_deref()).await {
                Ok(profile) => {
                    profiles.insert(user.clone(), read(&profile));
                }
                Err(error) => tracing::debug!(%error, user, "a member's profile didn't come"),
            }
            *PROGRESS.lock().unwrap_or_else(|p| p.into_inner()) = Some((done + 1, users.len()));
        }
        Ok(profiles)
    })
    .await;
    *PROGRESS.lock().unwrap_or_else(|p| p.into_inner()) = None;
    fetched.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn leaving_the_account_stops_asking() {
        STOP.store(false, Ordering::Relaxed);
        let mut app = crate::application::Application::default();
        app.apply(crate::chat::Event::LoggedOut);
        assert!(STOP.load(Ordering::Relaxed));
    }

    #[test]
    fn reads_the_bio_and_the_badges() {
        let profile = json!({
            "user": { "bio": "old" },
            "user_profile": { "bio": "hello" },
            "badges": [
                { "id": "hypesquad_house_1", "description": "HypeSquad Bravery" },
                { "id": "premium" }
            ],
            "mutual_guilds": [{ "id": "10", "nick": null }, { "id": "20" }],
            "mutual_friends": [
                { "id": "5", "username": "eve", "global_name": "Eve" },
                { "id": "6", "username": "gus" }
            ]
        });
        assert_eq!(
            read(&profile),
            Profile {
                bio: "hello".into(),
                badges: vec!["HypeSquad Bravery".into(), "premium".into()],
                mutual_servers: vec!["10".into(), "20".into()],
                mutual_friends: vec![("5".into(), "Eve".into()), ("6".into(), "gus".into())],
            }
        );
        assert_eq!(read(&json!({})), Profile::default());
    }
}
