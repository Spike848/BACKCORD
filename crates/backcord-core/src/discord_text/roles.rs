//! Roles in a Discord server's settings: the page as it opens, saving its
//! draft, and what Discord's client does at once, as its requests go. See
//! "Roles" in docs/discord/server-settings.md.

use std::sync::atomic::{AtomicU64, Ordering};

use backcord_discord::server_settings::{Managed, Role as DiscordRole, Roles as DiscordRoles};
use serde_json::{Value, json};

use super::{channels::SEARCH_PAUSE, commands::NOT_DISCORD, own_profile::picture, *};
use crate::chat::{
    Made, MemberChange, MembersFilter, MembersQuery, PacedStep, RoleAction, RoleChange, RoleDetail,
    RoleManager, RoleMember, ServerRoles, ServerSettingsPage, SettingsSection, role_moves,
};

/// The searches of a role's holders asked for so far: typing on leaves the
/// ones before unsent. Apart from Add Members' own, which would drop them.
static HOLDER_SEARCHES: AtomicU64 = AtomicU64::new(0);

/// How many of a role's holders a search of them all lists at most.
const HOLDERS_FOUND: usize = 100;

/// Tells how giving a role to these members, or taking it from them, went,
/// as Undo Moderation Actions waits to hear.
fn told(
    server: &str,
    role: &str,
    members: &[String],
    add: bool,
    ok: bool,
    events: &UnboundedSender<Event>,
) {
    for member in members {
        let step = PacedStep::Member {
            server: server.to_owned(),
            user: member.clone(),
            change: MemberChange::Role {
                role: role.to_owned(),
                add,
            },
        };
        super::paced::tell_change(step, ok, events);
    }
}

/// Carries out a [`DiscordCommand::RoleAction`], or gives back any other
/// command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    searches: &Arc<AtomicU64>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::RoleAction { server, action }) = command else {
        return Some(command);
    };
    let events = events.clone();
    let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
        let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
        let _ = match action {
            RoleAction::Members(role) | RoleAction::Recount(role) => {
                events.send(Event::RoleHolders {
                    server,
                    role,
                    result: Err(why),
                    count: None,
                })
            }
            RoleAction::FindMembers(query) => {
                events.send(Event::RoleFindFailed { server, query, why })
            }
            RoleAction::FindHolders { role, query } => events.send(Event::RoleSearched {
                server,
                role,
                query,
                result: Err(why),
            }),
            // Manage Members waits for who holds it, not for a save.
            RoleAction::AddMembers { role, members } => events.send(Event::RoleMembersRefused {
                server,
                role,
                members,
                added: true,
                why,
            }),
            RoleAction::RemoveMember { role, member } => events.send(Event::RoleMembersRefused {
                server,
                role,
                members: vec![member],
                added: false,
                why,
            }),
            RoleAction::Check(ask) => events.send(Event::RoleChecked {
                server,
                ask,
                result: Err(why),
            }),
            RoleAction::Links(role) | RoleAction::ClearLinks(role) => {
                events.send(Event::RoleLinks {
                    server,
                    role,
                    result: Err(why),
                })
            }
            _ => events.send(Event::ServerSettingsSaved {
                server,
                result: Err(why),
            }),
        };
        return None;
    };
    let (discord, guild) = (discord.clone(), guild.to_owned());
    match action {
        RoleAction::Check(ask) => {
            tokio::spawn(async move {
                let bits: Vec<u32> = crate::application::ROLE_PERMISSIONS
                    .iter()
                    .flat_map(|group| group.permissions)
                    .map(|info| info.bit)
                    .collect();
                let result = discord
                    .check_roles(&guild, &ask, &bits)
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string());
                let _ = events.send(Event::RoleChecked {
                    server,
                    ask,
                    result,
                });
            });
        }
        RoleAction::Links(role) => {
            tokio::spawn(async move {
                let result = links(&discord, &guild, &role).await;
                let _ = events.send(Event::RoleLinks {
                    server,
                    role,
                    result,
                });
            });
        }
        RoleAction::ClearLinks(role) => {
            tokio::spawn(async move {
                let result = match discord
                    .stepping_up(|| discord.clear_role_requirements(&guild, &role))
                    .await
                {
                    Ok(()) => Ok(Vec::new()),
                    Err(error) => {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not clear a role's links"
                        );
                        Err(format!("That didn't work: {error}"))
                    }
                };
                let _ = events.send(Event::RoleLinks {
                    server,
                    role,
                    result,
                });
            });
        }
        RoleAction::Members(role) => {
            tokio::spawn(async move {
                let result = holders(&discord, &guild, &role).await;
                let _ = events.send(Event::RoleHolders {
                    server,
                    role,
                    result,
                    count: None,
                });
            });
        }
        RoleAction::Recount(role) => {
            tokio::spawn(async move {
                changed_holders(&discord, &guild, server, role, &events).await;
            });
        }
        RoleAction::FindMembers(query) => {
            let searches = searches.clone();
            let search = searches.fetch_add(1, Ordering::Relaxed) + 1;
            tokio::spawn(async move {
                // Typing on asks for a longer name, which covers this one.
                tokio::time::sleep(SEARCH_PAUSE).await;
                if searches.load(Ordering::Relaxed) != search {
                    return;
                }
                let found = match discord.search_members(&guild, &query).await {
                    Ok(found) => found,
                    Err(error) => {
                        tracing::debug!(%error, "could not search Discord members");
                        let _ = events.send(Event::RoleFindFailed {
                            server,
                            query,
                            why: format!("Discord didn't send the members: {error}"),
                        });
                        return;
                    }
                };
                let members = found
                    .into_iter()
                    .map(|user| member(&discord, &guild, user))
                    .collect();
                let _ = events.send(Event::RoleCandidates {
                    server,
                    query,
                    members,
                });
            });
        }
        RoleAction::FindHolders { role, query } => {
            let search = HOLDER_SEARCHES.fetch_add(1, Ordering::Relaxed) + 1;
            tokio::spawn(async move {
                tokio::time::sleep(SEARCH_PAUSE).await;
                if HOLDER_SEARCHES.load(Ordering::Relaxed) != search {
                    return;
                }
                let ask = MembersQuery {
                    text: query.clone(),
                    limit: HOLDERS_FOUND,
                    filter: Box::new(MembersFilter {
                        roles: vec![role.clone()],
                        ..MembersFilter::default()
                    }),
                    ..MembersQuery::default()
                };
                let result = super::people::members(&discord, &guild, &server, &ask, &events)
                    .await
                    .map(|(found, _)| found.into_iter().map(|listed| listed.person).collect());
                let _ = events.send(Event::RoleSearched {
                    server,
                    role,
                    query,
                    result,
                });
            });
        }
        RoleAction::AddMembers { role, members } => {
            tokio::spawn(async move {
                let added = discord
                    .stepping_up(|| discord.add_role_members(&guild, &role, &members))
                    .await;
                told(&server, &role, &members, true, added.is_ok(), &events);
                match added {
                    Ok(()) => changed_holders(&discord, &guild, server, role, &events).await,
                    Err(error) => {
                        let _ = events.send(Event::RoleMembersRefused {
                            server,
                            role,
                            members,
                            added: true,
                            why: kept_holders(&error),
                        });
                    }
                }
            });
        }
        RoleAction::RemoveMember { role, member } => {
            tokio::spawn(async move {
                let removed = discord
                    .stepping_up(|| discord.remove_role_member(&guild, &role, &member))
                    .await;
                let one = std::slice::from_ref(&member);
                told(&server, &role, one, false, removed.is_ok(), &events);
                match removed {
                    Ok(()) => changed_holders(&discord, &guild, server, role, &events).await,
                    Err(error) => {
                        let _ = events.send(Event::RoleMembersRefused {
                            server,
                            role,
                            members: vec![member],
                            added: false,
                            why: kept_holders(&error),
                        });
                    }
                }
            });
        }
        action => {
            let creating = matches!(action, RoleAction::Create);
            tokio::spawn(async move {
                // A new role opens as soon as it's made, not once Discord
                // listed them all again.
                let first = |role: &RoleDetail| {
                    let _ = events.send(Event::Made {
                        place: server.clone(),
                        made: Box::new(Made::RoleFirst(role.clone())),
                    });
                };
                let done = act(&discord, &guild, action, first).await;
                let result = match done {
                    Ok(Listed::All(page)) if creating => {
                        let _ = events.send(Event::ServerSettingsLoaded {
                            server,
                            section: SettingsSection::Roles,
                            result: Ok(page),
                        });
                        return;
                    }
                    Ok(Listed::Only(role)) => {
                        let _ = events.send(Event::Made {
                            place: server,
                            made: Box::new(if creating {
                                Made::RoleUnlisted(role.id)
                            } else {
                                Made::Role(role)
                            }),
                        });
                        return;
                    }
                    Ok(Listed::All(page)) => Ok(page),
                    Err(error) => {
                        tracing::warn!(error = format!("{error:#}"), "could not change roles");
                        Err(if error.is::<BareCopy>() {
                            error.to_string()
                        } else {
                            format!("That didn't work: {error}")
                        })
                    }
                };
                let _ = events.send(Event::ServerSettingsSaved { server, result });
            });
        }
    }
    None
}

/// Discord made a role's copy but refused its settings, as when the role has
/// a permission this account lacks: said as such, since told that nothing
/// was copied, somebody would copy it again.
#[derive(Debug)]
struct BareCopy(String);

impl std::fmt::Display for BareCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BareCopy {}

/// Makes, copies or deletes a role, as Discord's client does, then gives
/// the page as it stands, opening the role copied; or only the role made,
/// when Discord won't list them. A new role is told to `first` before that.
async fn act(
    discord: &Discord,
    guild: &str,
    action: RoleAction,
    first: impl Fn(&RoleDetail),
) -> anyhow::Result<Listed<ServerSettingsPage, RoleDetail>> {
    let made = match action {
        RoleAction::Create => {
            let body = json!({
                "name": "new role",
                "color": 0,
                "colors": {"primary_color": 0, "secondary_color": null, "tertiary_color": null},
                "permissions": "0",
            });
            let made = discord
                .stepping_up(|| discord.create_role(guild, &body))
                .await?;
            let made = detail(made, 0);
            first(&made);
            Some(made)
        }
        RoleAction::Duplicate { role, name } => {
            let made = json!({
                "name": name,
                "color": role.color,
                "colors": colors(&role),
                "permissions": "0",
            });
            let copy = discord
                .stepping_up(|| discord.create_role(guild, &made))
                .await?;
            let change = RoleChange {
                name,
                ..(*role).clone()
            };
            let body = role_body(&change);
            let copy = RoleDetail {
                name: change.name,
                permissions: change.permissions,
                hoist: change.hoist,
                mentionable: change.mentionable,
                unicode_emoji: change.unicode_emoji,
                ..detail(copy, 0)
            };
            discord
                .stepping_up(|| discord.save_roles(guild, &[], Some((&copy.id, &body))))
                .await
                .map_err(|error| {
                    BareCopy(format!(
                        "The role was copied, but without its permissions and other settings: {error}"
                    ))
                })?;
            // Just below the role it copies, as Discord's client puts it;
            // only the places that change go, so roles above this
            // account's stay out of it.
            let listed = listed_after(Some(()), LIST_AGAIN, || discord.roles_page(guild));
            let now = match listed.await? {
                Listed::All(now) => now.roles,
                // Made, but where it goes isn't known.
                Listed::Only(()) => return Ok(Listed::Only(copy)),
            };
            let before: Vec<(&str, i64)> = now
                .iter()
                .filter(|known| known.id != guild)
                .map(|known| (known.id.as_str(), known.position))
                .collect();
            let mut order: Vec<&str> = before
                .iter()
                .map(|(id, _)| *id)
                .filter(|id| *id != copy.id)
                .collect();
            let below = order
                .iter()
                .position(|id| *id == role.id)
                .map_or(order.len(), |at| at + 1);
            order.insert(below, &copy.id);
            let positions = role_moves(&before, &order);
            if !positions.is_empty() {
                let moved = discord
                    .stepping_up(|| discord.save_roles(guild, &positions, None))
                    .await;
                // The copy is whole all the same, where Discord made it.
                if let Err(error) = moved {
                    tracing::info!(
                        error = format!("{error:#}"),
                        "could not move a copied role below its own"
                    );
                }
            }
            Some(copy)
        }
        RoleAction::Delete(role) => {
            discord
                .stepping_up(|| discord.delete_role(guild, &role))
                .await?;
            None
        }
        RoleAction::Members(_)
        | RoleAction::Recount(_)
        | RoleAction::Check(_)
        | RoleAction::Links(_)
        | RoleAction::ClearLinks(_)
        | RoleAction::FindMembers(_)
        | RoleAction::FindHolders { .. }
        | RoleAction::AddMembers { .. }
        | RoleAction::RemoveMember { .. } => None,
    };
    let open = made.as_ref().map(|role| role.id.clone());
    let listed = listed_after(made, LIST_AGAIN, || discord.roles_page(guild));
    Ok(match listed.await? {
        Listed::All(roles) => {
            let mut page = page(roles);
            page.open = open;
            Listed::All(ServerSettingsPage::Roles(page))
        }
        Listed::Only(role) => Listed::Only(role),
    })
}

/// A role's Linked Roles requirements, as its Links tab lists them.
async fn links(
    discord: &Discord,
    guild: &str,
    role: &str,
) -> Result<Vec<Vec<crate::chat::RoleLink>>, String> {
    let groups = discord
        .role_requirements(guild, role)
        .await
        .map_err(|error| {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not read a role's links"
            );
            format!("That didn't work: {error}")
        })?;
    Ok(groups
        .iter()
        .map(|group| group.iter().map(link).collect())
        .collect())
}

/// One requirement as the Links tab lists it: the service's name (or the
/// app's id) and its test, with Discord's operators as symbols.
fn link(found: &backcord_discord::server_settings::RoleRequirement) -> crate::chat::RoleLink {
    let connection = match &found.application {
        Some(app) if found.connection.is_empty() => app.clone(),
        _ => backcord_discord::connections::service_name(&found.connection).to_owned(),
    };
    let test = found.field.as_ref().map(|field| {
        let operator = match found.operator {
            Some(1 | 5) => "≤",
            Some(2 | 6) => "≥",
            Some(4 | 8) => "≠",
            _ => "=",
        };
        match &found.value {
            Some(value) => format!("{field} {operator} {value}"),
            None => field.clone(),
        }
    });
    crate::chat::RoleLink { connection, test }
}

/// Saves Roles' draft: the order, then the open role.
pub(super) async fn save(
    discord: &Discord,
    guild: &str,
    positions: Vec<(String, i64)>,
    role: Option<Box<RoleChange>>,
) -> anyhow::Result<ServerSettingsPage> {
    let body = role
        .as_deref()
        .map(|role| (role.id.clone(), role_body(role)));
    drop(role);
    discord
        .stepping_up(|| {
            let role = body.as_ref().map(|(id, body)| (id.as_str(), body));
            discord.save_roles(guild, &positions, role)
        })
        .await?;
    let roles =
        super::server_settings::after_saving(LIST_AGAIN, || discord.roles_page(guild)).await?;
    Ok(ServerSettingsPage::Roles(page(roles)))
}

/// Roles as Discord sent them.
pub(super) fn page(roles: DiscordRoles) -> ServerRoles {
    let has = |feature: &str| roles.features.iter().any(|known| known == feature);
    ServerRoles {
        role_icons: roles.premium_tier >= 2 || has("ROLE_ICONS"),
        community: has("COMMUNITY"),
        role_styles: has("ENHANCED_ROLE_COLORS"),
        open: None,
        roles: roles
            .roles
            .into_iter()
            .map(|role| {
                let members = roles.counts.get(&role.id).copied().unwrap_or_default();
                detail(role, members)
            })
            .collect(),
    }
}

/// A role as Roles shows it, held by `members`.
pub(super) fn detail(role: DiscordRole, members: u64) -> RoleDetail {
    RoleDetail {
        id: role.id,
        name: role.name,
        permissions: role.permissions,
        position: role.position,
        color: role.color,
        secondary_color: role.secondary_color,
        tertiary_color: role.tertiary_color,
        hoist: role.hoist,
        mentionable: role.mentionable,
        managed: role.managed.map(|managed| match managed {
            Managed::Bot => RoleManager::Bot,
            Managed::Booster => RoleManager::Booster,
            Managed::Integration => RoleManager::Integration,
        }),
        icon: role.icon,
        unicode_emoji: role.unicode_emoji,
        members,
    }
}

/// A role's colours as Discord's client sends them.
fn colors(role: &RoleChange) -> Value {
    json!({
        "primary_color": role.color,
        "secondary_color": role.secondary_color,
        "tertiary_color": role.tertiary_color,
    })
}

/// What Discord's client sends to save a role, for `PATCH
/// /guilds/{id}/roles/{role}`: every field, permissions as a decimal
/// string, and the icon only when it changes.
fn role_body(role: &RoleChange) -> Value {
    let mut body = json!({
        "name": role.name,
        "permissions": role.permissions.to_string(),
        "color": role.color,
        "colors": colors(role),
        "hoist": role.hoist,
        "mentionable": role.mentionable,
        "unicode_emoji": role.unicode_emoji,
    });
    if let Some(icon) = &role.icon {
        body["icon"] = picture(icon);
    }
    body
}

/// A member as Manage Members and Add Members list them.
pub(super) fn member(discord: &Discord, guild: &str, user: String) -> RoleMember {
    RoleMember {
        name: discord.name(guild, &user).unwrap_or_else(|| user.clone()),
        username: discord.username(&user),
        avatar: discord.avatar(Some(guild), &user),
        id: user,
    }
}

/// The members holding a role, by name.
async fn holders(discord: &Discord, guild: &str, role: &str) -> Result<Vec<RoleMember>, String> {
    let ids = discord.role_members(guild, role).await.map_err(|error| {
        tracing::warn!(
            error = format!("{error:#}"),
            "could not list a role's members"
        );
        format!("Discord didn't send the role's members: {error}")
    })?;
    let mut members: Vec<RoleMember> = ids
        .into_iter()
        .map(|user| member(discord, guild, user))
        .collect();
    members.sort_by_key(|member| member.name.to_lowercase());
    Ok(members)
}

/// Sends a role's members after giving it to some or taking it from one,
/// and how many hold it now.
async fn changed_holders(
    discord: &Discord,
    guild: &str,
    server: String,
    role: String,
    events: &UnboundedSender<Event>,
) {
    let count = discord
        .role_member_counts(guild)
        .await
        .ok()
        .map(|counts| counts.get(&role).copied().unwrap_or_default());
    let result = holders(discord, guild, &role).await;
    let _ = events.send(Event::RoleHolders {
        server,
        role,
        result,
        count,
    });
}

/// Why Discord didn't change who holds a role, as the page says it.
fn kept_holders(error: &anyhow::Error) -> String {
    tracing::warn!(
        error = format!("{error:#}"),
        "could not change a role's members"
    );
    format!("That didn't work: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_goes_out_whole_with_its_permissions_as_a_decimal_string() {
        let role = RoleChange {
            id: "2".into(),
            name: "Mods".into(),
            permissions: 1 << 40,
            color: 0x3498db,
            secondary_color: Some(1),
            tertiary_color: None,
            hoist: true,
            mentionable: false,
            icon: None,
            unicode_emoji: None,
        };
        assert_eq!(
            role_body(&role),
            json!({
                "name": "Mods", "permissions": "1099511627776", "color": 0x3498db,
                "colors": {"primary_color": 0x3498db, "secondary_color": 1, "tertiary_color": null},
                "hoist": true, "mentionable": false, "unicode_emoji": null,
            })
        );
        let removed = RoleChange {
            icon: Some(None),
            ..role
        };
        assert_eq!(role_body(&removed)["icon"], Value::Null);
        assert!(role_body(&removed).get("icon").is_some());
    }
}
