//! Review Applications, Discord's Member Applications: its tabs, Pending
//! with how many wait, Approved and Rejected; each application with who
//! applied and when, opening to their answers, and Approve and Reject on a
//! pending one.

use backcord_core::{
    application::{ApplicationInput, ApplicationsPage},
    chat::{ApplicationStatus, JoinRequest},
    clock,
};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, row, text},
};

use super::View;
use super::{Event as Settings, message};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::BOLD,
    form,
    style::rounded,
    widgets::scroll_view,
};

fn review(input: ApplicationInput) -> Message {
    message(Settings::Application(input))
}

impl<'a> View<'a> {
    /// The tabs, then the tab's applications or Discord's words for none.
    pub(super) fn applications_page(self, page: &'a ApplicationsPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut tabs = row![].spacing(form::TIGHT);
        for status in ApplicationStatus::ALL {
            let label = match status {
                ApplicationStatus::Pending => {
                    backcord_iced_kit::i18n::t(format!("Pending ({})", page.pending))
                }
                ApplicationStatus::Approved => backcord_iced_kit::i18n::tr("Approved").to_owned(),
                ApplicationStatus::Rejected => backcord_iced_kit::i18n::tr("Rejected").to_owned(),
            };
            let kind = if status == page.status {
                Kind::Primary
            } else {
                Kind::Plain
            };
            tabs = tabs.push(action(
                theme,
                label,
                kind,
                (!page.busy).then(|| review(ApplicationInput::Tab(status))),
            ));
        }
        let mut parts = column![
            form::title(theme, backcord_iced_kit::i18n::tr("Review Applications")),
            tabs,
        ]
        .spacing(form::GAP);
        if let Some(error) = &page.error {
            parts = parts.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        if page.requests.is_empty() && !page.busy {
            let (title, body) = match page.status {
                ApplicationStatus::Pending => (
                    "There are no pending applications.",
                    "You'll be able to manage new member applications here.",
                ),
                ApplicationStatus::Approved => (
                    "There are no approved applications.",
                    "You'll be able to view approved member applications here.",
                ),
                ApplicationStatus::Rejected => (
                    "There are no rejected applications.",
                    "You'll be able to view rejected applications here.",
                ),
            };
            return parts
                .push(
                    column![
                        text(backcord_iced_kit::i18n::tr(title))
                            .size(16)
                            .font(BOLD)
                            .color(theme.text),
                        form::note(theme, backcord_iced_kit::i18n::tr(body)),
                    ]
                    .spacing(4),
                )
                .into();
        }
        let mut list = column![].spacing(8);
        for request in &page.requests {
            list = list.push(self.application_card(page, request));
        }
        parts
            .push(scroll_view(list).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// An application: who applied and when, its answers once open, and
    /// Approve and Reject while it's pending.
    fn application_card(
        self,
        page: &'a ApplicationsPage,
        request: &'a JoinRequest,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let applied = clock::date(request.created_ms / 1000)
            .map(|day| backcord_iced_kit::i18n::t(day.format("%b %-d, %Y").to_string()))
            .unwrap_or_default();
        let mut head = row![
            button(
                column![
                    text(request.user.clone())
                        .size(16)
                        .font(BOLD)
                        .color(theme.text),
                    text(applied).size(12).color(theme.secondary),
                ]
                .spacing(2)
                .width(Length::Fill),
            )
            .padding(0)
            .style(|_, _| button::Style::default())
            .on_press(review(ApplicationInput::Open(request.id.clone()))),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if page.status == ApplicationStatus::Pending {
            let ready = !page.busy;
            head = head
                .push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Reject"),
                    Kind::Danger,
                    ready.then(|| review(ApplicationInput::Reject(request.id.clone()))),
                ))
                .push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Approve"),
                    Kind::Primary,
                    ready.then(|| review(ApplicationInput::Approve(request.id.clone()))),
                ));
        }
        let mut card = column![head].spacing(8);
        if page.open.as_ref() == Some(&request.id) {
            for (question, answer) in &request.answers {
                card = card.push(
                    column![
                        text(question.clone())
                            .size(12)
                            .font(BOLD)
                            .color(theme.secondary),
                        text(answer.clone()).size(14).color(theme.text),
                    ]
                    .spacing(2),
                );
            }
            if let Some(reason) = &request.rejection_reason {
                card = card.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::t(format!("Reason: {reason}")),
                ));
            }
        }
        let sunken = theme.sunken;
        container(card)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| rounded(sunken, 8))
            .into()
    }
}
