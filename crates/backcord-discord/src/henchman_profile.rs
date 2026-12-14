//! A henchman's profile (Summon Henchmen), read and changed with its own
//! saved login: its display name, its nickname in the server of the call,
//! its bio, pronouns, avatar and the server tag it wears.

use anyhow::{Context, Result};
use base64::Engine;
use serde_json::{Map, Value, json};

use crate::api::Api;

/// A henchman's profile as it is, or as it's to be.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub display_name: String,
    /// Its nickname in the server, if read in one.
    pub nick: Option<String>,
    pub bio: String,
    pub pronouns: String,
    /// The server whose tag it wears, by id, if it wears one.
    pub tag: Option<String>,
    /// The tags it may wear: each server's id and tag.
    pub tags: Vec<(String, String)>,
}

/// What changes: the profile written, and a new avatar if one was picked
/// (its MIME type and bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    pub profile: Profile,
    pub avatar: Option<(String, Vec<u8>)>,
    /// The profile as it was read, if it was: only the parts that differ
    /// from it are sent, so one never shown right isn't written over.
    pub before: Option<Profile>,
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// Whether `guild` names a server: a snowflake, not a DM's "@me", which
/// Discord refuses as a guild id (50035).
pub fn is_server(guild: &str) -> bool {
    !guild.is_empty() && guild.bytes().all(|byte| byte.is_ascii_digit())
}

/// The profile of the account with `token`, its nickname in `guild` too.
pub async fn read(token: &str, guild: Option<&str>) -> Result<Profile> {
    let guild = guild.filter(|guild| is_server(guild));
    let api = Api::new(token.to_owned())?;
    let me = api
        .current_user()
        .await
        .context("couldn't read the account")?;
    let id = text(&me["id"]);
    // Unread, the bio and pronouns would show empty and a save would
    // clear them: the read fails instead.
    let profile = api
        .profile(&id, guild)
        .await
        .context("couldn't read the profile")?;
    // The same for the nickname; an account not in the server has none.
    let nick = match guild {
        Some(guild) => match api.own_member(guild).await {
            Ok(member) => Some(text(&member["nick"])),
            Err(error)
                if error
                    .downcast_ref::<crate::api::Refused>()
                    .is_some_and(crate::api::Refused::gone) =>
            {
                None
            }
            Err(error) => return Err(error.context("couldn't read the server nickname")),
        },
        None => None,
    };
    let primary = &me["primary_guild"];
    let tag = (primary["identity_enabled"].as_bool() == Some(true))
        .then(|| text(&primary["identity_guild_id"]))
        .filter(|id| !id.is_empty());
    Ok(Profile {
        display_name: text(&me["global_name"]),
        nick,
        bio: text(&profile["user_profile"]["bio"]),
        pronouns: text(&profile["user_profile"]["pronouns"]),
        tag,
        tags: tags(&api).await,
    })
}

/// The tags the account behind `api` may wear: those of its servers whose
/// boosts unlock one and that made one.
async fn tags(api: &Api) -> Vec<(String, String)> {
    let Ok(guilds) = api.own_guilds().await else {
        return Vec::new();
    };
    let mut tags = Vec::new();
    for guild in guilds.as_array().into_iter().flatten() {
        let tagged = guild["features"]
            .as_array()
            .is_some_and(|features| features.iter().any(|feature| feature == "GUILD_TAGS"));
        let id = text(&guild["id"]);
        if !tagged || id.is_empty() {
            continue;
        }
        if let Ok(profile) = api.server_profile(&id).await {
            let tag = text(&profile["tag"]);
            if !tag.trim().is_empty() {
                tags.push((id, tag.trim().to_owned()));
            }
        }
    }
    tags
}

/// What of `profile` differs from `before`, as read (all of it when it
/// wasn't): the name, the bio, the pronouns, the tag and the nickname.
fn changed(profile: &Profile, before: Option<&Profile>) -> [bool; 5] {
    let Some(before) = before else {
        return [true; 5];
    };
    let trimmed = |text: &str| text.trim().to_owned();
    [
        trimmed(&profile.display_name) != trimmed(&before.display_name),
        trimmed(&profile.bio) != trimmed(&before.bio),
        trimmed(&profile.pronouns) != trimmed(&before.pronouns),
        profile.tag != before.tag,
        profile.nick.as_deref().map(trimmed) != before.nick.as_deref().map(trimmed),
    ]
}

/// Changes the profile of the account with `token` as `edit` says, its
/// nickname in `guild` too: only what changed since it was read. A part
/// left empty is cleared.
pub async fn write(token: &str, guild: Option<&str>, edit: &Edit) -> Result<()> {
    let guild = guild.filter(|guild| is_server(guild));
    let api = Api::new(token.to_owned())?;
    let profile = &edit.profile;
    let [
        name_changed,
        bio_changed,
        pronouns_changed,
        tag_changed,
        nick_changed,
    ] = changed(profile, edit.before.as_ref());
    let mut user = Map::new();
    if name_changed {
        let name = profile.display_name.trim();
        user.insert(
            "global_name".into(),
            if name.is_empty() {
                Value::Null
            } else {
                json!(name)
            },
        );
    }
    if let Some((mime, bytes)) = &edit.avatar {
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        user.insert("avatar".into(), json!(format!("data:{mime};base64,{data}")));
    }
    if !user.is_empty() {
        api.modify_me(&Value::Object(user))
            .await
            .context("the name or avatar didn't change")?;
    }
    let mut about = Map::new();
    if bio_changed {
        about.insert("bio".into(), json!(profile.bio.trim()));
    }
    if pronouns_changed {
        about.insert("pronouns".into(), json!(profile.pronouns.trim()));
    }
    if !about.is_empty() {
        api.modify_profile_me(&Value::Object(about))
            .await
            .context("the bio or pronouns didn't change")?;
    }
    if tag_changed {
        api.set_server_tag(profile.tag.as_deref())
            .await
            .context("the server tag didn't change")?;
    }
    if let (Some(guild), Some(nick), true) = (guild, &profile.nick, nick_changed) {
        let nick = nick.trim();
        api.modify_member_me(
            guild,
            &json!({"nick": if nick.is_empty() { Value::Null } else { json!(nick) }}),
        )
        .await
        .context("the server nickname didn't change")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dm_is_no_server() {
        assert!(is_server("1125423224914718823"));
        assert!(!is_server("@me"));
        assert!(!is_server(""));
    }

    #[test]
    fn only_what_changed_since_it_was_read_is_written() {
        let before = Profile {
            display_name: "Old".into(),
            nick: Some("boss".into()),
            bio: "hi".into(),
            pronouns: "they".into(),
            tag: None,
            tags: vec![],
        };
        let mut now = before.clone();
        assert_eq!(changed(&now, Some(&before)), [false; 5]);
        now.bio = "hello".into();
        now.nick = Some(" boss ".into());
        assert_eq!(
            changed(&now, Some(&before)),
            [false, true, false, false, false]
        );
        assert_eq!(changed(&now, None), [true; 5]);
    }
}
