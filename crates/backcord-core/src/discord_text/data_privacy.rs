//! The account's data and email, as Discord's Privacy & Safety (How
//! Discord Uses My Data) and its email settings have them: the data
//! request, the consents to use data to improve and to personalize
//! Discord, and the kinds of email Discord sends. See "Data and email" in
//! docs/discord/README.md.

use backcord_discord::data_privacy as wire;

use super::*;
use crate::chat::{Consents, DataAnswer, DataAsk, EmailSettings, Harvest};

/// Carries out a command about the account's data, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Data(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::Data(ask.failed(why.to_owned())));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let _ = events.send(Event::Data(ask.run(&discord).await));
    });
    None
}

impl DataAsk {
    fn failed(self, why: String) -> DataAnswer {
        match self {
            Self::Harvest => DataAnswer::Harvest(Err(why)),
            Self::Consents => DataAnswer::Consents(Err(why)),
            Self::EmailSettings => DataAnswer::EmailSettings(Err(why)),
            Self::RequestHarvest(_) => DataAnswer::Requested(Err(why)),
            Self::SetConsent(consent, on) => DataAnswer::ConsentSet {
                consent,
                on,
                result: Err(why),
            },
            Self::SetEmail(category, on) => DataAnswer::EmailSet {
                category,
                on,
                result: Err(why),
            },
        }
    }

    async fn run(self, discord: &Discord) -> DataAnswer {
        let words = |error: anyhow::Error| error.to_string();
        match self {
            Self::Harvest => DataAnswer::Harvest(
                discord
                    .harvest()
                    .await
                    .map(|found| found.map(harvest))
                    .map_err(words),
            ),
            Self::Consents => {
                DataAnswer::Consents(discord.consents().await.map(consents).map_err(words))
            }
            Self::EmailSettings => DataAnswer::EmailSettings(
                discord
                    .email_settings()
                    .await
                    .map(email_settings)
                    .map_err(words),
            ),
            Self::RequestHarvest(kinds) => {
                let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
                DataAnswer::Requested(
                    discord
                        .request_harvest(&kinds)
                        .await
                        .map(harvest)
                        .map_err(words),
                )
            }
            Self::SetConsent(consent, on) => DataAnswer::ConsentSet {
                consent,
                on,
                result: discord
                    .set_consent(consent.wire(), on)
                    .await
                    .map(consents)
                    .map_err(words),
            },
            Self::SetEmail(category, on) => {
                let result = discord
                    .set_email_category(&category, on)
                    .await
                    .map(email_settings)
                    .map_err(words);
                DataAnswer::EmailSet {
                    category,
                    on,
                    result,
                }
            }
        }
    }
}

fn harvest(found: wire::Harvest) -> Harvest {
    Harvest {
        pending: found.pending(),
        delivered: found.delivered,
        again_at: found.again_at(),
        email: found.email,
        staff: found.staff,
    }
}

fn consents(found: wire::Consents) -> Consents {
    Consents {
        personalization: found.personalization,
        usage_statistics: found.usage_statistics,
    }
}

fn email_settings(found: wire::EmailSettings) -> EmailSettings {
    EmailSettings {
        categories: found.categories,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Consent;

    /// The core lists what Discord's request and email settings take.
    #[test]
    fn the_cores_lists_are_discords() {
        use crate::application::{EMAIL_KINDS, REQUEST_KINDS};
        let kinds: Vec<_> = REQUEST_KINDS.iter().map(|(kind, _)| *kind).collect();
        let wire_kinds: Vec<_> = wire::BACKENDS.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, wire_kinds);
        let emails: Vec<_> = EMAIL_KINDS.iter().map(|(kind, ..)| *kind).collect();
        assert_eq!(emails, wire::EMAIL_CATEGORIES);
    }

    #[test]
    fn a_failed_ask_answers_in_kind() {
        let answer = DataAsk::SetConsent(Consent::UsageStatistics, false).failed("no".into());
        assert!(matches!(
            answer,
            DataAnswer::ConsentSet {
                consent: Consent::UsageStatistics,
                on: false,
                result: Err(_)
            }
        ));
    }
}
