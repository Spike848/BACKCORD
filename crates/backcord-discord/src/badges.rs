//! This account's badges, as Discord's profile editor shows and arranges
//! them: `GET /users/@me/badges` lists every badge, those owned in the order
//! the profile shows them, each saying whether it's hidden; `PATCH
//! /users/@me/badges/settings` saves `{display_order, hidden_badges}`, each a
//! list of badge ids, and answers with both. `GET /users/{id}/badges` lists
//! someone else's the same way, as Discord's badge directory shows them:
//! each with when it was unlocked and, for one that levels up, its tiers.

use serde_json::{Value, json};

/// A badge, owned or one that can be earned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Badge {
    pub id: u32,
    pub name: String,
    pub description: String,
    /// What it says of this account, as "10 years, 3 months".
    pub info: String,
    /// The address of its picture, a PNG.
    pub icon: Option<String>,
    pub owned: bool,
    pub hidden: bool,
    /// Others can still earn it.
    pub earnable: bool,
    /// The address of its simple picture, which a profile's badge names too.
    pub simple_icon: Option<String>,
    /// The address of its large picture, an SVG: its tier's, when it has one.
    pub picture: Option<String>,
    /// When it was unlocked, in Unix milliseconds.
    pub obtained_ms: Option<u64>,
    /// The key of the tier reached, for a badge that levels up.
    pub current_tier: Option<String>,
    /// Its tiers, the first first; none for a badge that doesn't level up.
    pub tiers: Vec<Tier>,
}

/// One tier of a badge that levels up, such as Nitro's Bronze.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tier {
    pub key: String,
    pub name: String,
    /// The address of its picture.
    pub icon: Option<String>,
    /// What it takes, such as "1 month".
    pub milestone: String,
    pub owned: bool,
}

/// A text field, empty when it's missing.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// An address field, none when it's missing or empty.
fn url(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
}

/// A date Discord gives as ISO 8601 text or as Unix milliseconds.
fn when(value: &Value) -> Option<u64> {
    value
        .as_str()
        .and_then(crate::message::iso_ms)
        .or_else(|| value.as_u64())
}

/// The tiers of a badge that levels up, in Discord's order.
fn tiers(badge: &Value) -> Vec<Tier> {
    badge["tiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tier| {
            Some(Tier {
                key: tier["key"].as_str()?.to_owned(),
                name: text(&tier["name"]),
                icon: url(&tier["simple_icon_raster_url"])
                    .or_else(|| url(&tier["simple_icon_url"])),
                milestone: text(&tier["milestone_text"]),
                owned: tier["owned"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

/// The badges in an answer from `GET /users/@me/badges` or `GET
/// /users/{id}/badges`, in its order.
pub fn parse(answer: &Value) -> Option<Vec<Badge>> {
    Some(
        answer["badges"]
            .as_array()?
            .iter()
            .filter_map(|badge| {
                let current = badge["tiers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|tier| tier["key"].as_str() == badge["current_tier"].as_str());
                Some(Badge {
                    id: u32::try_from(badge["badge_id"].as_u64()?).ok()?,
                    name: text(&badge["name"]),
                    description: text(&badge["description"]),
                    info: text(&badge["info_label"]),
                    icon: url(&badge["simple_icon_raster_url"]),
                    owned: badge["owned"].as_bool().unwrap_or(false),
                    hidden: badge["hidden"].as_bool().unwrap_or(false),
                    earnable: badge["is_earnable"].as_bool().unwrap_or(false),
                    simple_icon: url(&badge["simple_icon_url"]),
                    picture: current
                        .and_then(|tier| url(&tier["complex_icon_static_url"]))
                        .or_else(|| url(&badge["complex_icon_static_url"])),
                    obtained_ms: when(&badge["obtained_at"]),
                    current_tier: badge["current_tier"].as_str().map(str::to_owned),
                    tiers: tiers(badge),
                })
            })
            .collect(),
    )
}

/// The body that shows the badges owned in `order`, with `hidden` hidden.
pub fn settings(order: &[u32], hidden: &[u32]) -> Value {
    json!({"display_order": order, "hidden_badges": hidden})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_badges_in_their_order() {
        let answer = json!({"badges": [
            {"badge_id": 22, "name": "Discord Staff", "is_earnable": false, "owned": false, "hidden": false},
            {"badge_id": 1, "name": "Nitro", "description": "Stay subscribed",
             "info_label": "Subscriber since 3/22/25",
             "simple_icon_raster_url": "https://cdn.discordapp.com/assets/content/n.png",
             "is_earnable": true, "owned": true, "hidden": false},
            {"badge_id": 18, "name": "Account Age", "owned": true, "hidden": true, "is_earnable": true},
        ]});
        let badges = parse(&answer).unwrap();
        assert_eq!(
            badges.iter().map(|badge| badge.id).collect::<Vec<_>>(),
            [22, 1, 18]
        );
        assert_eq!(badges[1].info, "Subscriber since 3/22/25");
        assert_eq!(
            badges[1].icon.as_deref(),
            Some("https://cdn.discordapp.com/assets/content/n.png")
        );
        assert!(badges[2].hidden && badges[2].owned);
        assert!(!badges[0].owned);
    }

    #[test]
    fn reads_when_a_badge_was_unlocked_and_its_tiers() {
        let answer = json!({"badges": [{
            "badge_id": 1, "name": "Nitro", "owned": true,
            "description": "Subscribe to Nitro to unlock this badge.",
            "info_label": "Subscriber since 11/19/26",
            "obtained_at": "2026-11-19T10:00:00+00:00",
            "simple_icon_url": "https://cdn.discordapp.com/assets/content/s.svg",
            "complex_icon_static_url": "https://cdn.discordapp.com/assets/content/big.svg",
            "current_tier": "starter",
            "tiers": [
                {"key": "starter", "name": "Starter", "owned": true,
                 "simple_icon_raster_url": "https://cdn.discordapp.com/assets/content/starter.png",
                 "complex_icon_static_url": "https://cdn.discordapp.com/assets/content/starter.svg"},
                {"key": "bronze", "name": "Bronze", "owned": false, "milestone_text": "1 month",
                 "simple_icon_url": "https://cdn.discordapp.com/assets/content/bronze.svg"},
            ],
        }, {"badge_id": 7, "name": "Early Supporter", "owned": true, "obtained_at": 1_600_000_000_000_u64}]});
        let badges = parse(&answer).unwrap();
        let nitro = &badges[0];
        assert_eq!(nitro.obtained_ms, Some(1_795_082_400_000));
        assert_eq!(
            nitro.picture.as_deref(),
            Some("https://cdn.discordapp.com/assets/content/starter.svg"),
            "the tier reached's"
        );
        assert_eq!(nitro.current_tier.as_deref(), Some("starter"));
        assert_eq!(
            nitro.simple_icon.as_deref(),
            Some("https://cdn.discordapp.com/assets/content/s.svg")
        );
        assert_eq!(nitro.tiers.len(), 2);
        assert!(nitro.tiers[0].owned && !nitro.tiers[1].owned);
        assert_eq!(nitro.tiers[1].milestone, "1 month");
        assert_eq!(
            nitro.tiers[1].icon.as_deref(),
            Some("https://cdn.discordapp.com/assets/content/bronze.svg")
        );
        assert_eq!(badges[1].obtained_ms, Some(1_600_000_000_000));
        assert!(badges[1].tiers.is_empty() && badges[1].picture.is_none());
    }

    #[test]
    fn saves_the_order_and_the_hidden_ones() {
        assert_eq!(
            settings(&[1, 18, 12], &[1, 12]),
            json!({"display_order": [1, 18, 12], "hidden_badges": [1, 12]})
        );
    }
}
