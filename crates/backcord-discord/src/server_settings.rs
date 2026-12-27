//! A Discord server's settings, as its Server Settings pages show them,
//! read from Discord's answers. Each page's are fetched when it opens and
//! dropped when it closes; see "Server settings" in docs/discord/server-settings.md.

use serde_json::Value;

use crate::ready;

/// A server's profile, as Server Profile shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerProfile {
    pub name: String,
    pub description: String,
    /// The address of its icon, when it has one.
    pub icon: Option<String>,
    /// Its banner's colour, `#rrggbb`; none for its icon's.
    pub banner: Option<String>,
    pub traits: Vec<ServerTrait>,
    /// Who sees the profile: 1 anyone, 2 members, 3 anyone, recruiting.
    pub visibility: Option<u8>,
    /// Listed in Server Discovery, which keeps the profile public.
    pub discoverable: bool,
    pub members: Option<u64>,
    pub online: Option<u64>,
    /// When the server was made, in Unix milliseconds.
    pub created_ms: u64,
}

/// A trait of a server's profile: an emoji, a custom one by id or a Unicode
/// one by its shortcode's name, and its words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerTrait {
    pub emoji_id: Option<String>,
    pub emoji: Option<String>,
    pub animated: bool,
    pub label: String,
}

/// A server's profile from `GET /guilds/{id}/profile`.
pub fn parse_profile(guild: &str, profile: &Value) -> ServerProfile {
    ServerProfile {
        name: profile["name"].as_str().unwrap_or_default().to_owned(),
        description: profile["description"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        icon: profile["icon_hash"]
            .as_str()
            .map(|hash| ready::server_icon(guild, hash)),
        banner: profile["brand_color_primary"].as_str().map(str::to_owned),
        traits: profile["traits"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|one| one["label"].as_str().is_some_and(|label| !label.is_empty()))
            .map(|one| ServerTrait {
                emoji_id: one["emoji_id"].as_str().map(str::to_owned),
                emoji: one["emoji_name"].as_str().map(str::to_owned),
                animated: one["emoji_animated"].as_bool().unwrap_or(false),
                label: one["label"].as_str().unwrap_or_default().to_owned(),
            })
            .collect(),
        visibility: profile["visibility"]
            .as_u64()
            .and_then(|visibility| u8::try_from(visibility).ok()),
        discoverable: profile["features"]
            .as_array()
            .is_some_and(|features| features.iter().any(|feature| feature == "DISCOVERABLE")),
        members: profile["member_count"].as_u64(),
        online: profile["online_count"].as_u64(),
        created_ms: crate::message::snowflake_ms(guild),
    }
}

/// A server's Server Tag, as its settings' page shows it, from `GET
/// /guilds/{id}/profile`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerTag {
    /// Its letters, 2 to 4, or none while it has no tag.
    pub tag: Option<String>,
    /// Discord's badge type, 0 for the sword.
    pub badge: u8,
    /// The badge's two colours, as `#rrggbb`.
    pub primary: Option<String>,
    pub secondary: Option<String>,
    /// The address of the badge's picture, as Discord drew it.
    pub badge_url: Option<String>,
    /// The server's profile is private (`visibility` 2).
    pub private: bool,
}

/// A server's tag from its profile.
pub fn parse_tag(guild: &str, profile: &Value) -> ServerTag {
    let text = |key: &str| {
        profile[key]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    ServerTag {
        tag: text("tag"),
        badge: profile["badge"]
            .as_u64()
            .map_or(0, |badge| u8::try_from(badge).unwrap_or(0)),
        primary: text("badge_color_primary"),
        secondary: text("badge_color_secondary"),
        badge_url: profile["badge_hash"]
            .as_str()
            .map(|hash| ready::guild_tag_badge(guild, hash)),
        private: profile["visibility"].as_u64() == Some(2),
    }
}

/// A server's Custom Invite Link, from `GET /guilds/{id}/vanity-url`: its
/// code, if set, and how many have joined by it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vanity {
    pub code: Option<String>,
    pub uses: u64,
}

pub fn parse_vanity(answer: &Value) -> Vanity {
    Vanity {
        code: answer["code"]
            .as_str()
            .filter(|code| !code.is_empty())
            .map(str::to_owned),
        uses: answer["uses"].as_u64().unwrap_or_default(),
    }
}

/// What a server's Engagement and Boost Perks pages show, from `GET
/// /guilds/{id}` or a GUILD_UPDATE.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildSettings {
    /// The channel system messages go to, by id.
    pub system_channel: Option<String>,
    /// Which system messages Discord leaves out: Discord's
    /// `system_channel_flags`, each bit suppressing one.
    pub system_flags: u64,
    /// Whether members who set nothing are notified of every message: 0,
    /// or only of mentions: 1.
    pub default_notifications: u8,
    /// The voice channel idle members move to, by id, and after how many
    /// seconds.
    pub afk_channel: Option<String>,
    pub afk_timeout: u32,
    /// The addresses of its banner and invite background, when set.
    pub banner: Option<String>,
    pub splash: Option<String>,
    pub progress_bar: bool,
    /// Its boost level, 0 to 3, and Discord's features, which the level
    /// unlocks, such as `BANNER`.
    pub premium_tier: u8,
    pub features: Vec<String>,
    /// What Safety Setup sets: what members must have done before they
    /// may talk, 0 none to 4 a verified phone; whose images Discord
    /// filters, 0 no one, 1 those without roles, 2 everyone; and whether
    /// moderators need two-factor authentication, 1, or not, 0.
    pub verification_level: u8,
    pub explicit_content_filter: u8,
    pub mfa_level: u8,
    /// When its paused invites and DMs resume, in Unix seconds, from its
    /// `incidents_data`.
    pub invites_paused_until: Option<u64>,
    pub dms_paused_until: Option<u64>,
    /// The emoji slots its boosts add to each kind's 50, from its
    /// `premium_features`, when Discord sends them.
    pub extra_emoji_slots: Option<u16>,
    /// The text channel Activity Alerts go to: its
    /// `safety_alerts_channel_id`.
    pub safety_alerts_channel: Option<String>,
    /// A Community server's `rules_channel_id`,
    /// `public_updates_channel_id` and `preferred_locale`.
    pub rules_channel: Option<String>,
    pub updates_channel: Option<String>,
    pub locale: String,
    /// Its `description`, which its invites' embeds show.
    pub description: String,
    /// Its Custom Invite Link's code, from `vanity_url_code`.
    pub vanity_code: Option<String>,
    /// The colour its official messages show in (`official_message_color`,
    /// 0xrrggbb); none while Discord's client default applies.
    pub official_color: Option<u32>,
    /// Age-restricted as a whole: its `owner_configured_content_level`, or
    /// without one its `nsfw_level`, is 3.
    pub age_restricted: bool,
}

impl GuildSettings {
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|known| known == feature)
    }
}

/// A server's settings from its guild object, whose fields come at its top
/// or, as READY has them, under `properties`.
pub fn parse_guild(guild: &Value) -> GuildSettings {
    let id = guild["id"].as_str().unwrap_or_default();
    let field = |key: &str| match &guild[key] {
        Value::Null => &guild["properties"][key],
        found => found,
    };
    let text = |key: &str| field(key).as_str().map(str::to_owned);
    let incidents = parse_incidents(field("incidents_data"));
    GuildSettings {
        system_channel: text("system_channel_id"),
        system_flags: field("system_channel_flags").as_u64().unwrap_or_default(),
        default_notifications: field("default_message_notifications")
            .as_u64()
            .unwrap_or_default() as u8,
        afk_channel: text("afk_channel_id"),
        afk_timeout: field("afk_timeout").as_u64().unwrap_or(300) as u32,
        banner: field("banner").as_str().map(|hash| ready::banner(id, hash)),
        splash: field("splash").as_str().map(|hash| ready::splash(id, hash)),
        progress_bar: field("premium_progress_bar_enabled")
            .as_bool()
            .unwrap_or_default(),
        premium_tier: field("premium_tier").as_u64().unwrap_or_default() as u8,
        features: field("features")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|feature| Some(feature.as_str()?.to_owned()))
            .collect(),
        verification_level: field("verification_level").as_u64().unwrap_or_default() as u8,
        explicit_content_filter: field("explicit_content_filter")
            .as_u64()
            .unwrap_or_default() as u8,
        mfa_level: field("mfa_level").as_u64().unwrap_or_default() as u8,
        invites_paused_until: incidents.0,
        dms_paused_until: incidents.1,
        extra_emoji_slots: field("premium_features")["additional_emoji_slots"]
            .as_u64()
            .map(|slots| u16::try_from(slots).unwrap_or(u16::MAX)),
        safety_alerts_channel: text("safety_alerts_channel_id"),
        rules_channel: text("rules_channel_id"),
        updates_channel: text("public_updates_channel_id"),
        locale: text("preferred_locale").unwrap_or_else(|| "en-US".to_owned()),
        description: text("description").unwrap_or_default(),
        vanity_code: text("vanity_url_code").filter(|code| !code.is_empty()),
        official_color: field("official_message_color")
            .as_u64()
            .and_then(|color| u32::try_from(color).ok()),
        age_restricted: field("owner_configured_content_level")
            .as_u64()
            .or_else(|| field("nsfw_level").as_u64())
            == Some(AGE_RESTRICTED),
    }
}

/// Discord's content level for an age-restricted server.
pub const AGE_RESTRICTED: u64 = 3;

/// When a server's paused invites and DMs resume, in Unix seconds, from
/// its `incidents_data`.
pub fn parse_incidents(incidents: &Value) -> (Option<u64>, Option<u64>) {
    let until = |key: &str| {
        incidents[key]
            .as_str()
            .and_then(crate::message::iso_ms)
            .map(|ms| ms / 1000)
    };
    (until("invites_disabled_until"), until("dms_disabled_until"))
}

/// An invite to a server, as Invites in its settings lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Invite {
    pub code: String,
    pub inviter: Option<BannedUser>,
    /// The channel it leads to, by id and name.
    pub channel: Option<(String, String)>,
    pub uses: u64,
    /// Its limit, 0 for none.
    pub max_uses: u64,
    /// When it expires, in Unix seconds; none for never.
    pub expires: Option<u64>,
    /// The roles it gives, by id.
    pub roles: Vec<String>,
    /// It skips join applications: Discord's `IS_APPLICATION_BYPASS` flag.
    pub bypass: bool,
}

/// An invite from `GET /guilds/{id}/invites`.
pub fn parse_invite(invite: &Value) -> Option<Invite> {
    let created = invite["created_at"]
        .as_str()
        .and_then(crate::message::iso_ms)
        .unwrap_or_default()
        / 1000;
    let max_age = invite["max_age"].as_u64().unwrap_or_default();
    Some(Invite {
        code: invite["code"].as_str()?.to_owned(),
        inviter: parse_banned_user(&invite["inviter"]),
        channel: invite["channel"]["id"].as_str().map(|id| {
            let name = invite["channel"]["name"].as_str().unwrap_or_default();
            (id.to_owned(), name.to_owned())
        }),
        uses: invite["uses"].as_u64().unwrap_or_default(),
        max_uses: invite["max_uses"].as_u64().unwrap_or_default(),
        expires: (max_age > 0).then_some(created + max_age),
        // Ids, or role objects.
        roles: invite["roles"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|role| role.as_str().or_else(|| role["id"].as_str()))
            .map(str::to_owned)
            .collect(),
        bypass: invite["flags"].as_u64().unwrap_or_default() & INVITE_BYPASS != 0,
    })
}

/// Discord's invite flag for an invite that skips join applications.
const INVITE_BYPASS: u64 = 1 << 3;

/// A member as Members' search finds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoundMember {
    pub user: BannedUser,
    pub nick: Option<String>,
    pub roles: Vec<String>,
    /// When they joined the server, in Unix milliseconds.
    pub joined_at: u64,
    /// Until when they're timed out, and when Discord last saw them send
    /// unusual DMs, in Unix milliseconds; 0 for neither.
    pub timed_out_until: u64,
    pub unusual_dms_until: u64,
    /// Discord's member `flags`, which mark a quarantined name.
    pub flags: u64,
    /// They haven't agreed to the server's rules yet.
    pub pending: bool,
    /// Discord flagged the account for spam.
    pub spammer: bool,
    /// A bot's account, which can't be given a server.
    pub bot: bool,
    /// How they joined: Discord's `join_source_type`, the invite's code,
    /// and an integration's type.
    pub join_source: u8,
    pub invite_code: Option<String>,
    pub integration: Option<String>,
}

/// Discord's user flag for an account it suspects of spam.
const SPAMMER: u64 = 1 << 20;

/// The members of a `members-search` answer, and how many match in all.
pub fn parse_members_search(found: &Value) -> (Vec<FoundMember>, Option<u64>) {
    let time = |value: &Value| {
        value
            .as_str()
            .and_then(crate::message::iso_ms)
            .unwrap_or_default()
    };
    let members = found["members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|found| {
            let member = &found["member"];
            let user = &member["user"];
            let user_flags = user["public_flags"]
                .as_u64()
                .or_else(|| user["flags"].as_u64())
                .unwrap_or_default();
            Some(FoundMember {
                user: parse_banned_user(user)?,
                nick: member["nick"]
                    .as_str()
                    .filter(|nick| !nick.is_empty())
                    .map(str::to_owned),
                roles: member["roles"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|role| Some(role.as_str()?.to_owned()))
                    .collect(),
                joined_at: time(&member["joined_at"]),
                timed_out_until: time(&member["communication_disabled_until"]),
                unusual_dms_until: time(&member["unusual_dm_activity_until"]),
                flags: member["flags"].as_u64().unwrap_or_default(),
                pending: member["pending"].as_bool().unwrap_or_default(),
                spammer: user_flags & SPAMMER != 0,
                bot: user["bot"].as_bool().unwrap_or_default(),
                join_source: found["join_source_type"].as_u64().unwrap_or_default() as u8,
                invite_code: found["source_invite_code"].as_str().map(str::to_owned),
                integration: found["integration_type"].as_str().map(str::to_owned),
            })
        })
        .collect();
    (members, found["total_result_count"].as_u64())
}

/// Someone banned from a server, as Bans lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ban {
    pub user: BannedUser,
    /// Why, as the moderator gave it; none from a GUILD_BAN_ADD.
    pub reason: Option<String>,
}

/// A banned user, as the ban gives them: banned users may share no server
/// with this account, so their names aren't learned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BannedUser {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    /// The address of their avatar, or Discord's default one.
    pub avatar: String,
}

/// A ban from `GET /guilds/{id}/bans`, its search, or a GUILD_BAN_ADD,
/// whose `user` Discord's client needs; one without is skipped.
pub fn parse_ban(ban: &Value) -> Option<Ban> {
    Some(Ban {
        user: parse_banned_user(&ban["user"])?,
        reason: ban["reason"]
            .as_str()
            .filter(|reason| !reason.is_empty())
            .map(str::to_owned),
    })
}

/// The audit log's action for a ban given.
pub const BAN_GIVEN: u16 = 22;

/// Whether a user's ban, as Discord has it now, is the one `me` gave with
/// `reason`: the same reason, and the last ban of theirs in the audit log,
/// where it can be read, by `me`.
pub fn ban_is_own(ban: &Value, log: Option<&Value>, me: &str, reason: &str) -> bool {
    ban["reason"].as_str().unwrap_or_default().trim() == reason
        && log.is_none_or(|log| log["audit_log_entries"][0]["user_id"].as_str() == Some(me))
}

/// A user object, as a ban carries it.
pub fn parse_banned_user(user: &Value) -> Option<BannedUser> {
    let id = user["id"].as_str()?;
    Some(BannedUser {
        id: id.to_owned(),
        username: user["username"].as_str().unwrap_or_default().to_owned(),
        global_name: user["global_name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
        avatar: ready::avatar(id, user["avatar"].as_str()),
    })
}

/// A server's custom emoji, as Emoji in its settings lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildEmoji {
    pub id: String,
    pub name: String,
    pub animated: bool,
    /// A server that lost boosts keeps emoji it no longer has room for,
    /// unavailable.
    pub available: bool,
    /// Who uploaded it, which `GET /guilds/{id}/emojis` says and the
    /// gateway doesn't.
    pub user: Option<BannedUser>,
}

/// An emoji from `GET /guilds/{id}/emojis` or its `POST`.
pub fn parse_emoji(emoji: &Value) -> Option<GuildEmoji> {
    Some(GuildEmoji {
        id: emoji["id"].as_str()?.to_owned(),
        name: emoji["name"].as_str()?.to_owned(),
        animated: emoji["animated"].as_bool().unwrap_or_default(),
        available: emoji["available"].as_bool().unwrap_or(true),
        user: parse_banned_user(&emoji["user"]),
    })
}

/// A server's sticker, as Stickers in its settings lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildSticker {
    pub id: String,
    pub name: String,
    /// Its related emoji: a Unicode emoji, or a custom emoji's id.
    pub tags: String,
    pub description: String,
    /// Discord's `format_type`: 1 PNG, 2 APNG, 3 Lottie, 4 GIF.
    pub format: u8,
    pub available: bool,
    /// Who uploaded it: a user, or, as the gateway has it, only an id.
    pub user: Option<BannedUser>,
    pub user_id: Option<String>,
}

/// A sticker from `GET /guilds/{id}/stickers`, its `POST` or `PATCH`, or
/// GUILD_STICKERS_UPDATE.
pub fn parse_sticker(sticker: &Value) -> Option<GuildSticker> {
    let user = parse_banned_user(&sticker["user"]);
    Some(GuildSticker {
        id: sticker["id"].as_str()?.to_owned(),
        name: sticker["name"].as_str()?.to_owned(),
        tags: sticker["tags"].as_str().unwrap_or_default().to_owned(),
        description: sticker["description"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        format: sticker["format_type"].as_u64().unwrap_or(1) as u8,
        available: sticker["available"].as_bool().unwrap_or(true),
        user_id: user
            .as_ref()
            .map(|user| user.id.clone())
            .or_else(|| sticker["user_id"].as_str().map(str::to_owned)),
        user,
    })
}

/// One of a Linked Role's requirements: a connection of a kind, or an
/// app's, with a test on what it says of the member when there is one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleRequirement {
    /// The connection's kind, as `connection_type` names it ("twitch").
    pub connection: String,
    /// The app whose connection it is, for an app's requirement.
    pub application: Option<String>,
    /// The connection's field tested, its operator (1–8, as Discord's role
    /// connection metadata types number them) and the value.
    pub field: Option<String>,
    pub operator: Option<u8>,
    pub value: Option<String>,
}

/// A role's requirements as Discord sends them: groups, of which a member
/// meets any one in full.
pub fn role_requirements(answer: &Value) -> Vec<Vec<RoleRequirement>> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .map(|group| {
            group
                .as_array()
                .into_iter()
                .flatten()
                .map(|found| RoleRequirement {
                    connection: found["connection_type"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    application: found["application_id"].as_str().map(str::to_owned),
                    field: found["connection_metadata_field"]
                        .as_str()
                        .filter(|field| !field.is_empty())
                        .map(str::to_owned),
                    operator: found["operator"]
                        .as_u64()
                        .and_then(|op| u8::try_from(op).ok()),
                    value: match &found["value"] {
                        Value::String(value) => Some(value.clone()),
                        Value::Null => None,
                        other => Some(other.to_string()),
                    },
                })
                .collect::<Vec<_>>()
        })
        .filter(|group| !group.is_empty())
        .collect()
}

/// A role in full, as Roles in a server's settings shows and edits it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Role {
    pub id: String,
    pub name: String,
    pub permissions: u64,
    /// Higher roles list first; @everyone is 0.
    pub position: i64,
    /// Its colour, 0 for none, and a gradient's second and third, which
    /// BACKCORD keeps as they are.
    pub color: u32,
    pub secondary_color: Option<u32>,
    pub tertiary_color: Option<u32>,
    /// Listed apart from online members.
    pub hoist: bool,
    pub mentionable: bool,
    /// What gives the role, when not people: a bot, an integration or
    /// boosting. Nobody grants it by hand.
    pub managed: Option<Managed>,
    /// Its icon's address, or a Unicode emoji in its place.
    pub icon: Option<String>,
    pub unicode_emoji: Option<String>,
}

/// What manages a role, from its `tags`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Managed {
    Bot,
    Booster,
    Integration,
}

/// A role object from `GET /guilds/{id}/roles` or a GUILD_ROLE_* event.
pub fn parse_role(role: &Value) -> Option<Role> {
    let id = role["id"].as_str()?.to_owned();
    let tags = &role["tags"];
    let managed = role["managed"].as_bool().unwrap_or_default().then(|| {
        if tags.get("bot_id").is_some() {
            Managed::Bot
        } else if tags.get("premium_subscriber").is_some() {
            Managed::Booster
        } else {
            Managed::Integration
        }
    });
    let colors = &role["colors"];
    let color = |key: &str| colors[key].as_u64().map(|color| color as u32);
    Some(Role {
        name: role["name"].as_str().unwrap_or_default().to_owned(),
        permissions: role["permissions"]
            .as_str()
            .and_then(|bits| bits.parse().ok())
            .unwrap_or_default(),
        position: role["position"].as_i64().unwrap_or_default(),
        color: color("primary_color")
            .or_else(|| role["color"].as_u64().map(|color| color as u32))
            .unwrap_or_default(),
        secondary_color: color("secondary_color"),
        tertiary_color: color("tertiary_color"),
        hoist: role["hoist"].as_bool().unwrap_or_default(),
        mentionable: role["mentionable"].as_bool().unwrap_or_default(),
        managed,
        icon: role["icon"]
            .as_str()
            .map(|hash| ready::role_icon(&id, hash)),
        unicode_emoji: role["unicode_emoji"]
            .as_str()
            .filter(|emoji| !emoji.is_empty())
            .map(str::to_owned),
        id,
    })
}

/// What Roles shows: a server's roles, how many members hold each, and
/// the boost level and features that decide what a role may have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roles {
    /// Highest first, @everyone last.
    pub roles: Vec<Role>,
    /// By role id; @everyone isn't counted.
    pub counts: std::collections::HashMap<String, u64>,
    pub premium_tier: u8,
    pub features: Vec<String>,
}

/// Roles from a server's guild object and Discord's member counts.
pub fn parse_roles_page(guild: &Value, counts: &Value) -> Roles {
    let settings = parse_guild(guild);
    Roles {
        roles: parse_roles(&guild["roles"]),
        counts: counts
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(role, count)| Some((role.clone(), count.as_u64()?)))
            .collect(),
        premium_tier: settings.premium_tier,
        features: settings.features,
    }
}

/// A server's roles, highest first, @everyone last, as Roles lists them.
pub fn parse_roles(roles: &Value) -> Vec<Role> {
    let mut roles: Vec<Role> = roles
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_role)
        .collect();
    roles.sort_by(|a, b| b.position.cmp(&a.position).then(a.id.cmp(&b.id)));
    roles
}

/// An app added to a server, as Integrations' Bots and Apps lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerApp {
    /// The integration's id, which Remove App deletes.
    pub id: String,
    /// The application's id, which its commands' permissions are under.
    pub application: String,
    pub name: String,
    /// Its icon's address.
    pub icon: Option<String>,
    /// Who added it, by the name Discord shows.
    pub added_by: Option<String>,
    /// When it was added, in Unix milliseconds, from the integration's id.
    pub added_ms: u64,
    /// The OAuth2 scopes it was added with.
    pub scopes: Vec<String>,
    /// What its bot's role allows; none when it has no bot in the server.
    pub permissions: Option<u64>,
}

/// The apps among a server's integrations (`GET /guilds/{id}/integrations`),
/// oldest first, each with the permissions of the role Discord made for its
/// bot, from the guild's roles (`GET /guilds/{id}`). Twitch's and YouTube's
/// aren't apps.
pub fn parse_apps(integrations: &Value, guild: &Value) -> Vec<ServerApp> {
    let roles = guild["roles"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut apps: Vec<ServerApp> = integrations
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|integration| integration["type"].as_str() == Some("discord"))
        .filter_map(|integration| {
            let id = integration["id"].as_str()?.to_owned();
            let application = &integration["application"];
            let app = application["id"].as_str()?;
            let user = &integration["user"];
            let permissions = application["bot"]["id"].as_str().map(|bot| {
                roles
                    .iter()
                    .find(|role| role["tags"]["bot_id"].as_str() == Some(bot))
                    .and_then(|role| role["permissions"].as_str()?.parse().ok())
                    .unwrap_or_default()
            });
            Some(ServerApp {
                application: app.to_owned(),
                added_ms: id
                    .parse::<u64>()
                    .map(|id| (id >> 22) + 1_420_070_400_000)
                    .unwrap_or_default(),
                name: application["name"]
                    .as_str()
                    .or_else(|| integration["name"].as_str())
                    .unwrap_or_default()
                    .to_owned(),
                icon: application["icon"]
                    .as_str()
                    .map(|icon| format!("{}/app-icons/{app}/{icon}.png?size=64", ready::cdn())),
                added_by: user["global_name"]
                    .as_str()
                    .or_else(|| user["username"].as_str())
                    .map(str::to_owned),
                scopes: integration["scopes"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|scope| scope.as_str().map(str::to_owned))
                    .collect(),
                permissions,
                id,
            })
        })
        .collect();
    apps.sort_by_key(|app| app.id.parse::<u64>().unwrap_or_default());
    apps
}

/// One permission an app's command, or all of its app's, gives a role, a
/// member or a channel in a server: Discord's application command
/// permission. See Command Permissions in docs/discord/server-settings.md.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOverwrite {
    /// The role, user or channel; the server's id for @everyone, and its
    /// id less one for all channels.
    pub id: String,
    /// 1 for a role, 2 for a user, 3 for a channel.
    pub kind: u8,
    pub allowed: bool,
}

/// A command an app has in a server, as Command Permissions lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppCommand {
    pub id: String,
    pub name: String,
    pub description: String,
    /// 1 for a slash command, 2 for a user's, 3 for a message's.
    pub kind: u8,
    /// What members need to hold to use it unless overridden.
    pub required: Option<u64>,
}

/// What Command Permissions shows of one app: its commands, who may use
/// them where (by command id; the app's id is all of its commands'), and
/// the server's roles to pick from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppCommands {
    pub commands: Vec<AppCommand>,
    pub overwrites: Vec<(String, Vec<CommandOverwrite>)>,
    /// The server's roles, highest first, with their ids, names and
    /// positions.
    pub roles: Vec<(String, String, i64)>,
}

/// `GET /applications/{app}/guilds/{guild}/commands/permissions`'s
/// entries, each `{id, permissions: [{id, type, permission}]}`.
pub fn parse_command_permissions(list: &Value) -> Vec<(String, Vec<CommandOverwrite>)> {
    list.as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            let id = entry["id"].as_str()?.to_owned();
            let overwrites = entry["permissions"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter_map(|overwrite| {
                    Some(CommandOverwrite {
                        id: overwrite["id"].as_str()?.to_owned(),
                        kind: u8::try_from(overwrite["type"].as_u64()?).ok()?,
                        allowed: overwrite["permission"].as_bool()?,
                    })
                })
                .collect();
            Some((id, overwrites))
        })
        .collect()
}

/// `app`'s commands in a server's index, in its order; a subcommand isn't
/// a command of its own.
pub fn parse_app_commands(
    commands: &[std::sync::Arc<crate::commands::Command>],
    app: &str,
) -> Vec<AppCommand> {
    commands
        .iter()
        .filter(|command| command.application_id == app)
        .map(|command| AppCommand {
            id: command.id.clone(),
            name: command.name.clone(),
            description: command.description.clone(),
            kind: command.kind,
            required: command
                .default_member_permissions
                .as_deref()
                .and_then(|bits| bits.parse().ok()),
        })
        .collect()
}

/// A guild's roles for Command Permissions' picker: highest first,
/// @everyone and the roles Discord manages for bots left out.
pub fn parse_pickable_roles(guild: &Value) -> Vec<(String, String, i64)> {
    let mut roles: Vec<(i64, String, String)> = guild["roles"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|role| role["id"] != guild["id"])
        .filter_map(|role| {
            Some((
                role["position"].as_i64().unwrap_or_default(),
                role["id"].as_str()?.to_owned(),
                role["name"].as_str()?.to_owned(),
            ))
        })
        .collect();
    roles.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    roles
        .into_iter()
        .map(|(position, id, name)| (id, name, position))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_ban_is_ones_own_by_its_reason_and_moderator() {
        let ban = json!({"user": {"id": "4"}, "reason": "spam"});
        let by = |id: &str| json!({"audit_log_entries": [{"user_id": id}, {"user_id": "1"}]});
        assert!(ban_is_own(&ban, Some(&by("1")), "1", "spam"));
        assert!(!ban_is_own(&ban, Some(&by("2")), "1", "spam"), "another's");
        assert!(!ban_is_own(&ban, Some(&by("1")), "1", ""), "another reason");
        let empty = json!({"audit_log_entries": []});
        assert!(!ban_is_own(&ban, Some(&empty), "1", "spam"), "nobody says");
        assert!(ban_is_own(&ban, None, "1", "spam"), "the log can't be read");
        let none = json!({"user": {"id": "4"}, "reason": null});
        assert!(ban_is_own(&none, None, "1", "") && !ban_is_own(&none, None, "1", "spam"));
    }

    #[test]
    fn apps_come_with_their_bots_permissions() {
        let apps = parse_apps(
            &json!([
                {"id": "4194304000", "type": "discord", "name": "Notes",
                 "application": {"id": "8", "name": "Notes", "icon": null},
                 "scopes": ["applications.commands"]},
                {"id": "1", "type": "twitch", "name": "Streamer"},
                {"id": "4194304", "type": "discord", "name": "Status Bot",
                 "application": {"id": "7", "name": "Status Bot", "icon": "abc", "bot": {"id": "70"}},
                 "scopes": ["bot", "applications.commands"],
                 "user": {"id": "1", "username": "bob", "global_name": "Bob"}},
            ]),
            &json!({"roles": [
                {"id": "2", "name": "Status Bot", "permissions": "2048", "managed": true,
                 "tags": {"bot_id": "70"}},
            ]}),
        );
        assert_eq!(apps.len(), 2, "Twitch isn't an app");
        assert_eq!(
            (
                apps[0].name.as_str(),
                apps[0].added_by.as_deref(),
                apps[0].permissions
            ),
            ("Status Bot", Some("Bob"), Some(2048))
        );
        assert_eq!(apps[0].added_ms, 1_420_070_400_001);
        assert!(
            apps[0]
                .icon
                .as_deref()
                .is_some_and(|icon| icon.contains("/app-icons/7/abc.png"))
        );
        assert_eq!(apps[0].scopes, ["bot", "applications.commands"]);
        assert_eq!(
            (apps[1].permissions, apps[1].icon.as_ref()),
            (None, None),
            "no bot"
        );
    }

    #[test]
    fn a_servers_tag_and_custom_invite_link_read_as_discord_sends_them() {
        let tag = parse_tag(
            "9",
            &json!({"tag": "BUG", "badge": 6, "badge_color_primary": "#32a070",
                    "badge_color_secondary": "#57b59e", "badge_hash": "abc"}),
        );
        assert_eq!(tag.tag.as_deref(), Some("BUG"));
        assert_eq!(tag.badge, 6);
        assert_eq!(tag.primary.as_deref(), Some("#32a070"));
        assert!(
            tag.badge_url
                .unwrap()
                .ends_with("/clan-badges/9/abc.png?size=32")
        );
        assert_eq!(parse_tag("9", &json!({"tag": null})), ServerTag::default());
        let vanity = parse_vanity(&json!({"code": "crew", "uses": 12}));
        assert_eq!((vanity.code.as_deref(), vanity.uses), (Some("crew"), 12));
        assert_eq!(parse_vanity(&json!({"code": null, "uses": 0})).code, None);
        let guild = parse_guild(&json!({"id": "9", "vanity_url_code": "crew"}));
        assert_eq!(guild.vanity_code.as_deref(), Some("crew"));
        assert_eq!(guild.official_color, None);
        let guild =
            parse_guild(&json!({"id": "9", "properties": {"official_message_color": 14692400}}));
        assert_eq!(guild.official_color, Some(0xe0_30_30));
        // The owner's choice goes before what Discord works out.
        assert!(!guild.age_restricted);
        assert!(parse_guild(&json!({"id": "9", "nsfw_level": 3})).age_restricted);
        let chosen = json!({"id": "9", "nsfw_level": 3, "owner_configured_content_level": 0});
        assert!(!parse_guild(&chosen).age_restricted);
    }

    #[test]
    fn a_roles_requirements_come_in_their_groups() {
        let groups = role_requirements(&json!([
            [
                {"connection_type": "twitch", "connection_metadata_field": "account_age",
                 "operator": 2, "value": "30", "application_id": null},
                {"connection_type": "steam", "connection_metadata_field": null,
                 "operator": null, "value": null},
            ],
            [],
            [{"connection_type": "", "application_id": "77", "connection_metadata_field": "level",
              "operator": 3, "value": 5}],
        ]));
        assert_eq!(groups.len(), 2, "an empty group is none");
        assert_eq!(groups[0][0].field.as_deref(), Some("account_age"));
        assert_eq!(groups[0][0].operator, Some(2));
        assert_eq!(groups[0][1].field, None);
        assert_eq!(groups[1][0].application.as_deref(), Some("77"));
        assert_eq!(groups[1][0].value.as_deref(), Some("5"));
    }

    #[test]
    fn roles_read_highest_first_with_what_manages_them() {
        let roles = parse_roles(&json!([
            {"id": "1", "name": "@everyone", "permissions": "1024", "position": 0, "color": 0},
            {"id": "3", "name": "Bot", "position": 2, "managed": true, "tags": {"bot_id": "9"},
             "colors": {"primary_color": 255, "secondary_color": 65280, "tertiary_color": null}},
            {"id": "2", "name": "Mods", "permissions": "8192", "position": 1, "color": 3447003,
             "hoist": true, "icon": "abc", "unicode_emoji": ""},
        ]));
        let ids: Vec<&str> = roles.iter().map(|role| role.id.as_str()).collect();
        assert_eq!(ids, ["3", "2", "1"]);
        assert_eq!(roles[0].managed, Some(Managed::Bot));
        assert_eq!(
            (
                roles[0].color,
                roles[0].secondary_color,
                roles[0].tertiary_color
            ),
            (255, Some(65280), None)
        );
        assert_eq!((roles[1].permissions, roles[1].color), (8192, 3447003));
        assert!(roles[1].hoist && roles[1].unicode_emoji.is_none());
        assert!(
            roles[1]
                .icon
                .as_deref()
                .unwrap()
                .contains("/role-icons/2/abc.webp")
        );
    }

    #[test]
    fn a_profile_reads_as_server_profile_shows_it() {
        let profile = parse_profile(
            "1",
            &json!({"id": "1", "name": "Crew", "icon_hash": "abc", "description": null}),
        );
        assert_eq!(profile.name, "Crew");
        assert_eq!(profile.description, "");
        assert!(
            profile
                .icon
                .unwrap()
                .ends_with("/icons/1/abc.webp?size=128")
        );
    }

    #[test]
    fn a_guild_reads_from_its_top_or_its_properties() {
        let settings = parse_guild(&json!({"id": "1", "properties": {
            "system_channel_id": "11", "system_channel_flags": 5,
            "default_message_notifications": 1, "afk_channel_id": null,
            "afk_timeout": 900, "banner": "b", "splash": null,
            "premium_progress_bar_enabled": true, "premium_tier": 2,
            "features": ["BANNER", "INVITE_SPLASH"],
        }}));
        assert_eq!(settings.system_channel.as_deref(), Some("11"));
        assert_eq!(
            (settings.system_flags, settings.default_notifications),
            (5, 1)
        );
        assert_eq!(
            (settings.afk_channel.as_deref(), settings.afk_timeout),
            (None, 900)
        );
        assert!(
            settings
                .banner
                .as_deref()
                .unwrap()
                .ends_with("/banners/1/b.webp?size=600")
        );
        assert!(settings.progress_bar && settings.has("BANNER"));
        let update = parse_guild(&json!({"id": "1", "premium_tier": 1, "afk_timeout": 60}));
        assert_eq!((update.premium_tier, update.afk_timeout), (1, 60));
    }
    #[test]
    fn command_permissions_are_read_as_discord_sends_them() {
        let list = parse_command_permissions(&json!([
            {"id": "7", "application_id": "7", "guild_id": "1", "permissions": [
                {"id": "1", "type": 1, "permission": false},
                {"id": "9", "type": 2, "permission": true},
                {"id": "0", "type": 3, "permission": false},
                {"id": "x", "type": 3},
            ]},
            {"permissions": []},
        ]));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].0, "7");
        assert_eq!(
            list[0].1,
            vec![
                CommandOverwrite {
                    id: "1".into(),
                    kind: 1,
                    allowed: false
                },
                CommandOverwrite {
                    id: "9".into(),
                    kind: 2,
                    allowed: true
                },
                CommandOverwrite {
                    id: "0".into(),
                    kind: 3,
                    allowed: false
                },
            ]
        );
    }

    #[test]
    fn roles_to_pick_leave_out_everyone_highest_first() {
        let roles = parse_pickable_roles(&json!({"id": "1", "roles": [
            {"id": "1", "name": "@everyone", "position": 0},
            {"id": "5", "name": "Mods", "position": 2},
            {"id": "6", "name": "Members", "position": 1},
        ]}));
        assert_eq!(
            roles,
            vec![
                ("5".into(), "Mods".into(), 2),
                ("6".into(), "Members".into(), 1)
            ]
        );
    }
}
