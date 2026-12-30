//! A server's Community pages as Discord sends them and takes them back:
//! Engagement's widget, Server Template, Enable Community and Community
//! Overview, the Welcome Screen and Onboarding; and the Server Guide a
//! member reads. See docs/discord/server-settings.md.

use serde_json::{Map, Value, json};

use super::*;
use crate::chat::{
    CommunityChange, GuideAction, GuideResource, OnboardingOption, OnboardingPrompt,
    OnboardingSetup, ServerGuide, ServerSettingsPage, ServerTemplate, ServerWidget,
    SettingsSection, TemplateAction, WelcomeChannel, WelcomeScreen,
};

/// Discord's code for a server that never set a Welcome Screen up.
const UNKNOWN_WELCOME_SCREEN: u64 = 10069;

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn some_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn ids(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect()
}

/// `GET /guilds/{id}/widget`'s answer.
pub(super) fn widget(value: &Value) -> ServerWidget {
    ServerWidget {
        enabled: value["enabled"].as_bool().unwrap_or_default(),
        channel: some_text(&value["channel_id"]),
    }
}

/// `GET /guilds/{id}/templates`' answer.
pub(super) fn templates(value: &Value) -> Vec<ServerTemplate> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|template| {
            let user = &template["creator"];
            Some(ServerTemplate {
                code: template["code"].as_str()?.to_owned(),
                name: text(&template["name"]),
                description: text(&template["description"]),
                usage_count: template["usage_count"].as_u64().unwrap_or_default(),
                creator: user["global_name"]
                    .as_str()
                    .or_else(|| user["username"].as_str())
                    .map(str::to_owned),
                updated_ms: template["updated_at"]
                    .as_str()
                    .and_then(backcord_discord::message::iso_ms)
                    .unwrap_or_default(),
                dirty: template["is_dirty"].as_bool().unwrap_or_default(),
            })
        })
        .collect()
}

/// `GET /guilds/{id}/welcome-screen`'s answer; a server without one has
/// it off and empty.
pub(super) fn welcome_screen(value: &Value, enabled: bool) -> WelcomeScreen {
    WelcomeScreen {
        enabled,
        description: text(&value["description"]),
        channels: value["welcome_channels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|channel| {
                Some(WelcomeChannel {
                    channel: channel["channel_id"].as_str()?.to_owned(),
                    description: text(&channel["description"]),
                    emoji_id: some_text(&channel["emoji_id"]),
                    emoji_name: some_text(&channel["emoji_name"]),
                })
            })
            .collect(),
    }
}

/// The body of `PATCH /guilds/{id}/welcome-screen`.
pub(super) fn welcome_body(screen: &WelcomeScreen) -> Value {
    let channels: Vec<Value> = screen
        .channels
        .iter()
        .map(|channel| {
            json!({
                "channel_id": channel.channel,
                "description": channel.description.trim(),
                "emoji_id": channel.emoji_id,
                "emoji_name": channel.emoji_name,
            })
        })
        .collect();
    json!({
        "enabled": screen.enabled,
        "description": screen.description.trim(),
        "welcome_channels": channels,
    })
}

/// `GET /guilds/{id}/onboarding`'s answer, as its settings edit it.
pub(super) fn onboarding_setup(value: &Value) -> OnboardingSetup {
    OnboardingSetup {
        enabled: value["enabled"].as_bool().unwrap_or_default(),
        mode: value["mode"].as_u64().unwrap_or_default().min(1) as u8,
        default_channels: ids(&value["default_channel_ids"]),
        below_requirements: value["below_requirements"].as_bool().unwrap_or_default(),
        prompts: value["prompts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|prompt| {
                Some(OnboardingPrompt {
                    id: prompt["id"].as_str()?.to_owned(),
                    kind: prompt["type"].as_u64().unwrap_or_default().min(1) as u8,
                    title: text(&prompt["title"]),
                    single_select: prompt["single_select"].as_bool().unwrap_or_default(),
                    required: prompt["required"].as_bool().unwrap_or_default(),
                    in_onboarding: prompt["in_onboarding"].as_bool().unwrap_or(true),
                    options: prompt["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(onboarding_option)
                        .collect(),
                })
            })
            .collect(),
    }
}

fn onboarding_option(option: &Value) -> Option<OnboardingOption> {
    let emoji = &option["emoji"];
    Some(OnboardingOption {
        id: option["id"].as_str()?.to_owned(),
        title: text(&option["title"]),
        description: text(&option["description"]),
        channels: ids(&option["channel_ids"]),
        roles: ids(&option["role_ids"]),
        emoji_id: some_text(&emoji["id"]).or_else(|| some_text(&option["emoji_id"])),
        emoji_name: some_text(&emoji["name"]).or_else(|| some_text(&option["emoji_name"])),
        emoji_animated: emoji["animated"]
            .as_bool()
            .or_else(|| option["emoji_animated"].as_bool())
            .unwrap_or_default(),
    })
}

/// The body of `PUT /guilds/{id}/onboarding`: the whole setup, each
/// answer's emoji as its id, name and whether it's animated, as Discord's
/// client sends them.
pub(super) fn onboarding_body(setup: &OnboardingSetup) -> Value {
    let prompts: Vec<Value> = setup
        .prompts
        .iter()
        .map(|prompt| {
            let options: Vec<Value> = prompt
                .options
                .iter()
                .map(|option| {
                    json!({
                        "id": option.id,
                        "title": option.title.trim(),
                        "description": option.description.trim(),
                        "channel_ids": option.channels,
                        "role_ids": option.roles,
                        "emoji_id": option.emoji_id,
                        "emoji_name": option.emoji_name,
                        "emoji_animated": option.emoji_animated,
                    })
                })
                .collect();
            json!({
                "id": prompt.id,
                "type": prompt.kind,
                "title": prompt.title.trim(),
                "single_select": prompt.single_select,
                "required": prompt.required,
                "in_onboarding": prompt.in_onboarding,
                "options": options,
            })
        })
        .collect();
    json!({
        "prompts": prompts,
        "default_channel_ids": setup.default_channels,
        "enabled": setup.enabled,
        "mode": setup.mode,
    })
}

/// The Unicode emoji of a Server Guide's task or resource page.
fn guide_emoji(item: &Value) -> Option<String> {
    item["emoji"]["id"]
        .is_null()
        .then(|| some_text(&item["emoji"]["name"]))
        .flatten()
}

/// The address of the picture of a Server Guide's task or resource page:
/// its own, which Discord keeps under `kind` by its channel, else its custom
/// emoji's.
fn guide_picture(item: &Value, kind: &str, channel: &str) -> Option<String> {
    use backcord_discord::ready;
    match item["icon"].as_str() {
        Some(icon) => Some(format!(
            "{}/{kind}/{channel}/{icon}.png?size=64",
            ready::cdn()
        )),
        None => {
            let emoji = &item["emoji"];
            let animated = emoji["animated"].as_bool().unwrap_or_default();
            Some(ready::custom_emoji(emoji["id"].as_str()?, animated, 48))
        }
    }
}

/// A Server Guide from `GET /guilds/{id}/new-member-welcome` and this
/// account's progress from `GET /guilds/{id}/new-member-actions`; none
/// when the server has none or it's off.
pub(super) fn guide(guide: &Value, progress: &Value) -> Option<ServerGuide> {
    if guide.is_null() || guide["enabled"].as_bool() == Some(false) {
        return None;
    }
    let done = |channel: &str| {
        progress["channel_actions"][channel]["completed"]
            .as_bool()
            .or_else(|| progress["channel_actions"][channel].as_bool())
            .unwrap_or_default()
    };
    let message = &guide["welcome_message"];
    Some(ServerGuide {
        welcome: text(&message["message"]),
        authors: ids(&message["author_ids"])
            .into_iter()
            .map(|id| crate::chat::RoleMember {
                id,
                ..Default::default()
            })
            .collect(),
        actions: guide["new_member_actions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|action| {
                let channel = action["channel_id"].as_str()?.to_owned();
                Some(GuideAction {
                    chat: action["action_type"].as_u64() == Some(1),
                    title: text(&action["title"]),
                    description: text(&action["description"]),
                    emoji: guide_emoji(action),
                    picture: guide_picture(action, "new-member-actions", &channel),
                    done: done(&channel),
                    channel,
                })
            })
            .collect(),
        resources: guide["resource_channels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|resource| {
                let channel = resource["channel_id"].as_str()?.to_owned();
                Some(GuideResource {
                    title: text(&resource["title"]),
                    description: text(&resource["description"]),
                    emoji: guide_emoji(resource),
                    picture: guide_picture(resource, "resource-channels", &channel),
                    channel,
                })
            })
            .collect(),
    })
}

/// The body of `PATCH /guilds/{id}` for a Community change: only what
/// changes.
pub(super) fn community_body(change: &CommunityChange) -> Value {
    let mut body = Map::new();
    if let Some(features) = &change.features {
        body.insert("features".into(), json!(features));
    }
    if let Some(channel) = &change.rules_channel {
        body.insert("rules_channel_id".into(), json!(channel));
    }
    if let Some(channel) = &change.updates_channel {
        body.insert("public_updates_channel_id".into(), json!(channel));
    }
    if let Some(channel) = &change.safety_channel {
        body.insert("safety_alerts_channel_id".into(), json!(channel));
    }
    if let Some(description) = &change.description {
        body.insert("description".into(), json!(description));
    }
    if let Some(locale) = &change.locale {
        body.insert("preferred_locale".into(), json!(locale));
    }
    if let Some(level) = change.verification_level {
        body.insert("verification_level".into(), json!(level));
    }
    if let Some(level) = change.explicit_content_filter {
        body.insert("explicit_content_filter".into(), json!(level));
    }
    if let Some(level) = change.default_notifications {
        body.insert("default_message_notifications".into(), json!(level));
    }
    Value::Object(body)
}

/// Engagement and the server's widget, fetched together; a widget Discord
/// doesn't send leaves the page without it.
pub(super) async fn engagement(
    discord: &Discord,
    guild: &str,
    following: bool,
) -> anyhow::Result<ServerSettingsPage> {
    let (settings, found) = tokio::join!(
        super::server_settings::opening(discord, guild, following),
        discord.guild_widget(guild)
    );
    let mut settings = super::server_settings::guild_settings(settings?);
    settings.widget = match found {
        Ok(found) => Some(widget(&found)),
        Err(error) => {
            tracing::info!(error = format!("{error:#}"), "no widget settings");
            None
        }
    };
    Ok(ServerSettingsPage::Guild(settings))
}

/// Saves Engagement's widget after the rest, giving the page as it now
/// stands.
pub(super) async fn save_widget(
    discord: &Discord,
    guild: &str,
    page: anyhow::Result<ServerSettingsPage>,
    widget: Option<ServerWidget>,
) -> anyhow::Result<ServerSettingsPage> {
    let Some(wanted) = widget else {
        return page;
    };
    let mut settings = match page? {
        ServerSettingsPage::Guild(settings) => settings,
        _ => return Err(anyhow::anyhow!("Discord didn't send the server's settings")),
    };
    let saved = discord
        .stepping_up(|| discord.save_guild_widget(guild, wanted.enabled, wanted.channel.as_deref()))
        .await
        .map_err(|error| anyhow::anyhow!("the server widget wasn't saved: {error}"))?;
    settings.widget = Some(widget_of(&saved, &wanted));
    Ok(ServerSettingsPage::Guild(settings))
}

/// The widget Discord answered with, or the one sent when its answer says
/// nothing.
fn widget_of(answer: &Value, sent: &ServerWidget) -> ServerWidget {
    if answer.get("enabled").is_some() {
        widget(answer)
    } else {
        sent.clone()
    }
}

/// Loads Community, Welcome Screen, Onboarding or Server Template;
/// `following` as something changed since it was last asked for.
pub(super) async fn load(
    discord: &Discord,
    guild: &str,
    section: SettingsSection,
    following: bool,
) -> anyhow::Result<ServerSettingsPage> {
    match section {
        SettingsSection::Template => discord
            .guild_templates(guild)
            .await
            .map(|found| ServerSettingsPage::Templates(templates(&found))),
        SettingsSection::WelcomeScreen => {
            let (screen, settings) =
                tokio::join!(discord.welcome_screen(guild), discord.guild_settings(guild));
            let enabled = settings?
                .features
                .iter()
                .any(|f| f == "WELCOME_SCREEN_ENABLED");
            let screen = match screen {
                Err(error)
                    if backcord_discord::api::code(&error) == Some(UNKNOWN_WELCOME_SCREEN) =>
                {
                    Value::Null
                }
                screen => screen?,
            };
            Ok(ServerSettingsPage::WelcomeScreen(welcome_screen(
                &screen, enabled,
            )))
        }
        SettingsSection::Onboarding => discord
            .onboarding_setup(guild)
            .await
            .map(|found| ServerSettingsPage::Onboarding(onboarding_setup(&found))),
        _ => super::server_settings::opening(discord, guild, following)
            .await
            .map(|settings| {
                ServerSettingsPage::Guild(super::server_settings::guild_settings(settings))
            }),
    }
}

/// Does what Server Template asked, then lists the templates again.
pub(super) async fn template(
    discord: &Discord,
    guild: &str,
    action: TemplateAction,
) -> anyhow::Result<ServerSettingsPage> {
    let deleted = matches!(action, TemplateAction::Delete(_));
    let made = discord
        .stepping_up(|| {
            let action = &action;
            async move {
                match action {
                    TemplateAction::Create { name, description } => {
                        return discord
                            .create_guild_template(guild, name, description)
                            .await
                            .map(Some);
                    }
                    TemplateAction::Edit {
                        code,
                        name,
                        description,
                    } => {
                        discord
                            .edit_guild_template(guild, code, name, description)
                            .await
                    }
                    TemplateAction::Sync(code) => discord.sync_guild_template(guild, code).await,
                    TemplateAction::Delete(code) => {
                        discord.delete_guild_template(guild, code).await
                    }
                }
                .map(|()| None)
            }
        })
        .await?
        // Without its code it's nothing to show.
        .filter(|made: &Value| made["code"].is_string());
    // A server has one at most: none is left, and a refusal of the list
    // would read as the deletion's.
    if deleted {
        return Ok(ServerSettingsPage::Templates(vec![]));
    }
    let listed = listed_after(made, LIST_AGAIN, || {
        load(discord, guild, SettingsSection::Template, false)
    });
    Ok(match listed.await? {
        Listed::All(page) => page,
        // A server has one at most, so the one made is the whole list.
        Listed::Only(made) => ServerSettingsPage::Templates(templates(&Value::Array(vec![made]))),
    })
}

/// Saves a Community change: @everyone's risky permissions first, when
/// asked, then the server.
pub(super) async fn community(
    discord: &Discord,
    guild: &str,
    change: CommunityChange,
) -> anyhow::Result<ServerSettingsPage> {
    if change.remove_risky {
        discord
            .stepping_up(|| discord.remove_risky_permissions(guild))
            .await?;
    }
    let body = community_body(&change);
    discord
        .stepping_up(|| discord.save_guild_settings(guild, &body))
        .await
        .map_err(|error| {
            if change.remove_risky {
                anyhow::anyhow!(
                    "@everyone's risky permissions are off, but Community isn't on: {error}"
                )
            } else {
                error
            }
        })
        .map(|settings| ServerSettingsPage::Guild(super::server_settings::guild_settings(settings)))
}

/// Saves the Welcome Screen.
pub(super) async fn save_welcome(
    discord: &Discord,
    guild: &str,
    screen: WelcomeScreen,
) -> anyhow::Result<ServerSettingsPage> {
    let body = welcome_body(&screen);
    let saved = discord
        .stepping_up(|| discord.save_welcome_screen(guild, &body))
        .await?;
    Ok(ServerSettingsPage::WelcomeScreen(welcome_screen(
        &saved,
        screen.enabled,
    )))
}

/// Saves Onboarding.
pub(super) async fn save_onboarding(
    discord: &Discord,
    guild: &str,
    setup: OnboardingSetup,
) -> anyhow::Result<ServerSettingsPage> {
    let body = onboarding_body(&setup);
    let saved = discord
        .stepping_up(|| discord.save_onboarding(guild, &body))
        .await?;
    Ok(ServerSettingsPage::Onboarding(onboarding_setup(&saved)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_reads_and_goes_back_whole() {
        let answer = json!({
            "enabled": true, "mode": 1, "below_requirements": false,
            "default_channel_ids": ["11", "12"],
            "prompts": [{
                "id": "1", "type": 0, "title": "Pick", "single_select": true,
                "required": false, "in_onboarding": true,
                "options": [{"id": "2", "title": "Games", "description": null,
                    "channel_ids": ["13"], "role_ids": ["14"],
                    "emoji": {"id": null, "name": "🎮", "animated": false}}]
            }]
        });
        let setup = onboarding_setup(&answer);
        assert_eq!(setup.default_channels, ["11", "12"]);
        let option = &setup.prompts[0].options[0];
        assert_eq!(option.emoji_name.as_deref(), Some("🎮"));
        assert_eq!(
            (option.channels.as_slice(), option.roles.as_slice()),
            (&["13".to_owned()][..], &["14".to_owned()][..])
        );
        let body = onboarding_body(&setup);
        assert_eq!(body["mode"], 1);
        assert_eq!(body["prompts"][0]["options"][0]["emoji_name"], "🎮");
        assert_eq!(
            body["prompts"][0]["options"][0]["channel_ids"],
            json!(["13"])
        );
        assert_eq!(body["default_channel_ids"], json!(["11", "12"]));
    }

    #[test]
    fn a_guide_reads_its_tasks_and_progress() {
        let guide = guide(
            &json!({"enabled": true,
                "welcome_message": {"author_ids": ["5"], "message": "Hi [@username]!"},
                "new_member_actions": [{"channel_id": "7", "action_type": 1, "title": "Say hi",
                    "description": "In #general", "emoji": {"id": null, "name": "👋"}}],
                "resource_channels": [
                    {"channel_id": "8", "title": "Rules", "description": "", "icon": "abc"},
                    {"channel_id": "9", "title": "FAQ", "description": "",
                     "emoji": {"id": "77", "name": "faq", "animated": false}}]}),
            &json!({"channel_actions": {"7": {"completed": true}}}),
        )
        .unwrap();
        assert_eq!(guide.welcome, "Hi [@username]!");
        assert_eq!(guide.authors[0].id, "5");
        assert!(guide.actions[0].chat && guide.actions[0].done);
        assert_eq!(guide.actions[0].emoji.as_deref(), Some("👋"));
        assert!(guide.actions[0].picture.is_none());
        assert_eq!(guide.resources[0].title, "Rules");
        let picture = |at: usize| guide.resources[at].picture.clone().unwrap();
        assert!(picture(0).contains("/resource-channels/8/abc.png"));
        assert!(picture(1).contains("/emojis/77."));
        assert!(guide.resources[1].emoji.is_none());
        assert!(super::guide(&Value::Null, &Value::Null).is_none());
    }

    #[test]
    fn a_community_change_sends_only_what_changes() {
        let change = CommunityChange {
            features: Some(vec!["COMMUNITY".into()]),
            rules_channel: Some(Some("1".into())),
            safety_channel: Some("3".into()),
            description: Some("Hi".into()),
            verification_level: Some(1),
            ..CommunityChange::default()
        };
        assert_eq!(
            community_body(&change),
            json!({"features": ["COMMUNITY"], "rules_channel_id": "1",
                "safety_alerts_channel_id": "3", "description": "Hi", "verification_level": 1})
        );
    }

    #[test]
    fn a_welcome_screen_goes_back_trimmed() {
        let screen = WelcomeScreen {
            enabled: true,
            description: " Hello ".into(),
            channels: vec![WelcomeChannel {
                channel: "3".into(),
                description: "Chat here".into(),
                emoji_name: Some("💬".into()),
                ..WelcomeChannel::default()
            }],
        };
        let body = welcome_body(&screen);
        assert_eq!(body["description"], "Hello");
        assert_eq!(body["welcome_channels"][0]["emoji_name"], "💬");
    }
}
