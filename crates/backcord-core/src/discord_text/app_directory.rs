//! The App Directory: its categories, a search's page and an app's page,
//! each asked once and answered as [`Event::AppDirectory`]. See
//! "App Directory" in docs/discord/README.md.

use super::*;
use crate::chat::{DirectoryAnswer, DirectoryAsk};

/// Carries out a command of the App Directory, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::AppDirectory(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::AppDirectory(failed(ask, why.to_owned())));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let answer = run(ask, &discord).await;
        let _ = events.send(Event::AppDirectory(answer));
    });
    None
}

fn failed(ask: DirectoryAsk, why: String) -> DirectoryAnswer {
    match ask {
        DirectoryAsk::Categories => DirectoryAnswer::Categories(Err(why)),
        DirectoryAsk::Search {
            query,
            category,
            page,
        } => DirectoryAnswer::Searched {
            query,
            category,
            page,
            result: Err(why),
        },
        DirectoryAsk::App(id) => DirectoryAnswer::App {
            id,
            result: Box::new(Err(why)),
        },
    }
}

async fn run(ask: DirectoryAsk, discord: &Discord) -> DirectoryAnswer {
    let words = |error: anyhow::Error| error.to_string();
    match ask {
        DirectoryAsk::Categories => {
            DirectoryAnswer::Categories(discord.directory_categories().await.map_err(words))
        }
        DirectoryAsk::Search {
            query,
            category,
            page,
        } => {
            let result = discord
                .directory_search(&query, category, page)
                .await
                .map_err(|error| format!("Couldn't search the App Directory: {error}"));
            DirectoryAnswer::Searched {
                query,
                category,
                page,
                result,
            }
        }
        DirectoryAsk::App(id) => {
            let result = discord
                .directory_application(&id)
                .await
                .map_err(|error| format!("Couldn't open the app's page: {error}"));
            DirectoryAnswer::App {
                id,
                result: Box::new(result),
            }
        }
    }
}
