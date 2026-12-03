//! The account's data and email, as Discord's Privacy & Safety (How
//! Discord Uses My Data) and its email settings show them: a request for
//! a copy of all the account's data, with the kinds of data to include, and
//! what Discord says of the last one; the consents to use data to improve
//! and to personalize Discord, switching the first off asking first as
//! Discord's client does; and the kinds of email Discord sends. Each is
//! read as its page shows. See "Data and email" in docs/discord/README.md.

use super::*;
use crate::chat::{Consent, Consents, DataAnswer, DataAsk, EmailSettings, Harvest};

/// What a request for the data can include, as Discord's client names each
/// (the kind Discord's request takes, and its label); account information
/// always goes with them.
pub const REQUEST_KINDS: [(&str, &str); 5] = [
    ("messages", "Messages"),
    ("guilds", "Servers"),
    ("activities", "Activities"),
    ("analytics", "Your Activity"),
    ("zendesk", "Support Tickets"),
];

/// The kinds of email Discord's settings list, in its order: what Discord
/// calls each, the title of its row and what it sends.
pub const EMAIL_KINDS: [(&str, &str, &str); 5] = [
    (
        "communication",
        "Communication Emails",
        "Receive emails for missed calls and messages.",
    ),
    (
        "social",
        "Social Emails",
        "Receive emails for missed calls, messages, and message digests.",
    ),
    (
        "tips",
        "Tip Emails",
        "Receive emails about product updates, our newest features, improvements and bug fixes.",
    ),
    (
        "recommendations_and_events",
        "Recommendations Emails",
        "Receive emails with helpful advice on how to use Discord and information on lesser known features.",
    ),
    (
        "updates_and_announcements",
        "Announcements and Update Emails",
        "Receive emails for friend requests, new friend suggestions, and events in your server.",
    ),
];

/// What the data section and the email settings show.
#[derive(Clone, Debug, Default)]
pub struct DataPrivacy {
    /// The account's latest data request; none inside when it made none.
    pub harvest: Loaded<Option<Harvest>>,
    pub consents: Loaded<Consents>,
    pub email: Loaded<EmailSettings>,
    /// The dialog that asks for the data, while it's open.
    pub request: Option<RequestDialog>,
    /// Switching "Use data to improve Discord" off is being asked about.
    pub asking_statistics: bool,
    /// Why the last change was refused.
    pub error: Option<String>,
}

/// The dialog that asks for a copy of the data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestDialog {
    /// Whether each of [`REQUEST_KINDS`] is included.
    pub chosen: [bool; REQUEST_KINDS.len()],
    pub busy: bool,
    pub error: Option<String>,
    /// Discord took the request.
    pub done: bool,
}

/// Why the data can't be asked for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestBlock {
    /// The email isn't verified.
    NotVerified,
    /// A Discord employee's account.
    Staff,
    /// The last request holds it off until then, in Unix milliseconds.
    Until(u64),
}

impl DataPrivacy {
    /// Why the data can't be asked for, if it can't; `verified` is whether
    /// the account's email is (true while it isn't known).
    pub fn block(&self, verified: bool, now: u64) -> Option<RequestBlock> {
        if !verified {
            return Some(RequestBlock::NotVerified);
        }
        let harvest = self.harvest.value.as_ref()?.as_ref()?;
        if harvest.staff {
            return Some(RequestBlock::Staff);
        }
        harvest
            .again_at
            .filter(|again| *again > now)
            .map(RequestBlock::Until)
    }
}

impl AppState {
    /// Why the Discord account's data can't be asked for now.
    pub fn data_request_block(&self) -> Option<RequestBlock> {
        let verified = self
            .security
            .info
            .value
            .as_ref()
            .is_none_or(|info| info.verified);
        self.data_privacy.block(verified, crate::clock::now_ms())
    }
}

/// Something done on the data section or the email settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataInput {
    /// Privacy & Safety showed: the request and the consents are read again.
    LoadPrivacy,
    /// The email settings showed: they're read again.
    LoadEmail,
    /// Opens the dialog that asks for the data, or with false closes it.
    Request(bool),
    /// Includes or leaves out one of [`REQUEST_KINDS`].
    Kind(usize),
    /// Sends the request.
    SubmitRequest,
    /// Turns a consent on or off; switching "improve" off asks first.
    Consent(Consent, bool),
    /// The answer to that question: yes switches it off.
    AnswerStatistics(bool),
    /// Turns a kind of email on or off, by what Discord calls it.
    Email(String, bool),
}

fn preview_consents() -> Consents {
    Consents {
        personalization: true,
        usage_statistics: true,
    }
}

fn preview_email() -> EmailSettings {
    EmailSettings {
        categories: EMAIL_KINDS
            .iter()
            .map(|(kind, ..)| ((*kind).to_owned(), *kind != "recommendations_and_events"))
            .collect(),
    }
}

impl Application {
    pub(super) fn data_input(&mut self, input: DataInput) -> Vec<Effect> {
        match input {
            DataInput::LoadPrivacy => self.load_data_privacy(),
            DataInput::LoadEmail => self.load_email_settings(),
            DataInput::Request(open) => {
                let free = open && self.state.data_request_block().is_none();
                let data = &mut self.state.data_privacy;
                if data.request.as_ref().is_some_and(|dialog| dialog.busy) {
                    return vec![];
                }
                data.request = free.then_some(RequestDialog {
                    chosen: [true; REQUEST_KINDS.len()],
                    busy: false,
                    error: None,
                    done: false,
                });
                vec![]
            }
            DataInput::Kind(index) => {
                if let Some(dialog) = self
                    .state
                    .data_privacy
                    .request
                    .as_mut()
                    .filter(|dialog| !dialog.busy && !dialog.done)
                    && let Some(chosen) = dialog.chosen.get_mut(index)
                {
                    *chosen = !*chosen;
                    dialog.error = None;
                }
                vec![]
            }
            DataInput::SubmitRequest => self.submit_data_request(),
            DataInput::Consent(consent, on) => {
                if consent == Consent::UsageStatistics && !on {
                    self.state.data_privacy.asking_statistics = true;
                    return vec![];
                }
                self.set_consent(consent, on)
            }
            DataInput::AnswerStatistics(off) => {
                let asked = std::mem::take(&mut self.state.data_privacy.asking_statistics);
                if asked && off {
                    return self.set_consent(Consent::UsageStatistics, false);
                }
                vec![]
            }
            DataInput::Email(category, on) => self.set_email_category(category, on),
        }
    }

    fn load_data_privacy(&mut self) -> Vec<Effect> {
        let data = &mut self.state.data_privacy;
        if self.state.preview {
            data.harvest.value.get_or_insert(None);
            data.consents.value.get_or_insert_with(preview_consents);
            return vec![];
        }
        let mut effects = vec![];
        if data.harvest.start() {
            effects.push(Effect::Backend(Command::Discord(DiscordCommand::Data(
                DataAsk::Harvest,
            ))));
        }
        if data.consents.start() {
            effects.push(Effect::Backend(Command::Discord(DiscordCommand::Data(
                DataAsk::Consents,
            ))));
        }
        effects
    }

    fn load_email_settings(&mut self) -> Vec<Effect> {
        let email = &mut self.state.data_privacy.email;
        if self.state.preview {
            email.value.get_or_insert_with(preview_email);
            return vec![];
        }
        if !email.start() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Data(
            DataAsk::EmailSettings,
        )))]
    }

    fn submit_data_request(&mut self) -> Vec<Effect> {
        let preview = self.state.preview;
        let Some(dialog) = self
            .state
            .data_privacy
            .request
            .as_mut()
            .filter(|dialog| !dialog.busy && !dialog.done)
        else {
            return vec![];
        };
        let kinds: Vec<String> = REQUEST_KINDS
            .iter()
            .zip(dialog.chosen)
            .filter(|(_, chosen)| *chosen)
            .map(|((kind, _), _)| (*kind).to_owned())
            .collect();
        if kinds.is_empty() {
            return vec![];
        }
        if preview {
            dialog.error = Some("The preview can't ask Discord for your data.".into());
            return vec![];
        }
        dialog.busy = true;
        dialog.error = None;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Data(
            DataAsk::RequestHarvest(kinds),
        )))]
    }

    fn set_consent(&mut self, consent: Consent, on: bool) -> Vec<Effect> {
        let data = &mut self.state.data_privacy;
        let Some(consents) = data.consents.value.as_mut() else {
            return vec![];
        };
        data.error = None;
        consents.set(consent, on);
        if self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Data(
            DataAsk::SetConsent(consent, on),
        )))]
    }

    fn set_email_category(&mut self, category: String, on: bool) -> Vec<Effect> {
        let data = &mut self.state.data_privacy;
        let Some(email) = data
            .email
            .value
            .as_mut()
            .filter(|email| email.has(&category))
        else {
            return vec![];
        };
        data.error = None;
        email.set(&category, on);
        if self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Data(
            DataAsk::SetEmail(category, on),
        )))]
    }

    pub(super) fn data_answered(&mut self, answer: DataAnswer) {
        let data = &mut self.state.data_privacy;
        match answer {
            DataAnswer::Harvest(result) => data.harvest.finish(result),
            DataAnswer::Consents(result) => data.consents.finish(result),
            DataAnswer::EmailSettings(result) => data.email.finish(result),
            DataAnswer::Requested(result) => match result {
                Ok(harvest) => {
                    data.harvest.value = Some(Some(harvest));
                    if let Some(dialog) = data.request.as_mut() {
                        dialog.busy = false;
                        dialog.done = true;
                    }
                }
                Err(error) => {
                    tracing::info!(error, "Discord refused the data request");
                    if let Some(dialog) = data.request.as_mut() {
                        dialog.busy = false;
                        dialog.error = Some(error);
                    }
                }
            },
            DataAnswer::ConsentSet {
                consent,
                on,
                result,
            } => match result {
                Ok(consents) => data.consents.value = Some(consents),
                Err(error) => {
                    // Back as it was.
                    if let Some(consents) = data.consents.value.as_mut() {
                        consents.set(consent, !on);
                    }
                    data.error = Some(error);
                }
            },
            DataAnswer::EmailSet {
                category,
                on,
                result,
            } => match result {
                Ok(email) => data.email.value = Some(email),
                Err(error) => {
                    if let Some(email) = data.email.value.as_mut() {
                        email.set(&category, !on);
                    }
                    data.error = Some(error);
                }
            },
        }
    }
}
