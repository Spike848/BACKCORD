//! New Server Settings: the notification settings chosen here go to each
//! server this account joins, as soon as Discord's GUILD_CREATE for it
//! comes, with `PATCH /users/@me/guilds/{guild}/settings`. Only a server
//! the session didn't know, joined moments ago and not this account's own,
//! counts: those READY lists, one back from an outage and one this account
//! made keep their settings.

use std::sync::Mutex;

use serde_json::{Map, Value};

use crate::notifications::Change;

/// What to set in a server this account joins; all off sets nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct NewServerSettings {
    /// Mute Server, until unmuted.
    pub mute: bool,
    /// Suppress @everyone and @here.
    pub suppress_everyone: bool,
    /// Suppress All Role @mentions.
    pub suppress_roles: bool,
    /// Mute New Events.
    pub mute_events: bool,
    /// Mobile Push Notifications turned off.
    pub no_mobile_push: bool,
}

impl NewServerSettings {
    const OFF: Self = Self {
        mute: false,
        suppress_everyone: false,
        suppress_roles: false,
        mute_events: false,
        no_mobile_push: false,
    };

    /// The body of `PATCH /users/@me/guilds/{guild}/settings` that sets
    /// them, as Discord's Notification Settings sends each; none while
    /// nothing is chosen.
    pub fn body(self) -> Option<Value> {
        let changes = [
            (
                self.mute,
                Change::Mute {
                    muted: true,
                    seconds: None,
                },
            ),
            (self.suppress_everyone, Change::SuppressEveryone(true)),
            (self.suppress_roles, Change::SuppressRoles(true)),
            (self.mute_events, Change::MuteEvents(true)),
            (self.no_mobile_push, Change::MobilePush(false)),
        ];
        let mut fields = Map::new();
        for (_, change) in changes.into_iter().filter(|(on, _)| *on) {
            if let Some(Value::Object(more)) = change.body(None) {
                fields.extend(more);
            }
        }
        (!fields.is_empty()).then_some(Value::Object(fields))
    }
}

static CHOSEN: Mutex<NewServerSettings> = Mutex::new(NewServerSettings::OFF);

/// A server whose `joined_at` is older than this when its GUILD_CREATE
/// comes wasn't just joined, in ms.
const JUST_JOINED_MS: u64 = 10 * 60 * 1000;

/// Chooses what to set in each server this account joins from now on.
pub fn set_new_server_settings(chosen: NewServerSettings) {
    *CHOSEN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = chosen;
}

/// The body to send for a GUILD_CREATE's server, `data`, at `now` in Unix
/// ms: `known` is whether the session already had it, `me` this
/// account's id. None for a server not just joined, or with nothing chosen.
pub(super) fn body_for(data: &Value, known: bool, me: &str, now: u64) -> Option<Value> {
    if known || data["unavailable"].as_bool() == Some(true) {
        return None;
    }
    let owner = data["owner_id"]
        .as_str()
        .or_else(|| data["properties"]["owner_id"].as_str());
    if owner == Some(me) {
        return None;
    }
    let joined = data["joined_at"]
        .as_str()
        .and_then(crate::message::iso_ms)?;
    if now.saturating_sub(joined) > JUST_JOINED_MS {
        return None;
    }
    CHOSEN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .body()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn sends_only_what_is_chosen_as_discords_client_does() {
        assert_eq!(NewServerSettings::default().body(), None);
        let all = NewServerSettings {
            mute: true,
            suppress_everyone: true,
            suppress_roles: true,
            mute_events: true,
            no_mobile_push: true,
        };
        assert_eq!(
            all.body().unwrap(),
            json!({
                "muted": true,
                "mute_config": {"selected_time_window": -1, "end_time": null},
                "suppress_everyone": true,
                "suppress_roles": true,
                "mute_scheduled_events": true,
                "mobile_push": false,
            })
        );
        let some = NewServerSettings {
            suppress_roles: true,
            ..Default::default()
        };
        assert_eq!(some.body().unwrap(), json!({"suppress_roles": true}));
    }

    #[test]
    fn only_a_server_just_joined_counts() {
        set_new_server_settings(NewServerSettings {
            suppress_everyone: true,
            ..Default::default()
        });
        let now = crate::message::iso_ms("2026-12-03T12:00:00Z").unwrap();
        let joined = |at: &str, owner: &str| json!({"id": "10", "joined_at": at, "properties": {"owner_id": owner}});
        let fresh = joined("2026-12-03T11:59:00.000000+00:00", "99");
        assert_eq!(
            body_for(&fresh, false, "1", now),
            Some(json!({"suppress_everyone": true}))
        );
        // Already known: READY's, or back from an outage.
        assert_eq!(body_for(&fresh, true, "1", now), None);
        assert_eq!(
            body_for(&json!({"id": "10", "unavailable": true}), false, "1", now),
            None
        );
        // Joined long ago, or with no time to tell.
        let old = joined("2025-01-01T09:00:00.000000+00:00", "99");
        assert_eq!(body_for(&old, false, "1", now), None);
        assert_eq!(body_for(&json!({"id": "10"}), false, "1", now), None);
        // This account's own, just made.
        let made = joined("2026-12-03T11:59:00.000000+00:00", "1");
        assert_eq!(body_for(&made, false, "1", now), None);
        set_new_server_settings(NewServerSettings::default());
        assert_eq!(body_for(&fresh, false, "1", now), None);
    }
}
