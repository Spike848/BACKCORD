//! The account's data, as Discord's Privacy & Safety settings (How Discord
//! Uses My Data) and its email settings read and change it: the data
//! harvest, a copy of everything Discord keeps (`GET` and `POST
//! /users/@me/harvest`), the consents to use data to improve Discord and to
//! personalize it (`GET` and `POST /users/@me/consent`) and the kinds of
//! email Discord sends (`GET` and `PATCH /users/@me/email-settings`). See
//! https://docs.discord.food/resources/user and
//! https://docs.discord.food/resources/user-settings.

use serde_json::Value;

use crate::message::iso_ms;

/// How long after a data request the next is refused: Discord's help
/// centre says one request every 30 days.
pub const COOLDOWN_MS: u64 = 30 * 24 * 3600 * 1000;

/// What a data request can ask for, as the request's `backends` name each:
/// Discord's own name for the kind of data, as its harvest lists them, and
/// what Discord's client calls it.
pub const BACKENDS: [(&str, &str); 5] = [
    ("messages", "Messages"),
    ("guilds", "Servers"),
    ("activities", "Activities"),
    ("analytics", "Your Activity"),
    ("zendesk", "Support Tickets"),
];

/// The kinds of email Discord's settings list, in its order: the category
/// as `categories` names it.
pub const EMAIL_CATEGORIES: [&str; 5] = [
    "communication",
    "social",
    "tips",
    "recommendations_and_events",
    "updates_and_announcements",
];

/// The account's latest data request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Harvest {
    /// `status`: 0 queued, 1 running, 2 failed, 3 completed, 4 cancelled.
    pub status: u8,
    /// `state`: DELIVERED, as against INCOMPLETE or CANCELLED.
    pub delivered: bool,
    /// The address Discord sends the data to.
    pub email: String,
    /// When it was asked for, in Unix milliseconds.
    pub created: Option<u64>,
    /// A Discord employee's account, which can't ask.
    pub staff: bool,
}

impl Harvest {
    /// Whether Discord is still preparing it.
    pub fn pending(&self) -> bool {
        self.status <= 1 && !self.delivered
    }

    /// When a new request is taken again, in Unix milliseconds, if this
    /// one still holds it off: a failed or cancelled request doesn't.
    pub fn again_at(&self) -> Option<u64> {
        (self.status != 2 && self.status != 4).then_some(self.created? + COOLDOWN_MS)
    }
}

/// The harvest in an answer; none for no harvest (Discord answers 204).
pub fn harvest(answer: &Value) -> Option<Harvest> {
    if !answer.is_object() {
        return None;
    }
    Some(Harvest {
        status: answer["status"].as_u64().map_or(0, |status| status as u8),
        delivered: answer["state"] == "DELIVERED",
        email: answer["email"].as_str().unwrap_or_default().to_owned(),
        created: answer["created_at"].as_str().and_then(iso_ms),
        staff: answer["harvest_metadata"]["user_is_staff"]
            .as_bool()
            .unwrap_or(false),
    })
}

/// The body of a request for `backends`, as chosen from [`BACKENDS`]:
/// none asks for all, which is what all of them chosen is; account
/// information goes with any.
pub fn harvest_body(backends: &[&str]) -> Value {
    let all = BACKENDS.iter().all(|(kind, _)| backends.contains(kind));
    if all || backends.is_empty() {
        return serde_json::json!({});
    }
    let mut kinds = vec!["users"];
    kinds.extend(backends.iter().copied().filter(|kind| *kind != "users"));
    serde_json::json!({"backends": kinds})
}

/// The consents to use the account's data, as `GET /users/@me/consent` says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Consents {
    /// To personalize Discord.
    pub personalization: bool,
    /// To improve Discord (`usage_statistics`).
    pub usage_statistics: bool,
}

pub fn consents(answer: &Value) -> Consents {
    let consented = |kind: &str| answer[kind]["consented"].as_bool().unwrap_or(false);
    Consents {
        personalization: consented("personalization"),
        usage_statistics: consented("usage_statistics"),
    }
}

/// The kinds of email the account takes, each on or off, as Discord says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmailSettings {
    pub initialized: bool,
    pub categories: Vec<(String, bool)>,
}

impl EmailSettings {
    /// Whether the category is on; off when Discord didn't say.
    pub fn on(&self, category: &str) -> bool {
        self.categories
            .iter()
            .any(|(name, on)| name == category && *on)
    }
}

pub fn email_settings(answer: &Value) -> EmailSettings {
    EmailSettings {
        initialized: answer["initialized"].as_bool().unwrap_or(false),
        categories: answer["categories"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, on)| Some((name.clone(), on.as_bool()?)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_harvest_and_when_the_next_is_taken() {
        let answer = json!({
            "harvest_id": "1", "state": "INCOMPLETE", "status": 1,
            "email": "a@example.org",
            "created_at": "2026-12-01T10:00:00.000000+00:00",
            "harvest_metadata": {"user_is_staff": false},
        });
        let harvest = harvest(&answer).unwrap();
        assert!(harvest.pending());
        assert_eq!(harvest.email, "a@example.org");
        let created = harvest.created.unwrap();
        assert_eq!(harvest.again_at(), Some(created + COOLDOWN_MS));
        let failed = Harvest {
            status: 2,
            ..harvest
        };
        assert_eq!(
            failed.again_at(),
            None,
            "a failed request holds nothing off"
        );
        assert!(super::harvest(&Value::Null).is_none(), "204: none yet");
    }

    #[test]
    fn asks_for_all_or_the_chosen_kinds() {
        let all: Vec<&str> = BACKENDS.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(harvest_body(&all), json!({}));
        assert_eq!(
            harvest_body(&["messages"]),
            json!({"backends": ["users", "messages"]})
        );
    }

    #[test]
    fn reads_consents_and_email_settings() {
        let answer = json!({
            "personalization": {"consented": true},
            "usage_statistics": {"consented": false},
        });
        assert_eq!(
            consents(&answer),
            Consents {
                personalization: true,
                usage_statistics: false
            }
        );
        let settings = email_settings(&json!({
            "initialized": true,
            "categories": {"tips": true, "social": false},
        }));
        assert!(settings.initialized && settings.on("tips"));
        assert!(!settings.on("social") && !settings.on("communication"));
    }
}
