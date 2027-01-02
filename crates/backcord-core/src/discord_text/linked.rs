//! Connections and Authorized Apps, as Discord's settings read and change
//! them: the accounts on other services linked to the Discord account,
//! each one's choices and unlinking it, the page that links a new one, and
//! the applications authorized, each revoked. See "Connections and
//! authorized apps" in docs/discord/README.md.

use backcord_discord::connections;

use super::*;
use crate::chat::{
    AuthorizedApp, ConnectionSetting, LinkedAccount, LinkedAnswer, LinkedAsk, LinkedServer,
};

/// Carries out a command of Connections or Authorized Apps, or gives back
/// any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Linked(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::Linked(failed(ask, why.to_owned())));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let answer = run(ask, &discord).await;
        let _ = events.send(Event::Linked(answer));
    });
    None
}

/// Tells the page the connections changed, or gives back any other event.
pub(super) fn live(live: Live, events: &UnboundedSender<Event>) -> Option<Live> {
    let Live::Connections(found) = live else {
        return Some(live);
    };
    let found = found.into_iter().map(linked_account).collect();
    let _ = events.send(Event::Linked(LinkedAnswer::Listed(found)));
    None
}

fn failed(ask: LinkedAsk, why: String) -> LinkedAnswer {
    match ask {
        LinkedAsk::Connections => LinkedAnswer::Connections(Err(why)),
        LinkedAsk::Set {
            kind,
            id,
            setting,
            on,
        } => LinkedAnswer::Set {
            kind,
            id,
            setting,
            on,
            result: Err(why),
        },
        LinkedAsk::Disconnect { kind, id } => LinkedAnswer::Disconnected {
            kind,
            id,
            result: Err(why),
        },
        LinkedAsk::Connect { kind, .. } => LinkedAnswer::Connect {
            kind,
            result: Err(why),
        },
        LinkedAsk::Domain(_) => LinkedAnswer::Domain(Err(why)),
        LinkedAsk::Join(id) => LinkedAnswer::Joined {
            id,
            result: Err(why),
        },
        LinkedAsk::Apps => LinkedAnswer::Apps(Err(why)),
        LinkedAsk::Deauthorize(id) => LinkedAnswer::Deauthorized {
            id,
            result: Err(why),
        },
    }
}

async fn run(ask: LinkedAsk, discord: &Discord) -> LinkedAnswer {
    let words = |error: anyhow::Error| error.to_string();
    match ask {
        LinkedAsk::Connections => LinkedAnswer::Connections(
            discord
                .connections()
                .await
                .map(|found| found.into_iter().map(linked_account).collect())
                .map_err(|error| format!("Couldn't read your connections: {error}")),
        ),
        LinkedAsk::Set {
            kind,
            id,
            setting,
            on,
        } => {
            let result = discord
                .change_connection(&kind, &id, discord_setting(setting), on)
                .await
                .map(linked_account)
                .map_err(words);
            LinkedAnswer::Set {
                kind,
                id,
                setting,
                on,
                result,
            }
        }
        LinkedAsk::Disconnect { kind, id } => {
            let result = discord.disconnect(&kind, &id).await.map_err(words);
            LinkedAnswer::Disconnected { kind, id, result }
        }
        LinkedAsk::Connect { kind, handle } => {
            let result = discord
                .connect_page(&kind, handle.as_deref())
                .await
                .map_err(words);
            LinkedAnswer::Connect { kind, result }
        }
        LinkedAsk::Domain(domain) => {
            LinkedAnswer::Domain(discord.link_domain(&domain).await.map_err(words))
        }
        LinkedAsk::Join(id) => {
            let result = discord.join_integration(&id).await.map_err(words);
            LinkedAnswer::Joined { id, result }
        }
        LinkedAsk::Apps => LinkedAnswer::Apps(
            discord
                .authorized_apps()
                .await
                .map(|found| found.into_iter().map(authorized_app).collect())
                .map_err(|error| format!("Couldn't read your authorized apps: {error}")),
        ),
        LinkedAsk::Deauthorize(id) => {
            let result = discord.deauthorize(&id).await.map_err(words);
            LinkedAnswer::Deauthorized { id, result }
        }
    }
}

fn discord_setting(setting: ConnectionSetting) -> connections::Setting {
    match setting {
        ConnectionSetting::Visible => connections::Setting::Visible,
        ConnectionSetting::MetadataVisible => connections::Setting::MetadataVisible,
        ConnectionSetting::ShowActivity => connections::Setting::ShowActivity,
        ConnectionSetting::FriendSync => connections::Setting::FriendSync,
    }
}

/// A connection as Connections shows it: the choices its service offers,
/// and friend sync too while it's on, so it can be turned off.
fn linked_account(found: connections::Connection) -> LinkedAccount {
    LinkedAccount {
        show_activity: connections::shows_activity(&found.kind).then_some(found.show_activity),
        friend_sync: (connections::syncs_friends(&found.kind) || found.friend_sync)
            .then_some(found.friend_sync),
        kind: found.kind,
        id: found.id,
        name: found.name,
        verified: found.verified,
        revoked: found.revoked,
        visible: found.visible,
        metadata_visible: found.metadata_visible,
        servers: found
            .servers
            .into_iter()
            .map(|server| LinkedServer {
                id: server.id,
                server: format!("discord:{}", server.guild),
                name: server.name,
                icon: server.icon,
                account: server.account,
            })
            .collect(),
    }
}

fn authorized_app(found: connections::Authorization) -> AuthorizedApp {
    AuthorizedApp {
        authorized: Some(backcord_discord::message::snowflake_ms(&found.id)).filter(|at| *at > 0),
        id: found.id,
        name: found.name,
        description: found.description,
        icon: found.icon,
        scopes: found.scopes,
    }
}

#[cfg(test)]
mod tests {
    use super::super::commands::NOT_DISCORD;
    use super::*;

    #[tokio::test]
    async fn without_discord_each_fails_with_why() {
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let rest = command(
            Command::Discord(DiscordCommand::Linked(LinkedAsk::Deauthorize("1".into()))),
            Err(NOT_DISCORD),
            &events,
        );
        assert!(rest.is_none());
        assert!(matches!(
            received.recv().await,
            Some(Event::Linked(LinkedAnswer::Deauthorized { id, result: Err(why) }))
                if id == "1" && why == NOT_DISCORD
        ));
    }

    #[test]
    fn offers_the_choices_of_each_service() {
        let found = |kind: &str, friend_sync| connections::Connection {
            kind: kind.into(),
            id: "1".into(),
            name: "alice".into(),
            verified: true,
            revoked: false,
            visible: true,
            metadata_visible: None,
            show_activity: false,
            friend_sync,
            servers: vec![],
        };
        let steam = linked_account(found("steam", false));
        assert_eq!(steam.show_activity, Some(false));
        assert_eq!(steam.friend_sync, Some(false));
        let github = linked_account(found("github", false));
        assert_eq!((github.show_activity, github.friend_sync), (None, None));
        let synced = linked_account(found("github", true));
        assert_eq!(synced.friend_sync, Some(true), "on, so it can go off");
    }
}
