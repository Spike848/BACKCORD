//! A server's boosts, as Discord's Server Boosts page shows them: each one
//! given, those that ended included (`GET
//! /guilds/{id}/premium/subscriptions?include_ended=true`), and what they're
//! spent on (`GET /guilds/{id}/powerups`, entitlements whose `sku` may say
//! its price in `powerup_metadata`). See
//! https://docs.discord.food/resources/guild.

use serde_json::Value;

use crate::message::{iso_ms, snowflake_ms};

/// A boost given to a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Boost {
    pub user: String,
    /// The giver's name outside the server, when Discord sends it.
    pub name: Option<String>,
    /// When it was given, in Unix milliseconds.
    pub at: u64,
    pub ended: bool,
    /// When it ended or will, in Unix milliseconds, when Discord says.
    pub ends: Option<u64>,
}

/// What a server's boosts are: those given, its level and features, and
/// how many are spent, when that's known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildBoosts {
    pub given: Vec<Boost>,
    pub features: Vec<String>,
    pub spent: Option<u32>,
    /// Why those who gave them didn't come, when the rest did.
    pub refused: Option<String>,
    /// The power-ups Discord gives an end for.
    pub ending: Vec<PowerUp>,
}

/// A power-up a server's boosts are spent on, which lasts until `ends`, in
/// Unix milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowerUp {
    pub id: String,
    /// What it is, when Discord sends its SKU's name.
    pub name: Option<String>,
    pub ends: u64,
}

/// The power-ups in `GET /guilds/{id}/powerups`'s answer with an end, the
/// entitlement's `ends_at`.
pub fn ending(answer: &Value) -> Vec<PowerUp> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter(|found| found["deleted"].as_bool() != Some(true))
        .filter_map(|found| {
            Some(PowerUp {
                id: found["id"].as_str()?.to_owned(),
                name: found["sku"]["name"]
                    .as_str()
                    .filter(|name| !name.trim().is_empty())
                    .map(str::to_owned),
                ends: found["ends_at"].as_str().and_then(iso_ms)?,
            })
        })
        .collect()
}

/// The boosts in `GET /guilds/{id}/premium/subscriptions`'s answer.
pub fn boosts(answer: &Value) -> Vec<Boost> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|found| {
            let user = &found["user"];
            Some(Boost {
                user: found["user_id"]
                    .as_str()
                    .or(user["id"].as_str())?
                    .to_owned(),
                name: user["global_name"]
                    .as_str()
                    .or(user["username"].as_str())
                    .map(str::to_owned),
                at: snowflake_ms(found["id"].as_str()?),
                ended: found["ended"].as_bool() == Some(true),
                ends: found["ends_at"].as_str().and_then(iso_ms),
            })
        })
        .collect()
}

/// What the boosts in `GET /guilds/{id}/powerups`'s answer are spent on
/// costs, in boosts; none when one of them doesn't say its price.
pub fn spent(answer: &Value) -> Option<u32> {
    answer
        .as_array()?
        .iter()
        .filter(|found| found["deleted"].as_bool() != Some(true))
        .map(|found| {
            let price = found["sku"]["powerup_metadata"]["boost_price"].as_u64()?;
            u32::try_from(price).ok()
        })
        .try_fold(0_u32, |all, price| Some(all.saturating_add(price?)))
}

/// What a server at boost level `tier` with `features` has spent, from the
/// prices Discord's page gives: 2, 5 and 7 for the levels, 3 for a Server
/// Tag and for Enhanced Role Styles. None with a perk whose price varies.
pub fn spent_on(tier: u8, features: &[String]) -> Option<u32> {
    let has = |wanted: &str| features.iter().any(|feature| feature == wanted);
    if has("GAME_SERVERS")
        || features
            .iter()
            .any(|feature| feature.starts_with("GUILD_TAGS_BADGE_PACK_"))
    {
        return None;
    }
    let levels: u32 = [2, 5, 7].into_iter().take(usize::from(tier)).sum();
    Some(levels + 3 * u32::from(has("GUILD_TAGS")) + 3 * u32::from(has("ENHANCED_ROLE_COLORS")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_who_gave_each_boost_and_when_it_ends() {
        let found = boosts(&json!([
            {"id": "1315132642890350602", "guild_id": "10", "user_id": "7", "ended": false,
             "pause_ends_at": null, "user": {"id": "7", "username": "ann", "global_name": "Ann"}},
            {"id": "1315132642890350603", "guild_id": "10", "user_id": "8", "ended": true,
             "ends_at": "2026-12-10T10:00:00+00:00"},
            {"guild_id": "10"},
        ]));
        assert_eq!(found.len(), 2, "one without an id left out");
        assert_eq!(found[0].name.as_deref(), Some("Ann"));
        assert!(found[0].at > 1_700_000_000_000 && !found[0].ended);
        assert!(found[1].ended && found[1].name.is_none());
        assert_eq!(found[1].ends, iso_ms("2026-12-10T10:00:00+00:00"));
    }

    #[test]
    fn a_power_up_ends_only_when_discord_says_so() {
        let found = ending(&json!([
            {"id": "1", "ends_at": null, "sku": {"name": "Server Tag"}},
            {"id": "2", "ends_at": "2027-01-10T10:00:00+00:00", "sku": {"name": "Server Tag"}},
            {"id": "3", "ends_at": "2027-01-10T10:00:00+00:00", "deleted": true},
            {"id": "4", "ends_at": "2027-01-11T10:00:00+00:00"},
        ]));
        let ids: Vec<&str> = found.iter().map(|one| one.id.as_str()).collect();
        assert_eq!(ids, ["2", "4"]);
        assert_eq!(found[0].name.as_deref(), Some("Server Tag"));
        assert_eq!(Some(found[0].ends), iso_ms("2027-01-10T10:00:00+00:00"));
        assert!(found[1].name.is_none());
        assert!(ending(&Value::Null).is_empty());
    }

    #[test]
    fn adds_up_what_the_boosts_are_spent_on() {
        let perk =
            |price: Value| json!({"id": "1", "sku": {"powerup_metadata": {"boost_price": price}}});
        assert_eq!(spent(&json!([perk(json!(2)), perk(json!(5))])), Some(7));
        assert_eq!(spent(&json!([])), Some(0));
        assert_eq!(
            spent(&json!([perk(json!(2)), {"id": "2", "sku_id": "9"}])),
            None
        );
        assert_eq!(spent(&json!({"message": "no"})), None);
        let features = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert_eq!(
            spent_on(3, &features(&["GUILD_TAGS", "ENHANCED_ROLE_COLORS"])),
            Some(20)
        );
        assert_eq!(spent_on(1, &[]), Some(2));
        assert_eq!(spent_on(1, &features(&["GAME_SERVERS"])), None);
    }
}
