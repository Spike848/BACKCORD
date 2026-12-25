//! Review Applications, Discord's Member Applications: its tabs, Pending
//! with how many wait, Rejected and Approved; a table of who applied and
//! when; and the application open, with who it's from, Approve and Reject
//! or what was decided, their answers and their account.

use backcord_core::{
    application::{ApplicationInput, ApplicationsPage},
    chat::{ApplicationStatus, JoinRequest},
};
use iced::{
    Alignment, Element, Length, Padding,
    widget::{Space, button, column, container, row, text},
};

use super::View;
use super::{
    Event as Settings, message, moderation,
    people::{self, BUTTON, BUTTON_GLYPH, DISCORD_EPOCH},
};
use crate::{
    app::Message,
    controls,
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    style::{edge, rounded},
    widgets::{RightPress, scroll_view},
};

/// A row of the table, its avatar, and the open application's.
const ROW: f32 = 56.0;
const AVATAR: f32 = 32.0;
const OPEN_AVATAR: f32 = 48.0;
/// The open application's card, beside the table where there's room.
const DETAIL: f32 = 320.0;
/// The table's columns' shares: who, and when.
const NAME: u16 = 3;
const DATE: u16 = 2;
/// The tabs, in Discord's order.
const TABS: [ApplicationStatus; 3] = [
    ApplicationStatus::Pending,
    ApplicationStatus::Rejected,
    ApplicationStatus::Approved,
];

fn review(input: ApplicationInput) -> Message {
    message(Settings::Application(input))
}

/// The pictures of those who applied.
pub fn pictures(page: &ApplicationsPage) -> Vec<String> {
    page.requests
        .iter()
        .map(|request| request.avatar.clone())
        .filter(|url| !url.is_empty())
        .collect()
}

impl<'a> View<'a> {
    /// The tabs, then the tab's applications or Discord's words for none,
    /// and the one open: beside them, or over them on a narrow page.
    pub(super) fn applications_page(self, page: &'a ApplicationsPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut tabs = row![].spacing(8);
        for status in TABS {
            tabs = tabs.push(self.application_tab(page, status));
        }
        let mut parts = column![
            form::headline(theme, backcord_iced_kit::i18n::tr("Review Applications")),
            tabs,
        ]
        .spacing(16)
        .height(Length::Fill);
        // Without a row, the table says it in their place.
        if let Some(error) = page.error.as_ref().filter(|_| !page.requests.is_empty()) {
            parts = parts.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        // Discord lists the newest 100 of a tab, which the order goes by.
        let listed = page.requests.len();
        if listed > 0 && (listed as u64) < page.total {
            parts = parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::t(format!("The newest {listed} of {}", page.total)),
            ));
        }
        let open = page
            .requests
            .iter()
            .find(|request| page.open.as_ref() == Some(&request.id));
        let body: Element<'a, Message> = match open {
            Some(request) if self.roomy() => row![
                self.applications_table(page),
                container(self.application_detail(page, request)).width(DETAIL),
            ]
            .spacing(16)
            .height(Length::Fill)
            .into(),
            Some(request) => self.application_detail(page, request),
            None => self.applications_table(page),
        };
        parts.push(body).into()
    }

    /// A tab: Pending says how many wait, while any do.
    fn application_tab(
        self,
        page: &ApplicationsPage,
        status: ApplicationStatus,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let label = match status {
            ApplicationStatus::Pending if page.pending > 0 => {
                backcord_iced_kit::i18n::t(format!("Pending ({})", page.pending))
            }
            ApplicationStatus::Pending => backcord_iced_kit::i18n::tr("Pending").to_owned(),
            ApplicationStatus::Approved => backcord_iced_kit::i18n::tr("Approved").to_owned(),
            ApplicationStatus::Rejected => backcord_iced_kit::i18n::tr("Rejected").to_owned(),
        };
        let shown = status == page.status;
        crate::widgets::press::press(
            label.as_str(),
            crate::widgets::press::Role::Option { chosen: shown },
            theme.accent,
            (!page.busy).then(|| review(ApplicationInput::Tab(status))),
        )
        .round(8.0, -1.0)
        .wrap(
            button(text(label).size(16).font(MEDIUM).color(if shown {
                theme.text
            } else {
                theme.secondary
            }))
            .padding([6, 12])
            .on_press_maybe((!page.busy).then(|| review(ApplicationInput::Tab(status))))
            .style(controls::lit_style(
                shown.then(|| theme.wash(0.1)),
                theme.wash(if shown { 0.1 } else { 0.06 }),
                8.0,
            )),
        )
    }

    /// The table: its headings, the date's flipping the order, then a row
    /// for each application.
    fn applications_table(self, page: &'a ApplicationsPage) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        if page.requests.is_empty() && !page.busy {
            let words = match &page.error {
                Some(why) => self.unsent(why, review(ApplicationInput::Tab(page.status))),
                None => self.no_applications(page.status),
            };
            return people::card(theme, words).height(Length::Fill).into();
        }
        let dated = crate::widgets::press::key_button(
            backcord_iced_kit::i18n::tr(if page.status == ApplicationStatus::Pending {
                "Applied"
            } else {
                "Reviewed"
            }),
            theme.accent,
            4.0,
            Some(review(ApplicationInput::Sort)),
            button(
                row![
                    elide(if page.status == ApplicationStatus::Pending {
                        backcord_iced_kit::i18n::tr("Applied")
                    } else {
                        backcord_iced_kit::i18n::tr("Reviewed")
                    })
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
                    look.glyph(
                        if page.oldest {
                            Icon::ChevronUp
                        } else {
                            Icon::ChevronDown
                        },
                        16,
                        theme.secondary,
                    ),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding(0)
            .on_press(review(ApplicationInput::Sort))
            .style(|_, _| button::Style::default()),
        );
        let headings = row![
            people::heading(
                backcord_iced_kit::i18n::tr("Name"),
                14.0,
                theme.secondary,
                NAME
            ),
            container(dated).width(Length::FillPortion(DATE)),
            Space::new().width(BUTTON),
        ]
        .spacing(8)
        .padding(Padding {
            top: 12.0,
            right: 12.0,
            bottom: 8.0,
            left: 20.0,
        })
        .align_y(Alignment::Center);
        let list: Element<'a, Message> = if page.requests.is_empty() {
            container(people::placeholders(theme))
                .height(Length::Fill)
                .clip(true)
                .into()
        } else {
            scroll_view(
                column(
                    page.requests
                        .iter()
                        .map(|request| self.application_row(page, request)),
                )
                .padding([4, 8]),
            )
            .height(Length::Fill)
            .into()
        };
        people::card(theme, column![headings, form::rule(theme), list])
            .height(Length::Fill)
            .into()
    }

    /// Discord's words for a tab with none, under a tick on a disc.
    fn no_applications(self, status: ApplicationStatus) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let (title, body) = match status {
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
        let ground = theme.raised;
        let mark = look
            .glyph(Icon::Check, 24, theme.secondary)
            .boxed(56)
            .style(move |_| rounded(ground, 28));
        people::empty(
            mark,
            column![
                text(backcord_iced_kit::i18n::tr(title))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
                text(backcord_iced_kit::i18n::tr(body))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.muted),
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        )
    }

    /// An application's row: who applied and when, or when it was
    /// reviewed; a press opens it, and More Options or a right click opens
    /// the applicant's menu.
    fn application_row(
        self,
        page: &'a ApplicationsPage,
        request: &'a JoinRequest,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let open = page.open.as_ref() == Some(&request.id);
        let more: Element<'a, Message> = look
            .icon_button(
                Icon::EllipsisVertical,
                backcord_iced_kit::i18n::tr("More Options"),
                people::local(people::Event::Menu(request.user_id.clone())),
            )
            .size(BUTTON, BUTTON_GLYPH)
            .fill(theme.raised)
            .radius(BUTTON / 2.0)
            .into();
        let mut names = column![
            elide(request.user.as_str())
                .size(14)
                .font(MEDIUM)
                .color(theme.text)
        ]
        .spacing(1);
        if !request.username.is_empty() {
            names = names.push(
                elide(request.username.as_str())
                    .size(12)
                    .color(theme.secondary),
            );
        }
        let who = row![
            moderation::face(self.cx, &request.avatar, &request.user, AVATAR),
            container(names).width(Length::Fill).clip(true),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let face = crate::widgets::press::key_button(
            request.user.as_str(),
            theme.accent,
            8.0,
            Some(review(ApplicationInput::Open(request.id.clone()))),
            button(
                container(
                    row![
                        container(who).width(Length::FillPortion(NAME)),
                        container(
                            elide(self.date_time(request.dated()))
                                .size(14)
                                .color(theme.secondary)
                        )
                        .width(Length::FillPortion(DATE)),
                        more,
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .center_y(Length::Fill),
            )
            .padding(Padding {
                left: 12.0,
                right: 4.0,
                ..Padding::ZERO
            })
            .width(Length::Fill)
            .height(ROW)
            .on_press(review(ApplicationInput::Open(request.id.clone())))
            .style(controls::lit_style(
                open.then(|| theme.wash(0.1)),
                theme.wash(0.06),
                8.0,
            )),
        );
        let id = request.user_id.as_str();
        RightPress::new(face, move |_| {
            people::local(people::Event::Menu(id.to_owned()))
        })
        .into()
    }

    /// The application open: who it's from, Approve and Reject while it's
    /// pending or what was decided, by whom, when and why, their answers,
    /// and how old their account and the application are.
    fn application_detail(
        self,
        page: &'a ApplicationsPage,
        request: &'a JoinRequest,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let close: Element<'a, Message> = look
            .icon_button(
                Icon::X,
                backcord_iced_kit::i18n::tr("Close"),
                review(ApplicationInput::Open(request.id.clone())),
            )
            .into();
        let mut names = column![
            elide(request.user.as_str())
                .size(18)
                .font(MEDIUM)
                .color(theme.text)
        ]
        .spacing(2);
        if !request.username.is_empty() {
            names = names.push(
                elide(request.username.as_str())
                    .size(16)
                    .font(MEDIUM)
                    .color(theme.secondary),
            );
        }
        let who = row![
            moderation::face(self.cx, &request.avatar, &request.user, OPEN_AVATAR),
            container(names).width(Length::Fill).clip(true),
            close,
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let mut card = column![who].spacing(16).padding(16);
        card = card.push(if page.status == ApplicationStatus::Pending {
            self.decisions(page, request)
        } else {
            self.decided(page.status, request)
        });
        for (question, answer) in &request.answers {
            card = card.push(
                column![
                    text(question.as_str())
                        .size(14)
                        .font(MEDIUM)
                        .color(theme.secondary),
                    text(answer.as_str()).size(16).color(theme.text),
                ]
                .spacing(4),
            );
        }
        card = card.push(self.applicant_account(request));
        people::card(theme, scroll_view(card).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// Approve and Reject, each its mark over its word.
    fn decisions(self, page: &ApplicationsPage, request: &JoinRequest) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let decision =
            |icon: Icon, label: &'static str, input: ApplicationInput| -> Element<'a, Message> {
                let (mark, ink) = if page.busy {
                    (theme.faint, theme.faint)
                } else {
                    (theme.secondary, theme.text)
                };
                crate::widgets::press::key_button(
                    backcord_iced_kit::i18n::tr(label),
                    theme.accent,
                    8.0,
                    (!page.busy).then(|| review(input.clone())),
                    button(
                        column![
                            look.glyph(icon, 24, mark),
                            text(backcord_iced_kit::i18n::tr(label))
                                .size(14)
                                .font(MEDIUM)
                                .color(ink),
                        ]
                        .spacing(4)
                        .width(Length::Fill)
                        .align_x(Alignment::Center),
                    )
                    .padding(8)
                    .width(Length::Fill)
                    .on_press_maybe((!page.busy).then(|| review(input)))
                    .style(controls::lit_style(None, theme.wash(0.06), 8.0)),
                )
            };
        column![
            form::rule(theme),
            row![
                decision(
                    Icon::CircleCheckFilled,
                    "Approve",
                    ApplicationInput::Approve(request.id.clone()),
                ),
                decision(
                    Icon::CircleXFilled,
                    "Reject",
                    ApplicationInput::Reject(request.id.clone()),
                ),
            ]
            .spacing(8),
            form::rule(theme),
        ]
        .spacing(8)
        .into()
    }

    /// What was decided on an application, in a box: by whom, when, and a
    /// rejection's reason.
    fn decided(self, status: ApplicationStatus, request: &'a JoinRequest) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let (icon, ink, label) = if status == ApplicationStatus::Approved {
            (
                Icon::CircleCheckFilled,
                crate::style::good(theme),
                "Approved",
            )
        } else {
            (Icon::CircleXFilled, theme.danger, "Rejected")
        };
        let mut words = column![
            text(backcord_iced_kit::i18n::tr(label))
                .size(16)
                .font(MEDIUM)
                .color(theme.text)
        ]
        .spacing(2);
        let by = request
            .reviewed_by
            .as_ref()
            .map(|name| backcord_iced_kit::i18n::t(format!("By {name}")));
        let at = (request.reviewed_ms > 0).then(|| self.date_time(request.reviewed_ms));
        let line: Vec<String> = by.into_iter().chain(at).collect();
        if !line.is_empty() {
            words = words.push(text(line.join(" • ")).size(14).color(theme.secondary));
        }
        if let Some(reason) = &request.rejection_reason {
            words = words.push(
                text(backcord_iced_kit::i18n::t(format!("Reason: {reason}")))
                    .size(14)
                    .color(theme.secondary),
            );
        }
        boxed(
            theme,
            row![
                look.glyph(icon, 32, ink),
                container(words).width(Length::Fill)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
    }

    /// Since when the applicant is on Discord, and when they applied.
    fn applicant_account(self, request: &JoinRequest) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let line = |label: &'static str, ms: u64| -> Element<'a, Message> {
            row![
                container(
                    text(backcord_iced_kit::i18n::tr(label))
                        .size(14)
                        .color(theme.secondary)
                )
                .width(Length::Fill),
                text(self.date_time(ms))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
            ]
            .spacing(8)
            .into()
        };
        let mut lines = column![].spacing(8);
        if let Ok(id) = request.user_id.parse::<u64>() {
            lines = lines.push(line("Discord Join Date", (id >> 22) + DISCORD_EPOCH));
        }
        lines = lines.push(line("Application Date", request.created_ms));
        column![
            text(backcord_iced_kit::i18n::tr("Account"))
                .size(14)
                .font(SEMIBOLD)
                .color(theme.muted),
            boxed(theme, lines),
        ]
        .spacing(8)
        .into()
    }
}

/// A box with an edge inside the open application's card.
fn boxed<'a>(
    theme: &crate::theme::Theme,
    inside: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let line = theme.line;
    container(inside)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: edge(line, 8.0),
            ..Default::default()
        })
        .into()
}
