//! Data & Privacy ("How Discord Uses My Data") and the email settings
//! of Notifications, on the Discord account: the data request with its
//! choice of what to include, what Discord says of the last one, the
//! consents to use data to improve and to personalize Discord, and the
//! kinds of email Discord sends. The core reads them each time their page
//! shows (`AppState::data_privacy`).

use backcord_core::{
    application::{Action, DataInput, EMAIL_KINDS, REQUEST_KINDS, RequestBlock},
    chat::Consent,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element,
    widget::{column, text},
};

use crate::settings::{Event, Page, Settings};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    form::{self, switch},
};

/// Discord's help pages on what each does.
const HELP: &str = "https://support.discord.com/hc/articles/";
const DATA_PACKAGE: &str = "360004957991";
const PERSONALIZATION: &str = "21865322754327";
const STATISTICS: &str = "360004109911";

/// What's done on the data section and the email settings.
#[derive(Clone, Debug)]
pub enum DataEvent {
    Do(DataInput),
    /// Opens one of Discord's help pages, by its article.
    Learn(&'static str),
}

fn message(input: DataInput) -> Message {
    Message::Settings(Event::Data(DataEvent::Do(input)))
}

impl Settings {
    pub(in crate::settings) fn data_event(&self, event: DataEvent, cx: &mut Cx<'_>) {
        match event {
            DataEvent::Do(input) => cx.dispatch(Action::Data(input)),
            DataEvent::Learn(article) => crate::browser::open(&format!("{HELP}{article}")),
        }
    }
}

impl<'a> Page<'a> {
    /// Data & Privacy: what Discord does with the account's data.
    pub(in crate::settings) fn data_privacy_page(self) -> Element<'a, Message> {
        let mut parts = vec![form::title(self.cx.look.theme, tr("Data & Privacy"))];
        match self.needs_discord() {
            Some(note) => parts.push(note),
            None => parts.extend(self.data_usage_parts()),
        }
        form::page(parts)
    }

    fn data_usage_parts(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let state = self.cx.state;
        let data = &state.data_privacy;
        let on = self.linked() || state.preview;
        let learn = |article: &'static str| -> Element<'a, Message> {
            action(
                theme,
                tr("Learn more"),
                Kind::Plain,
                Some(Message::Settings(Event::Data(DataEvent::Learn(article)))),
            )
            .small()
            .into()
        };
        let mut parts = vec![form::heading(theme, tr("HOW DISCORD USES MY DATA"))];
        if let Some(error) = &data.consents.error {
            // Without them the switches under it can't be used.
            parts.push(form::beside(
                form::error(theme, t(error.clone())),
                action(
                    theme,
                    tr("Retry"),
                    Kind::Plain,
                    Some(message(DataInput::LoadPrivacy)),
                ),
            ));
        } else if let Some(error) = &data.error {
            parts.push(form::error(theme, t(error.clone())).into());
        }
        let consents = data.consents.value;
        for (consent, title, description, article) in [
            (
                Consent::UsageStatistics,
                tr("Use data to improve Discord"),
                tr(
                    "Allows us to use and process your information to understand and improve our services.",
                ),
                STATISTICS,
            ),
            (
                Consent::Personalization,
                tr("Use data to personalize my Discord experience"),
                tr(
                    "Allows Discord to use information, such as who you talk to and what games you play, to personalize Discord for you.",
                ),
                PERSONALIZATION,
            ),
        ] {
            let shown = consents.is_some_and(|consents| consents.of(consent));
            parts.push(
                switch(
                    title,
                    shown,
                    (on && consents.is_some())
                        .then(|| message(DataInput::Consent(consent, !shown))),
                )
                .description(description)
                .view(look),
            );
            parts.push(learn(article));
        }
        if data.asking_statistics {
            parts.push(form::card(
                theme,
                column![
                    form::heading(theme, tr("Are you sure?")),
                    form::note(
                        theme,
                        tr(
                            "This will stop processing new data for analytics. You will lose access to new experimental features and usage-based improvements to features like voice chat. If you'd like to further assert your right to object to our processing of your data, email privacy@discord.com.",
                        ),
                    ),
                    form::buttons([
                        action(
                            theme,
                            tr("No, take me back!"),
                            Kind::Plain,
                            Some(message(DataInput::AnswerStatistics(false))),
                        )
                        .into(),
                        action(
                            theme,
                            tr("Yes, I'm sure"),
                            Kind::Danger,
                            Some(message(DataInput::AnswerStatistics(true))),
                        )
                        .into(),
                    ]),
                ]
                .spacing(8),
            ));
        }
        parts.push(form::heading(theme, tr("REQUEST ALL OF MY DATA")));
        let block = state.data_request_block();
        let harvest = data.harvest.value.as_ref().and_then(Option::as_ref);
        let pending = harvest.filter(|harvest| harvest.pending);
        let notice = match block {
            Some(RequestBlock::NotVerified) => Some(tr(
                "You must verify your email to request your data. You can do so in Account Settings.",
            )
            .to_owned()),
            Some(RequestBlock::Staff) => Some(tr("Staff accounts cannot request data harvests.").to_owned()),
            Some(RequestBlock::Until(ms)) => Some(t(format!(
                "You recently requested a copy of your data. You can request again on {}.",
                backcord_core::clock::profile_day(ms / 1000)
            ))),
            None => None,
        };
        parts.push(form::beside(
            column![
                text(tr("Request all of my data")).size(16).color(theme.text),
                form::note(
                    theme,
                    tr("Get a copy of the data Discord keeps about you, which Discord emails once it's ready."),
                ),
            ]
            .spacing(2),
            action(
                theme,
                tr("Request My Data"),
                Kind::Primary,
                (on && block.is_none() && data.request.is_none() && !data.harvest.loading)
                    .then(|| message(DataInput::Request(true))),
            ),
        ));
        if let Some(pending) = pending {
            parts.push(form::note(
                theme,
                t(format!(
                    "We're preparing your data. We'll email it to {} when it's ready.",
                    pending.email
                )),
            ));
        }
        if let Some(notice) = notice {
            parts.push(form::note(theme, notice));
        }
        parts.push(learn(DATA_PACKAGE));
        if let Some(dialog) = &data.request {
            let mut body = column![form::heading(theme, tr("Submit Data Request"))].spacing(8);
            if dialog.done {
                body = body
                    .push(form::heading(theme, tr("Request received")))
                    .push(form::note(
                        theme,
                        t(format!(
                            "We're preparing your data. We'll email it to {} when it's ready.",
                            harvest.map_or("", |harvest| harvest.email.as_str())
                        )),
                    ))
                    .push(form::buttons([action(
                        theme,
                        tr("Okay"),
                        Kind::Primary,
                        Some(message(DataInput::Request(false))),
                    )
                    .into()]));
            } else {
                body = body.push(form::note(
                    theme,
                    tr("Choose what to include. Your account information is always included."),
                ));
                for (index, (_, label)) in REQUEST_KINDS.iter().enumerate() {
                    body = body.push(
                        switch(
                            tr(label),
                            dialog.chosen[index],
                            (!dialog.busy).then(|| message(DataInput::Kind(index))),
                        )
                        .view(look),
                    );
                }
                if let Some(error) = &dialog.error {
                    body = body.push(form::error(theme, t(error.clone())));
                }
                let ready = !dialog.busy && dialog.chosen.contains(&true);
                body = body.push(form::buttons([
                    action(
                        theme,
                        tr("I've changed my mind"),
                        Kind::Plain,
                        (!dialog.busy).then(|| message(DataInput::Request(false))),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Request My Data"),
                        Kind::Primary,
                        ready.then(|| message(DataInput::SubmitRequest)),
                    )
                    .into(),
                ]));
            }
            parts.push(form::card(theme, body));
        }
        parts
    }

    /// Notifications' email settings, for the linked Discord account.
    pub(in crate::settings) fn email_parts(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let state = self.cx.state;
        let data = &state.data_privacy;
        let mut parts = vec![form::heading(theme, tr("EMAIL NOTIFICATIONS"))];
        match (&data.email.value, &data.email.error) {
            (Some(settings), _) => {
                for (kind, title, description) in EMAIL_KINDS {
                    if !settings.has(kind) {
                        continue;
                    }
                    let shown = settings.on(kind);
                    parts.push(
                        switch(
                            tr(title),
                            shown,
                            Some(message(DataInput::Email(kind.to_owned(), !shown))),
                        )
                        .description(tr(description))
                        .view(look),
                    );
                }
            }
            (None, Some(_)) => parts.push(form::beside(
                form::error(theme, tr("Something went wrong...")),
                action(
                    theme,
                    tr("Retry"),
                    Kind::Plain,
                    Some(message(DataInput::LoadEmail)),
                ),
            )),
            (None, None) => parts.push(form::coming(theme, tr("Loading..."))),
        }
        if let Some(error) = &data.error {
            parts.push(form::error(theme, t(error.clone())).into());
        }
        parts
    }
}
