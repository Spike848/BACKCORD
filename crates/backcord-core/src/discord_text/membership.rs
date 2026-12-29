//! A Discord server's gate for new members: its form and its onboarding
//! questions, fetched and answered. See "Joining a server's rules and
//! questions" in docs/discord/servers.md.

use backcord_discord::membership as gate;

use super::{commands::NOT_DISCORD, *};
use crate::chat::{
    BoostEvent, BoostWhat, MemberAnswer, MemberField, MemberFieldKind, MemberOption,
    MemberQuestion, Membership, PowerUp, ServerBoosts,
};

/// Carries out a command about a server's gate, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(asked) = command else {
        return Some(command);
    };
    let events = events.clone();
    match asked {
        DiscordCommand::Membership { server, form } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let _ = events.send(Event::Membership {
                    server,
                    result: Err(NOT_DISCORD.into()),
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                let result = discord
                    .membership(&guild, form)
                    .await
                    .map(|(form, onboarding)| membership(form, onboarding))
                    .map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not fetch a server's gate"
                        );
                        format!("Discord didn't send the server's questions: {error}")
                    });
                let _ = events.send(Event::Membership { server, result });
            });
        }
        DiscordCommand::SendMemberForm { server, answers } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let _ = events.send(Event::MemberFormSent {
                    server,
                    result: Err(NOT_DISCORD.into()),
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                let answers: Vec<gate::Answer> = answers.into_iter().map(answer).collect();
                let result = discord
                    .send_member_form(&guild, &answers)
                    .await
                    .map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not send a server's form"
                        );
                        format!("Discord didn't take your answers: {error}")
                    });
                let _ = events.send(Event::MemberFormSent { server, result });
            });
        }
        DiscordCommand::AnswerOnboarding {
            server,
            chosen,
            follow,
        } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let _ = events.send(Event::OnboardingAnswered {
                    server,
                    result: Err(NOT_DISCORD.into()),
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                let result = discord
                    .answer_onboarding(&guild, &chosen)
                    .await
                    .map_err(|error| {
                        tracing::warn!(error = format!("{error:#}"), "could not answer onboarding");
                        format!("Discord didn't take your answers: {error}")
                    });
                // The answers count even when the list can't follow them.
                if result.is_ok()
                    && let Some((flags, follow)) = follow
                    && let Err(error) = discord.show_all_channels(&guild, flags, &follow).await
                {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not follow the onboarding's channels"
                    );
                }
                let _ = events.send(Event::OnboardingAnswered { server, result });
            });
        }
        DiscordCommand::WithdrawApplication { server } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let _ = events.send(Event::ApplicationWithdrawn {
                    server,
                    result: Err(NOT_DISCORD.into()),
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                let result = discord
                    .withdraw_join_request(&guild)
                    .await
                    .map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not withdraw an application"
                        );
                        format!("Discord didn't withdraw your application: {error}")
                    });
                let _ = events.send(Event::ApplicationWithdrawn { server, result });
            });
        }
        DiscordCommand::ServerBoosts { server } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let _ = events.send(Event::ServerBoosts {
                    server,
                    result: Err(NOT_DISCORD.into()),
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                let result = discord
                    .guild_boosts(&guild)
                    .await
                    .map(|found| boosts(found, &server, crate::clock::now_ms()))
                    .map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not fetch a server's boosts"
                        );
                        format!("Couldn't read this server's Boosts: {error}")
                    });
                let givers: Vec<String> = result.iter().flat_map(givers).collect();
                let _ = events.send(Event::ServerBoosts {
                    server: server.clone(),
                    result: result.clone(),
                });
                // Then again, with the names and roles Discord gives them.
                if !givers.is_empty() {
                    discord.learn_members(&guild, &givers).await;
                    let _ = events.send(Event::ServerBoosts { server, result });
                }
            });
        }
        DiscordCommand::ServerGuide { server } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let _ = events.send(Event::ServerGuide {
                    server,
                    result: Err(NOT_DISCORD.into()),
                });
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                let result = discord
                    .server_guide(&guild)
                    .await
                    .map(|(guide, progress)| super::community::guide(&guide, &progress))
                    .map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not fetch a Server Guide"
                        );
                        format!("Discord didn't send the Server Guide: {error}")
                    });
                // The guide shows at once with those of its authors already
                // known, then again with the rest once Discord names them.
                let Ok(Some(mut guide)) = result else {
                    let _ = events.send(Event::ServerGuide { server, result });
                    return;
                };
                let authors: Vec<String> = std::mem::take(&mut guide.authors)
                    .into_iter()
                    .map(|author| author.id)
                    .collect();
                guide.authors = named(&discord, &guild, &authors);
                let missing = guide.authors.len() < authors.len();
                let _ = events.send(Event::ServerGuide {
                    server: server.clone(),
                    result: Ok(Some(guide.clone())),
                });
                if missing {
                    discord.learn_members(&guild, &authors).await;
                    guide.authors = named(&discord, &guild, &authors);
                    let _ = events.send(Event::ServerGuide {
                        server,
                        result: Ok(Some(guide)),
                    });
                }
            });
        }
        DiscordCommand::GuideTaskDone { server, channel } => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                return None;
            };
            let (discord, guild) = (discord.clone(), guild.to_owned());
            tokio::spawn(async move {
                // The guide shows it to do again the next time it opens.
                if let Err(error) = discord.complete_guide_task(&guild, &channel).await {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not mark a Server Guide's task done"
                    );
                }
            });
        }
        other => return Some(Command::Discord(other)),
    }
    None
}

/// The most lines Recent Activity has.
const ACTIVITY: usize = 100;

/// The boosts of the server `server` as its page shows them at `now`, in
/// Unix milliseconds.
fn boosts(found: backcord_discord::boosts::GuildBoosts, server: &str, now: u64) -> ServerBoosts {
    let mut activity = Vec::new();
    for boost in found.given {
        let line = |what, at: u64| BoostEvent {
            user: boost.user.clone(),
            name: boost.name.clone().unwrap_or_else(|| boost.user.clone()),
            color: None,
            gradient: None,
            what,
            at: at / 1000,
        };
        activity.push(line(BoostWhat::Gave, boost.at));
        match boost.ends {
            Some(ends) if boost.ended || ends <= now => {
                activity.push(line(BoostWhat::Expired, ends));
            }
            Some(ends) => activity.push(line(BoostWhat::Expiring, ends)),
            None => {}
        }
    }
    // Those ending, the soonest first; then the latest first.
    activity.sort_by_key(|line| match line.what {
        BoostWhat::Expiring => (false, line.at),
        BoostWhat::Gave | BoostWhat::Expired => (true, u64::MAX - line.at),
    });
    activity.truncate(ACTIVITY);
    let mut power_ups: Vec<PowerUp> = found
        .ending
        .into_iter()
        .filter(|one| one.ends > now)
        .map(|one| PowerUp {
            id: one.id,
            server: server.to_owned(),
            name: one.name,
            ends: one.ends,
        })
        .collect();
    power_ups.sort_by_key(|one| one.ends);
    ServerBoosts {
        power_ups,
        read: now,
        refused: found
            .refused
            .map(|error| format!("Couldn't read this server's Boosts: {error}")),
        spent: found.spent,
        features: found.features,
        activity,
    }
}

/// Everyone in a server's Recent Activity, each once.
fn givers(found: &ServerBoosts) -> Vec<String> {
    let users: std::collections::BTreeSet<&String> =
        found.activity.iter().map(|line| &line.user).collect();
    users.into_iter().cloned().collect()
}

/// Those of `users` whose names in a server are known.
fn named(discord: &Discord, guild: &str, users: &[String]) -> Vec<crate::chat::RoleMember> {
    users
        .iter()
        .filter_map(|user| {
            Some(crate::chat::RoleMember {
                name: discord.name(guild, user)?,
                username: discord.username(user),
                avatar: discord.avatar(Some(guild), user),
                id: user.clone(),
            })
        })
        .collect()
}

fn answer(answer: MemberAnswer) -> gate::Answer {
    match answer {
        MemberAnswer::Nothing => gate::Answer::Nothing,
        MemberAnswer::Agreed => gate::Answer::Agreed,
        MemberAnswer::Text(typed) => gate::Answer::Text(typed),
        MemberAnswer::Choice(index) => gate::Answer::Choice(index),
    }
}

/// The gate as the dialog shows it: the form, and the questions asked when
/// joining first, then those only Channels & Roles asks. A server whose
/// onboarding is off asks none.
fn membership(form: Option<gate::Form>, onboarding: gate::Onboarding) -> Membership {
    let (description, fields) = form.map_or((None, vec![]), |form| (form.description, form.fields));
    let mut questions = if onboarding.enabled {
        onboarding.questions
    } else {
        vec![]
    };
    questions.sort_by_key(|question| !question.in_onboarding);
    Membership {
        description,
        form: fields
            .into_iter()
            .map(|field| MemberField {
                kind: match field.kind {
                    gate::FieldKind::Terms => MemberFieldKind::Rules,
                    gate::FieldKind::Text => MemberFieldKind::Short,
                    gate::FieldKind::Paragraph => MemberFieldKind::Paragraph,
                    gate::FieldKind::Choice => MemberFieldKind::Choice,
                    gate::FieldKind::Verification => MemberFieldKind::Verification,
                    gate::FieldKind::Other => MemberFieldKind::Unknown,
                },
                label: field.label,
                description: field.description,
                placeholder: field.placeholder,
                rules: field.rules,
                choices: field.choices,
                required: field.required,
            })
            .collect(),
        questions: questions
            .into_iter()
            .map(|question| MemberQuestion {
                id: question.id,
                title: question.title,
                single: question.single,
                required: question.required && question.in_onboarding,
                dropdown: question.dropdown,
                options: question
                    .options
                    .into_iter()
                    .map(|option| MemberOption {
                        id: option.id,
                        title: option.title,
                        description: option.description,
                        emoji: option.emoji,
                        emoji_picture: option.emoji_picture,
                        channels: option.channels,
                        roles: option.roles,
                    })
                    .collect(),
            })
            .collect(),
        chosen: onboarding.chosen,
        defaults: if onboarding.enabled {
            onboarding.defaults
        } else {
            vec![]
        },
    }
}
