//! Reports to Discord: the menu of questions for a message's or a user's
//! report, and the finished report posted to the menu's own postback. See
//! "Reports" in docs/discord/people.md.

use super::*;
use crate::chat::{ReportAnswer, ReportAsk};

/// Carries out a command about a report, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Report(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::Report(ask.failed(why.to_owned())));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let _ = events.send(Event::Report(ask.run(&discord).await));
    });
    None
}

impl ReportAsk {
    fn failed(self, why: String) -> ReportAnswer {
        match self {
            Self::Menu(kind) => ReportAnswer::Menu {
                kind,
                result: Err(why),
            },
            Self::Submit { ask, .. } => ReportAnswer::Sent {
                ask,
                result: Err(why),
            },
        }
    }

    async fn run(self, discord: &Discord) -> ReportAnswer {
        let words = |error: anyhow::Error| error.to_string();
        match self {
            Self::Menu(kind) => {
                let result = discord.report_menu(&kind).await.map_err(words);
                ReportAnswer::Menu { kind, result }
            }
            Self::Submit {
                postback,
                kind,
                body,
                ask,
            } => ReportAnswer::Sent {
                ask,
                result: discord
                    .submit_report(&postback, &kind, &body)
                    .await
                    .map(drop)
                    .map_err(words),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_ask_answers_in_kind() {
        assert!(matches!(
            ReportAsk::Menu("user".into()).failed("no".into()),
            ReportAnswer::Menu { kind, result: Err(_) } if kind == "user"
        ));
        let submit = ReportAsk::Submit {
            postback: String::new(),
            kind: "user".into(),
            body: serde_json::Value::Null,
            ask: 3,
        };
        assert!(matches!(
            submit.failed("no".into()),
            ReportAnswer::Sent {
                ask: 3,
                result: Err(_)
            }
        ));
    }
}
