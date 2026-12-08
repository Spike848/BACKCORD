//! Member Export's Include profiles: each exported member's profile asked
//! of Discord, one after another, through the account's API (which waits
//! out Discord's rate limits), for their bio and badges; with how far it
//! got, and Stop.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::Value;

use crate::activity_host::{api, on_runtime};

/// A member's bio and badges, by the badges' descriptions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub bio: String,
    pub badges: Vec<String>,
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
    Profile { bio, badges }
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
    fn reads_the_bio_and_the_badges() {
        let profile = json!({
            "user": { "bio": "old" },
            "user_profile": { "bio": "hello" },
            "badges": [
                { "id": "hypesquad_house_1", "description": "HypeSquad Bravery" },
                { "id": "premium" }
            ]
        });
        assert_eq!(
            read(&profile),
            Profile {
                bio: "hello".into(),
                badges: vec!["HypeSquad Bravery".into(), "premium".into()],
            }
        );
        assert_eq!(read(&json!({})), Profile::default());
    }
}
