//! The account's standing, as Discord's Account Status settings show it
//! from `GET /safety-hub/@me`: how much Discord trusts the account, and the
//! violations it found, the account's own and those of servers it owns or
//! is in, each with what Discord did and whether a review can be asked for
//! (`PUT /safety-hub/request-review/{id}`). See
//! https://docs.discord.food/resources/safety-hub.

use serde_json::Value;

/// The account's standing and its violations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SafetyHub {
    /// `account_standing.state`: 100 all good, 200 limited, 300 very
    /// limited, 400 at risk, 500 suspended.
    pub state: u16,
    pub violations: Vec<Violation>,
}

/// A violation Discord found: a classification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub id: String,
    /// What rule it broke, as Discord words it.
    pub description: String,
    /// The server that broke it, for a server's.
    pub server: Option<String>,
    /// Discord's page explaining the rule.
    pub explainer: Option<String>,
    /// What Discord did, as it words each.
    pub actions: Vec<String>,
    /// When it stops counting, as Discord's ISO 8601 timestamp; none for
    /// never.
    pub expires: Option<String>,
    pub appeal: Appeal,
}

/// Whether, and how, a review of a violation can be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appeal {
    /// In the app, with `PUT /safety-hub/request-review/{id}`.
    InApp,
    /// On Discord's web form.
    Web,
    /// By confirming the account's age.
    AgeCheck,
    /// Asked for, and waiting.
    Pending,
    /// Reviewed: kept, or removed.
    Upheld,
    Removed,
    /// Not any more, or never for this kind.
    No,
}

/// The standing in `GET /safety-hub/@me`'s answer.
pub fn safety_hub(answer: &Value) -> SafetyHub {
    let eligible = answer["is_appeal_eligible"].as_bool().unwrap_or(false);
    let violations = ["classifications", "guild_classifications"]
        .into_iter()
        .flat_map(|key| answer[key].as_array().into_iter().flatten())
        .filter_map(|found| violation(found, eligible))
        .collect();
    SafetyHub {
        state: answer["account_standing"]["state"]
            .as_u64()
            .and_then(|state| u16::try_from(state).ok())
            .unwrap_or(100),
        violations,
    }
}

fn violation(found: &Value, eligible: bool) -> Option<Violation> {
    let text = |value: &Value| {
        value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let appeal = match found["appeal_status"]["status"].as_u64() {
        Some(1) => Appeal::Pending,
        Some(2) => Appeal::Upheld,
        Some(3) => Appeal::Removed,
        _ if !eligible
            || found["is_spam"].as_bool() == Some(true)
            || found["is_coppa"].as_bool() == Some(true) =>
        {
            Appeal::No
        }
        _ => match found["appeal_ingestion_type"].as_u64() {
            Some(0) => Appeal::Web,
            Some(1) => Appeal::AgeCheck,
            _ => Appeal::InApp,
        },
    };
    Some(Violation {
        id: text(&found["id"])?,
        description: text(&found["description"]).unwrap_or_default(),
        server: text(&found["guild_metadata"]["name"]),
        explainer: text(&found["explainer_link"]),
        actions: found["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|action| action["descriptions"].as_array().into_iter().flatten())
            .filter_map(text)
            .collect(),
        expires: text(&found["max_expiration_time"]),
        appeal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_standing_and_each_violation() {
        let answer = json!({
            "account_standing": {"state": 200},
            "is_appeal_eligible": true,
            "classifications": [
                {"id": "1", "description": "Spam", "is_spam": true,
                 "actions": [{"id": "9", "action_type": 4, "descriptions": ["A warning"]}],
                 "max_expiration_time": "2027-01-01T00:00:00+00:00"},
                {"id": "2", "description": "Harassment", "appeal_ingestion_type": 2},
                {"id": "3", "description": "Hate", "appeal_status": {"status": 1}},
            ],
            "guild_classifications": [
                {"id": "4", "description": "Doxxing", "appeal_ingestion_type": 0,
                 "guild_metadata": {"name": "Server", "member_type": 1}},
            ],
        });
        let hub = safety_hub(&answer);
        assert_eq!(hub.state, 200);
        let appeals: Vec<Appeal> = hub.violations.iter().map(|v| v.appeal).collect();
        assert_eq!(
            appeals,
            [Appeal::No, Appeal::InApp, Appeal::Pending, Appeal::Web]
        );
        assert_eq!(hub.violations[0].actions, ["A warning"]);
        assert_eq!(hub.violations[3].server.as_deref(), Some("Server"));
        assert_eq!(safety_hub(&json!({})).state, 100, "all good when unsaid");
    }
}
