//! A Discord server's settings: fetching a page as it opens, reading a
//! picture chosen for the server, and saving what changed; and the
//! two-factor prompts Discord asks of moderation and of the settings. See
//! "Server settings" in docs/discord/server-settings.md.

use backcord_discord::{
    membership, mfa,
    server_settings::{
        AGE_RESTRICTED, Ban as DiscordBan, GuildSettings as DiscordSettings,
        ServerProfile as DiscordProfile, ServerTag as DiscordTag,
    },
};
use serde_json::{Map, Value, json};

use super::{
    commands::NOT_DISCORD,
    own_profile::{picture, read_shaped},
    *,
};
use crate::chat::{
    AccessSettings, ApplicationStatus, Ban, BansAction, GuildSettings, MfaMethod, RULES_GATE,
    RoleMember, ServerPicture, ServerProfile, ServerSettingsChange, ServerSettingsPage,
    ServerTrait, SettingsSection, TagChange, TagSettings,
};

/// How long an open page whose list changed elsewhere waits to ask for it,
/// so a run of changes costs one request.
const FOLLOW_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// A server icon as Discord's client crops it, and its preview at the
/// size Server Profile shows it.
const ICON: (u32, u32) = (1024, 1024);
const ICON_PREVIEW: (u32, u32) = (128, 128);
/// A banner and an invite background, 16 by 9 as Discord recommends them,
/// and their previews at the size Boost Perks shows them.
const BACKGROUND: (u32, u32) = (1920, 1080);
const BACKGROUND_PREVIEW: (u32, u32) = (480, 270);
/// A role icon, square, well over the 64 pixels Discord recommends and
/// under its 256 KB, and its preview at the size the editor shows it.
const ROLE_ICON: (u32, u32) = (128, 128);
const ROLE_ICON_PREVIEW: (u32, u32) = (64, 64);
/// A webhook's avatar, square, as large as messages show one.
const WEBHOOK: (u32, u32) = (256, 256);

/// Discord took the changes but didn't send the page after them: said as
/// such, since told that they weren't saved, somebody would make them again.
#[derive(Debug)]
struct Unread;

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Discord saved the changes, but didn't send the page again.")
    }
}

impl std::error::Error for Unread {}

/// The page `list` gives after a change Discord took, asked for once more
/// after `pause` when it's refused.
pub(super) async fn after_saving<T, F>(
    pause: std::time::Duration,
    list: impl FnMut() -> F,
) -> anyhow::Result<T>
where
    F: Future<Output = anyhow::Result<T>>,
{
    match listed_after(Some(()), pause, list).await? {
        Listed::All(page) => Ok(page),
        Listed::Only(()) => Err(Unread.into()),
    }
}

/// What the page says of a save that failed, or of one that went through
/// without its page.
fn unsaved(error: &anyhow::Error) -> String {
    if error.is::<Unread>() {
        error.to_string()
    } else {
        format!("Couldn't save the changes: {error}")
    }
}

/// Carries out a command about a server's settings or a two-factor prompt,
/// or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(command) = command else {
        return Some(command);
    };
    let events = events.clone();
    let following = matches!(command, DiscordCommand::FollowServerSettings { .. });
    match command {
        DiscordCommand::FinishMfa { id, method, code } => {
            let discord = match discord {
                Ok(discord) => discord.clone(),
                Err(why) => {
                    let _ = events.send(Event::MfaFinished {
                        id,
                        result: Err(why.into()),
                    });
                    return None;
                }
            };
            tokio::spawn(async move {
                let result = discord
                    .finish_mfa(id, discord_method(method), &code)
                    .await
                    .map_err(|error| {
                        tracing::info!(
                            error = format!("{error:#}"),
                            "Discord refused a 2FA confirmation"
                        );
                        error.to_string()
                    });
                let _ = events.send(Event::MfaFinished { id, result });
            });
        }
        DiscordCommand::TextMfa(id) => {
            let discord = match discord {
                Ok(discord) => discord.clone(),
                Err(why) => {
                    let _ = events.send(Event::MfaTexted {
                        id,
                        result: Err(why.into()),
                    });
                    return None;
                }
            };
            tokio::spawn(async move {
                let result = discord
                    .send_mfa_sms(id)
                    .await
                    .map_err(|error| format!("Discord didn't send a code: {error}"));
                let _ = events.send(Event::MfaTexted { id, result });
            });
        }
        DiscordCommand::CancelMfa(id) => {
            if let Ok(discord) = discord {
                discord.cancel_mfa(id);
            }
        }
        DiscordCommand::ServerSettings { server, section }
        | DiscordCommand::FollowServerSettings { server, section } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let why = discord.err().unwrap_or(NOT_DISCORD);
                let _ = events.send(Event::ServerSettingsLoaded {
                    server,
                    section,
                    result: Err(why.into()),
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                if following {
                    tokio::time::sleep(FOLLOW_WAIT).await;
                }
                let result = match section {
                    SettingsSection::Profile => discord
                        .guild_profile(&guild)
                        .await
                        .map(|profile| ServerSettingsPage::Profile(server_profile(profile))),
                    SettingsSection::ServerTag => {
                        let (tag, settings) = tokio::join!(
                            discord.guild_tag(&guild),
                            opening(&discord, &guild, following)
                        );
                        tag.and_then(|tag| {
                            let mut tag = server_tag(tag);
                            tag.packs = packs(&settings?.features);
                            Ok(ServerSettingsPage::Tag(tag))
                        })
                    }
                    SettingsSection::BoostPerks => boost_perks(&discord, &guild, following).await,
                    SettingsSection::Engagement => {
                        super::community::engagement(&discord, &guild, following).await
                    }
                    SettingsSection::Community
                    | SettingsSection::Onboarding
                    | SettingsSection::WelcomeScreen
                    | SettingsSection::Template => {
                        super::community::load(&discord, &guild, section, following).await
                    }
                    SettingsSection::Access => access(&discord, &guild).await,
                    SettingsSection::Insights => discord
                        .insights(&guild, crate::chat::InsightsTab::Overview)
                        .await
                        .map(|insights| ServerSettingsPage::Insights(Box::new(insights))),
                    // Its pauses are asked for each time: Discord doesn't say
                    // that GUILD_UPDATE tells of them.
                    SettingsSection::Safety => discord
                        .guild_settings(&guild)
                        .await
                        .map(|settings| ServerSettingsPage::Guild(guild_settings(settings))),
                    SettingsSection::Official => opening(&discord, &guild, following)
                        .await
                        .map(|settings| ServerSettingsPage::Guild(guild_settings(settings))),
                    SettingsSection::Roles => discord
                        .roles_page(&guild)
                        .await
                        .map(|roles| ServerSettingsPage::Roles(super::roles::page(roles))),
                    SettingsSection::AuditLog => discord
                        .audit_log(&guild, None, None, None, None)
                        .await
                        .map(|log| ServerSettingsPage::AuditLog(super::audit_log::parse(&log))),
                    SettingsSection::Members => {
                        let query = Default::default();
                        super::people::members(&discord, &guild, &server, &query, &events)
                            .await
                            .map(|(members, total)| ServerSettingsPage::Members { members, total })
                            .map_err(anyhow::Error::msg)
                    }
                    SettingsSection::Emoji => {
                        let (emojis, settings) = tokio::join!(
                            super::expressions::emojis(&discord, &guild),
                            opening(&discord, &guild, following)
                        );
                        emojis.and_then(|emojis| {
                            Ok(ServerSettingsPage::Emoji {
                                emojis,
                                settings: guild_settings(settings?),
                            })
                        })
                    }
                    SettingsSection::Stickers => {
                        let (stickers, settings) = tokio::join!(
                            super::expressions::stickers(&discord, &guild),
                            opening(&discord, &guild, following)
                        );
                        stickers.and_then(|stickers| {
                            Ok(ServerSettingsPage::Stickers {
                                stickers,
                                settings: guild_settings(settings?),
                            })
                        })
                    }
                    SettingsSection::Invites => {
                        let (invites, settings) = tokio::join!(
                            super::people::list(&discord, &guild),
                            discord.guild_settings(&guild)
                        );
                        match (invites, settings) {
                            (Ok(invites), Ok(settings)) => Ok(ServerSettingsPage::Invites {
                                invites,
                                settings: guild_settings(settings),
                            }),
                            (Err(error), _) => Err(anyhow::Error::msg(error)),
                            (_, Err(error)) => Err(error),
                        }
                    }
                    SettingsSection::Webhooks => discord.webhooks(&guild).await.map(|hooks| {
                        ServerSettingsPage::Webhooks(
                            hooks.into_iter().map(super::people::webhook).collect(),
                        )
                    }),
                    SettingsSection::Applications => {
                        super::people::join_requests(&discord, &guild, ApplicationStatus::Pending)
                            .await
                            .map(|(requests, total)| ServerSettingsPage::Applications {
                                requests,
                                total,
                            })
                    }
                    SettingsSection::Soundboard => {
                        super::expressions::guild_sounds(&discord, &guild)
                            .await
                            .map(ServerSettingsPage::Soundboard)
                    }
                    SettingsSection::Bans => discord
                        .bans(&guild, None)
                        .await
                        .map(|bans| ServerSettingsPage::Bans(bans.into_iter().map(ban).collect())),
                    SettingsSection::AutoMod => discord
                        .automod_rules(&guild)
                        .await
                        .map(|rules| ServerSettingsPage::AutoMod(super::automod::parse(&rules))),
                    // Made in the window, from what other commands ask.
                    SettingsSection::ModBoard | SettingsSection::Backup => {
                        Err(anyhow::anyhow!("not a page of Discord's"))
                    }
                };
                let result = result.map_err(|error| {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not fetch server settings"
                    );
                    format!("Discord didn't send the server's settings: {error}")
                });
                let _ = events.send(Event::ServerSettingsLoaded {
                    server,
                    section,
                    result,
                });
            });
        }
        DiscordCommand::ServerPicture { kind, path } => {
            tokio::task::spawn_blocking(move || {
                let result = match kind {
                    ServerPicture::Icon => read_shaped(&path, ICON, ICON_PREVIEW, "a server icon"),
                    ServerPicture::Banner => {
                        read_shaped(&path, BACKGROUND, BACKGROUND_PREVIEW, "a server banner")
                    }
                    ServerPicture::Splash => read_shaped(
                        &path,
                        BACKGROUND,
                        BACKGROUND_PREVIEW,
                        "an invite background",
                    ),
                    ServerPicture::RoleIcon => {
                        read_shaped(&path, ROLE_ICON, ROLE_ICON_PREVIEW, "a role icon")
                    }
                    ServerPicture::Webhook => {
                        read_shaped(&path, WEBHOOK, ICON_PREVIEW, "a webhook's avatar")
                    }
                    ServerPicture::Emoji => super::expressions::read_emoji(&path),
                    ServerPicture::Sticker => super::expressions::read_sticker(&path),
                };
                let _ = events.send(Event::ServerPicture { kind, path, result });
            });
        }
        DiscordCommand::SaveServerSettings { server, change } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let why = discord.err().unwrap_or(NOT_DISCORD);
                let _ = events.send(Event::ServerSettingsSaved {
                    server,
                    result: Err(why.into()),
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                let result = match *change {
                    ServerSettingsChange::Profile { .. } => {
                        let body = profile_body(&change);
                        drop(change);
                        discord
                            .stepping_up(|| discord.save_guild_profile(&guild, &body))
                            .await
                            .map(|profile| ServerSettingsPage::Profile(server_profile(profile)))
                    }
                    ServerSettingsChange::Guild {
                        ref widget,
                        ref vanity,
                        ..
                    } => {
                        let body = guild_body(&change);
                        let (widget, vanity) = (widget.clone(), vanity.clone());
                        drop(change);
                        let saved = if body.as_object().is_some_and(|body| !body.is_empty()) {
                            discord
                                .stepping_up(|| discord.save_guild_settings(&guild, &body))
                                .await
                        } else {
                            discord.guild_settings(&guild).await
                        }
                        .map(|settings| ServerSettingsPage::Guild(guild_settings(settings)));
                        let saved =
                            super::community::save_widget(&discord, &guild, saved, widget).await;
                        save_vanity(&discord, &guild, saved, vanity).await
                    }
                    ServerSettingsChange::Tag(tag) => {
                        let body = tag_body(tag.as_ref());
                        discord
                            .stepping_up(|| discord.save_guild_tag(&guild, &body))
                            .await
                            .map(|tag| ServerSettingsPage::Tag(server_tag(tag)))
                    }
                    ServerSettingsChange::OfficialColor(color) => {
                        let body = json!({"official_message_color": color});
                        discord
                            .stepping_up(|| discord.save_guild_settings(&guild, &body))
                            .await
                            .map(|settings| ServerSettingsPage::Guild(guild_settings(settings)))
                    }
                    ServerSettingsChange::Community(change) => {
                        super::community::community(&discord, &guild, *change).await
                    }
                    ServerSettingsChange::WelcomeScreen(screen) => {
                        super::community::save_welcome(&discord, &guild, screen).await
                    }
                    ServerSettingsChange::Onboarding(setup) => {
                        super::community::save_onboarding(&discord, &guild, setup).await
                    }
                    ServerSettingsChange::Access {
                        rules,
                        age_restricted,
                    } => save_access(&discord, &guild, rules, age_restricted).await,
                    ServerSettingsChange::Template(action) => {
                        super::community::template(&discord, &guild, action).await
                    }
                    ServerSettingsChange::Roles { positions, role } => {
                        super::roles::save(&discord, &guild, positions, role).await
                    }
                    ServerSettingsChange::SafetyFeatures { features, channel } => {
                        let mut body = Map::new();
                        if let Some(features) = features {
                            body.insert("features".into(), features.into());
                        }
                        if let Some(channel) = channel {
                            body.insert("safety_alerts_channel_id".into(), channel.into());
                        }
                        let body = Value::Object(body);
                        discord
                            .stepping_up(|| discord.save_guild_settings(&guild, &body))
                            .await
                            .map(|settings| ServerSettingsPage::Guild(guild_settings(settings)))
                    }
                    ServerSettingsChange::MfaLevel(level) => match discord
                        .stepping_up(|| discord.set_mfa_level(&guild, level))
                        .await
                    {
                        Ok(()) => after_saving(LIST_AGAIN, || discord.guild_settings(&guild))
                            .await
                            .map(|settings| ServerSettingsPage::Guild(guild_settings(settings))),
                        Err(error) => Err(error),
                    },
                };
                let result = result.map_err(|error| {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not save server settings"
                    );
                    unsaved(&error)
                });
                let _ = events.send(Event::ServerSettingsSaved { server, result });
            });
        }
        DiscordCommand::Bans { server, action } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
                let _ = events.send(match action {
                    BansAction::Unban(user) => Event::Unbanned {
                        server,
                        user,
                        result: Err(why),
                    },
                    BansAction::More(_) | BansAction::Search(_) => Event::BansLoaded {
                        server,
                        searched: matches!(action, BansAction::Search(_)),
                        result: Err(why),
                    },
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move { bans(&discord, &guild, server, action, &events).await });
        }
        other => return Some(Command::Discord(other)),
    }
    None
}

/// Does what Bans asked, and says how it went.
async fn bans(
    discord: &Discord,
    guild: &str,
    server: String,
    action: BansAction,
    events: &UnboundedSender<Event>,
) {
    let (searched, result) = match action {
        BansAction::Unban(user) => {
            let result = discord
                .stepping_up(|| discord.unban(guild, &user))
                .await
                .map_err(|error| {
                    tracing::info!(error = format!("{error:#}"), "Discord kept a ban");
                    format!("Couldn't revoke the ban: {error}")
                });
            let _ = events.send(Event::Unbanned {
                server,
                user,
                result,
            });
            return;
        }
        BansAction::More(after) => (false, discord.bans(guild, Some(&after)).await),
        BansAction::Search(query) => (true, discord.search_bans(guild, &query).await),
    };
    let result = result
        .map(|bans| bans.into_iter().map(ban).collect())
        .map_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "could not fetch bans");
            format!("Discord didn't send the bans: {error}")
        });
    let _ = events.send(Event::BansLoaded {
        server,
        searched,
        result,
    });
}

/// A ban as Bans shows it: the user's display name, with their username
/// under it, or their username alone.
pub(super) fn ban(ban: DiscordBan) -> Ban {
    let user = ban.user;
    let (name, username) = match user.global_name {
        Some(name) => (name, Some(user.username)),
        None => (user.username, None),
    };
    Ban {
        user: RoleMember {
            id: user.id,
            name,
            username,
            avatar: user.avatar,
        },
        reason: ban.reason,
    }
}

/// A prompt's method as the Discord service names it.
fn discord_method(method: MfaMethod) -> mfa::Method {
    match method {
        MfaMethod::Passkey => mfa::Method::Webauthn,
        MfaMethod::App => mfa::Method::Totp,
        MfaMethod::Sms => mfa::Method::Sms,
        MfaMethod::Password => mfa::Method::Password,
        MfaMethod::Backup => mfa::Method::Backup,
    }
}

/// A method of a prompt's as BACKCORD names it.
pub(super) fn method(method: mfa::Method) -> MfaMethod {
    match method {
        mfa::Method::Webauthn => MfaMethod::Passkey,
        mfa::Method::Totp => MfaMethod::App,
        mfa::Method::Sms => MfaMethod::Sms,
        mfa::Method::Password => MfaMethod::Password,
        mfa::Method::Backup => MfaMethod::Backup,
    }
}

fn server_profile(profile: DiscordProfile) -> ServerProfile {
    ServerProfile {
        name: profile.name,
        description: profile.description,
        icon: profile.icon,
        banner: profile.banner,
        traits: profile
            .traits
            .into_iter()
            .map(|one| ServerTrait {
                emoji_id: one.emoji_id,
                emoji: one.emoji,
                animated: one.animated,
                label: one.label,
            })
            .collect(),
        visibility: profile.visibility,
        discoverable: profile.discoverable,
        members: profile.members,
        online: profile.online,
        created_ms: profile.created_ms,
    }
}

fn server_tag(tag: DiscordTag) -> TagSettings {
    TagSettings {
        tag: tag.tag,
        badge: tag.badge,
        primary: tag.primary,
        secondary: tag.secondary,
        badge_url: tag.badge_url,
        packs: Vec::new(),
        private: tag.private,
    }
}

/// The badge packs among a server's features.
fn packs(features: &[String]) -> Vec<String> {
    features
        .iter()
        .filter(|feature| feature.starts_with("GUILD_TAGS_BADGE_PACK_"))
        .cloned()
        .collect()
}

/// A server's settings for a page that opens: another page's answer from
/// just before does (see [`Discord::guild_settings_lately`]), but not when
/// `following`, as something changed since.
pub(super) async fn opening(
    discord: &Discord,
    guild: &str,
    following: bool,
) -> anyhow::Result<DiscordSettings> {
    if following {
        discord.guild_settings(guild).await
    } else {
        discord.guild_settings_lately(guild).await
    }
}

/// Boost Perks: the server's settings and, when it has the feature, its
/// Custom Invite Link: with them when the gateway said it has one, else
/// after them. A link Discord doesn't send leaves the page without its uses.
async fn boost_perks(
    discord: &Discord,
    guild: &str,
    following: bool,
) -> anyhow::Result<ServerSettingsPage> {
    let known = async {
        if discord.has_vanity(guild) {
            Some(discord.vanity(guild).await)
        } else {
            None
        }
    };
    let (settings, known) = tokio::join!(opening(discord, guild, following), known);
    let settings = settings?;
    let has = settings.has("VANITY_URL");
    let mut settings = guild_settings(settings);
    if has {
        let vanity = match known {
            Some(vanity) => vanity,
            None => discord.vanity(guild).await,
        };
        match vanity {
            Ok(vanity) => {
                settings.vanity_code = vanity.code;
                settings.vanity_uses = Some(vanity.uses);
            }
            Err(error) => tracing::info!(error = format!("{error:#}"), "no custom invite link"),
        }
    }
    Ok(ServerSettingsPage::Guild(settings))
}

/// Saves Boost Perks' Custom Invite Link after the rest, giving the page
/// as it now stands.
async fn save_vanity(
    discord: &Discord,
    guild: &str,
    page: anyhow::Result<ServerSettingsPage>,
    vanity: Option<Option<String>>,
) -> anyhow::Result<ServerSettingsPage> {
    let Some(code) = vanity else {
        return page;
    };
    let ServerSettingsPage::Guild(mut settings) = page? else {
        return Err(anyhow::anyhow!("Discord didn't send the server's settings"));
    };
    let saved = discord
        .stepping_up(|| discord.save_vanity(guild, code.as_deref()))
        .await
        .map_err(|error| anyhow::anyhow!("the Custom Invite Link wasn't saved: {error}"))?;
    settings.vanity_code = saved.code;
    settings.vanity_uses = Some(saved.uses);
    Ok(ServerSettingsPage::Guild(settings))
}

/// Access, from the guild and its form for new members, asked while `gate`.
fn access_page(settings: &GuildSettings, gate: bool, form: &Value) -> ServerSettingsPage {
    let rules = membership::rules(form);
    ServerSettingsPage::Access(AccessSettings {
        way: settings.join_way(),
        rules_on: gate && !rules.is_empty(),
        questions: membership::questions(form),
        age_restricted: settings.age_restricted,
        rules,
    })
}

async fn access(discord: &Discord, guild: &str) -> anyhow::Result<ServerSettingsPage> {
    let (form, settings) = tokio::join!(discord.member_form(guild), discord.guild_settings(guild));
    let (form, settings) = (form?, guild_settings(settings?));
    Ok(access_page(&settings, settings.has(RULES_GATE), &form))
}

/// Saves what changed on Access: the content level, then the rules in the
/// form as Discord has it now, whose questions stay as they are.
async fn save_access(
    discord: &Discord,
    guild: &str,
    rules: Option<(bool, Vec<String>)>,
    age_restricted: Option<bool>,
) -> anyhow::Result<ServerSettingsPage> {
    let settings = match age_restricted {
        Some(on) => {
            let level = if on { AGE_RESTRICTED } else { 0 };
            let body = json!({"owner_configured_content_level": level});
            discord
                .stepping_up(|| discord.save_guild_settings(guild, &body))
                .await?
        }
        None => discord.guild_settings(guild).await?,
    };
    let settings = guild_settings(settings);
    let gate = settings.has(RULES_GATE);
    let Some((on, rules)) = rules else {
        let form = after_saving(LIST_AGAIN, || discord.member_form(guild)).await?;
        return Ok(access_page(&settings, gate, &form));
    };
    let form = discord
        .member_form(guild)
        .await
        .map_err(|error| anyhow::anyhow!("the server rules weren't saved: {error}"))?;
    // Its questions, asked of nobody while the form is off, would be asked
    // again with the rules.
    anyhow::ensure!(
        !on || gate || membership::questions(&form) == 0,
        "the server rules weren't saved: this server has an application form that's off, which they would turn on. Turn the rules on in Discord's app."
    );
    let body = membership::rules_body(&form, gate, on, &rules);
    let saved = discord
        .stepping_up(|| discord.save_member_form(guild, &body))
        .await
        .map_err(|error| anyhow::anyhow!("the server rules weren't saved: {error}"))?;
    Ok(access_page(
        &settings,
        body["enabled"].as_bool() == Some(true),
        &saved,
    ))
}

/// What Discord's client sends for Server Tag, for `PATCH
/// /guilds/{id}/profile`: the tag with its badge and colours (null for the
/// badge's own), or a null tag to take it off.
fn tag_body(tag: Option<&TagChange>) -> Value {
    match tag {
        Some(tag) => serde_json::json!({
            "tag": tag.tag,
            "badge": tag.badge,
            "badge_color_primary": tag.primary,
            "badge_color_secondary": tag.secondary,
        }),
        None => serde_json::json!({ "tag": null }),
    }
}

/// A server's settings as BACKCORD shows them.
pub(super) fn guild_settings(settings: DiscordSettings) -> GuildSettings {
    GuildSettings {
        system_channel: settings.system_channel,
        system_flags: settings.system_flags,
        default_notifications: settings.default_notifications,
        afk_channel: settings.afk_channel,
        afk_timeout: settings.afk_timeout,
        banner: settings.banner,
        splash: settings.splash,
        progress_bar: settings.progress_bar,
        premium_tier: settings.premium_tier,
        features: settings.features,
        verification_level: settings.verification_level,
        explicit_content_filter: settings.explicit_content_filter,
        mfa_level: settings.mfa_level,
        invites_paused_until: settings.invites_paused_until,
        dms_paused_until: settings.dms_paused_until,
        extra_emoji_slots: settings.extra_emoji_slots,
        safety_alerts_channel: settings.safety_alerts_channel,
        rules_channel: settings.rules_channel,
        updates_channel: settings.updates_channel,
        locale: settings.locale,
        description: settings.description,
        widget: None,
        vanity_code: settings.vanity_code,
        vanity_uses: None,
        official_color: settings.official_color,
        age_restricted: settings.age_restricted,
    }
}

/// What Discord's client sends for a change to Engagement or Boost Perks,
/// for `PATCH /guilds/{id}`: only what changed.
fn guild_body(change: &ServerSettingsChange) -> Value {
    let mut body = Map::new();
    let ServerSettingsChange::Guild {
        system_channel,
        system_flags,
        default_notifications,
        afk_channel,
        afk_timeout,
        banner,
        splash,
        progress_bar,
        verification_level,
        explicit_content_filter,
        widget: _,
        vanity: _,
    } = change
    else {
        return Value::Object(body);
    };
    if let Some(channel) = system_channel {
        body.insert("system_channel_id".into(), channel.as_deref().into());
    }
    if let Some(flags) = system_flags {
        body.insert("system_channel_flags".into(), (*flags).into());
    }
    if let Some(level) = default_notifications {
        body.insert("default_message_notifications".into(), (*level).into());
    }
    if let Some(channel) = afk_channel {
        body.insert("afk_channel_id".into(), channel.as_deref().into());
    }
    if let Some(seconds) = afk_timeout {
        body.insert("afk_timeout".into(), (*seconds).into());
    }
    if let Some(banner) = banner {
        body.insert("banner".into(), picture(banner));
    }
    if let Some(splash) = splash {
        body.insert("splash".into(), picture(splash));
    }
    if let Some(shown) = progress_bar {
        body.insert("premium_progress_bar_enabled".into(), (*shown).into());
    }
    if let Some(level) = verification_level {
        body.insert("verification_level".into(), (*level).into());
    }
    if let Some(level) = explicit_content_filter {
        body.insert("explicit_content_filter".into(), (*level).into());
    }
    Value::Object(body)
}

/// What Discord's client sends for a change to a server's profile, for
/// `PATCH /guilds/{id}/profile`: only what changed.
fn profile_body(change: &ServerSettingsChange) -> Value {
    let mut body = Map::new();
    let ServerSettingsChange::Profile {
        name,
        description,
        icon,
        banner,
        traits,
        visibility,
    } = change
    else {
        return Value::Object(body);
    };
    if let Some(name) = name {
        body.insert("name".into(), name.as_str().into());
    }
    if let Some(description) = description {
        body.insert("description".into(), description.as_str().into());
    }
    if let Some(icon) = icon {
        body.insert("icon".into(), picture(icon));
    }
    // A colour takes the place of a picture, which Discovery's servers may
    // have for a banner.
    if let Some(banner) = banner {
        body.insert("brand_color_primary".into(), banner.as_deref().into());
        body.insert("custom_banner".into(), Value::Null);
    }
    if let Some(traits) = traits {
        let traits: Vec<Value> = traits
            .iter()
            .enumerate()
            .map(|(position, one)| {
                serde_json::json!({
                    "emoji_id": one.emoji_id,
                    "emoji_name": one.emoji,
                    "emoji_animated": one.animated,
                    "label": one.label,
                    "position": position,
                })
            })
            .collect();
        body.insert("traits".into(), traits.into());
    }
    if let Some(visibility) = visibility {
        body.insert("visibility".into(), (*visibility).into());
    }
    Value::Object(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn a_save_whose_page_doesnt_come_isnt_told_as_refused() {
        let none = || async { Err::<(), _>(anyhow::anyhow!("no")) };
        let unread = after_saving(std::time::Duration::ZERO, none).await;
        assert_eq!(
            unsaved(&unread.unwrap_err()),
            "Discord saved the changes, but didn't send the page again."
        );
        assert_eq!(
            unsaved(&anyhow::anyhow!("no")),
            "Couldn't save the changes: no"
        );
    }

    #[test]
    fn a_profile_change_sends_only_what_changed() {
        let change = ServerSettingsChange::Profile {
            name: Some("Crew".into()),
            description: None,
            icon: Some(None),
            banner: None,
            traits: None,
            visibility: None,
        };
        assert_eq!(profile_body(&change), json!({"name": "Crew", "icon": null}));
        let change = ServerSettingsChange::Profile {
            name: None,
            description: None,
            icon: None,
            banner: Some(Some("#e81d1e".into())),
            traits: Some(vec![ServerTrait {
                emoji: Some("penguin".into()),
                label: "Chill".into(),
                ..Default::default()
            }]),
            visibility: Some(2),
        };
        assert_eq!(
            profile_body(&change),
            json!({
                "brand_color_primary": "#e81d1e",
                "custom_banner": null,
                "traits": [{"emoji_id": null, "emoji_name": "penguin",
                            "emoji_animated": false, "label": "Chill", "position": 0}],
                "visibility": 2,
            })
        );
    }

    #[test]
    fn a_tag_goes_whole_or_comes_off() {
        let tag = TagChange {
            tag: "CREW".into(),
            badge: 21,
            primary: Some("#ff1c90".into()),
            secondary: Some("#ff7fc0".into()),
        };
        assert_eq!(
            tag_body(Some(&tag)),
            json!({"tag": "CREW", "badge": 21, "badge_color_primary": "#ff1c90",
                   "badge_color_secondary": "#ff7fc0"})
        );
        let plain = TagChange {
            primary: None,
            secondary: None,
            ..tag
        };
        assert_eq!(
            tag_body(Some(&plain)),
            json!({"tag": "CREW", "badge": 21, "badge_color_primary": null,
                   "badge_color_secondary": null})
        );
        assert_eq!(tag_body(None), json!({"tag": null}));
    }

    #[test]
    fn a_guild_change_sends_only_what_changed() {
        let change = ServerSettingsChange::Guild {
            system_channel: Some(None),
            system_flags: Some(5),
            default_notifications: None,
            afk_channel: Some(Some("14".into())),
            afk_timeout: None,
            banner: None,
            splash: None,
            progress_bar: Some(true),
            verification_level: Some(2),
            explicit_content_filter: None,
            widget: None,
            vanity: Some(None),
        };
        assert_eq!(
            guild_body(&change),
            json!({"system_channel_id": null, "system_channel_flags": 5,
                   "afk_channel_id": "14", "premium_progress_bar_enabled": true,
                   "verification_level": 2})
        );
    }
}
