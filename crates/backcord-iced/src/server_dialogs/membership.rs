//! A Discord server's rules and questions for its members (`state.membership`):
//! its form, with its rules to agree to, its questions to answer and
//! whether the account's email is verified, then its onboarding questions
//! one at a time, each choice a row to tick, or a dropdown list for a
//! question that has one, with the channels and roles the choices picked
//! give.

use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::{MembershipStep, Navigation},
    chat::{MemberAnswer, MemberField, MemberFieldKind, MemberOption, MemberQuestion},
};
use backcord_iced_kit::{i18n::tr, widgets::scroll_view};
use iced::{
    Border, Element, Length,
    widget::{Space, button, column, container, row, text},
};

use super::{Event, NARROW, View, message};
use crate::{
    app::Message,
    controls::{Kind, action, bar},
    dialog::buttons,
    form,
    style::rounded,
    widgets::{
        Pic,
        press::{Role, key_row},
    },
};

/// The fields' ids, one for each of a form's at most five.
pub(super) const FIELDS: [&str; 5] = [
    "member-field-0",
    "member-field-1",
    "member-field-2",
    "member-field-3",
    "member-field-4",
];
/// How tall a question's choices get before they scroll.
const CHOICES_HEIGHT: f32 = 360.0;
/// A choice's emoji.
const EMOJI: u32 = 24;

/// How far through `count` steps: a piece for each, those `done` lit.
pub(super) fn steps<'a>(
    theme: &crate::theme::Theme,
    done: usize,
    count: usize,
) -> Element<'a, Message> {
    let mut line = row![].spacing(4).width(Length::Fill);
    for at in 0..count {
        let ink = if at < done {
            crate::style::good(theme)
        } else {
            theme.wash(0.12)
        };
        line = line.push(bar(ink, Length::Fill, 4).style(move |_| rounded(ink, 2.0)));
    }
    line.into()
}

impl<'a> View<'a> {
    pub(super) fn membership_view(self) -> Option<Element<'a, Message>> {
        // `open` draws this only while the dialog is shown.
        let dialog = self.cx.state.membership.as_ref()?;
        let theme = self.cx.look.theme;
        let close = message(Event::CloseMembership);
        let name = if dialog.name.is_empty() {
            tr("this server").to_owned()
        } else {
            dialog.name.clone()
        };
        let mut body = vec![self.cx.look.dialog_head(
            backcord_iced_kit::i18n::t(format!("Channels & Roles of {name}")),
            close.clone(),
        )];
        let gate = dialog.gate.as_ref();
        let mut row_: Vec<Element<'a, Message>> = vec![];
        if dialog.loading {
            body.push(form::coming(theme, tr("Loading...")));
        } else if let Some(gate) = gate {
            match dialog.step {
                MembershipStep::Form => {
                    body.push(form::note(
                        theme,
                        tr("Complete these steps before you can start talking."),
                    ));
                    if let Some(description) = &gate.description {
                        body.push(form::note_in(description.as_str(), theme.secondary));
                    }
                    let mut fields = column![].spacing(18);
                    for (at, field) in gate.form.iter().enumerate() {
                        fields = fields.push(self.member_field(at, field));
                    }
                    body.push(
                        container(scroll_view(fields.padding(iced::Padding {
                            right: 12.0,
                            ..iced::Padding::ZERO
                        })))
                        .max_height(CHOICES_HEIGHT + 60.0)
                        .into(),
                    );
                    row_.push(action(theme, tr("Cancel"), Kind::Ghost, Some(close.clone())).into());
                    row_.push(
                        action(
                            theme,
                            tr("Submit"),
                            Kind::Primary,
                            (dialog.form_ready() && !dialog.sending)
                                .then(|| message(Event::SendMemberForm)),
                        )
                        .into(),
                    );
                }
                MembershipStep::Waiting => {
                    body.push(form::heading(theme, tr("Membership In Review")));
                    body.push(form::note(
                        theme,
                        tr("Your application was sent. The server's moderators will review it, and Discord will let you know."),
                    ));
                    row_.push(
                        action(
                            theme,
                            tr("Withdraw"),
                            Kind::Danger,
                            (!dialog.sending).then(|| message(Event::AskWithdraw(true))),
                        )
                        .into(),
                    );
                    row_.push(
                        action(theme, tr("Close"), Kind::Primary, Some(close.clone())).into(),
                    );
                }
                MembershipStep::Withdraw => {
                    body.push(form::note(
                        theme,
                        backcord_iced_kit::i18n::t(format!(
                            "Are you sure you want to withdraw your application from {name}?"
                        )),
                    ));
                    row_.push(
                        action(
                            theme,
                            tr("Never Mind"),
                            Kind::Ghost,
                            (!dialog.sending).then(|| message(Event::AskWithdraw(false))),
                        )
                        .into(),
                    );
                    row_.push(
                        action(
                            theme,
                            tr("Withdraw"),
                            Kind::Danger,
                            (!dialog.sending).then(|| message(Event::Withdraw)),
                        )
                        .into(),
                    );
                }
                MembershipStep::Question(at) => {
                    let count = gate.questions.len();
                    let question = gate.questions.get(at)?;
                    // Each question passed, and this one once answered.
                    if count > 1 {
                        let done = at + usize::from(dialog.answered(at));
                        body.push(steps(theme, done, count));
                    }
                    body.push(form::heading(
                        theme,
                        backcord_iced_kit::i18n::t(format!("QUESTION {} OF {count}", at + 1)),
                    ));
                    body.push(
                        text(question.title.as_str())
                            .size(18)
                            .font(backcord_iced_kit::fonts::BOLD)
                            .color(theme.text)
                            .into(),
                    );
                    body.push(form::note(
                        theme,
                        match (question.single, question.required) {
                            (true, true) => tr("Pick one."),
                            (true, false) => tr("Pick one, if you like."),
                            (false, true) => tr("Pick at least one."),
                            (false, false) => tr("Pick as many as you like."),
                        },
                    ));
                    if question.dropdown {
                        body.push(self.member_dropdown(at, question, &dialog.chosen));
                    } else {
                        let mut choices = column![].spacing(8);
                        for option in &question.options {
                            let chosen = dialog.chosen.contains(&option.id);
                            choices = choices.push(self.member_choice(
                                at,
                                option,
                                chosen,
                                question.single,
                            ));
                        }
                        body.push(
                            container(scroll_view(choices.padding(iced::Padding {
                                right: 12.0,
                                ..iced::Padding::ZERO
                            })))
                            .max_height(CHOICES_HEIGHT)
                            .into(),
                        );
                    }
                    for words in self.member_grants(&dialog.server, question, &dialog.chosen) {
                        body.push(form::note_in(words, theme.secondary));
                    }
                    let ready = dialog.answered(at) && !dialog.sending;
                    row_.push(if at > 0 {
                        action(
                            theme,
                            tr("Back"),
                            Kind::Ghost,
                            (!dialog.sending).then(|| message(Event::MemberQuestion(at - 1))),
                        )
                        .into()
                    } else {
                        action(theme, tr("Cancel"), Kind::Ghost, Some(close.clone())).into()
                    });
                    row_.push(if at + 1 < count {
                        action(
                            theme,
                            tr("Next"),
                            Kind::Primary,
                            ready.then(|| message(Event::MemberQuestion(at + 1))),
                        )
                        .into()
                    } else {
                        action(
                            theme,
                            tr("Finish"),
                            Kind::Primary,
                            ready.then(|| message(Event::FinishOnboarding)),
                        )
                        .into()
                    });
                }
                MembershipStep::Nothing => {
                    body.push(form::note(
                        theme,
                        tr("This server doesn't ask its members anything."),
                    ));
                    row_.push(
                        action(theme, tr("Close"), Kind::Primary, Some(close.clone())).into(),
                    );
                }
            }
        }
        if dialog.sending {
            body.push(form::note(theme, tr("Sending...")));
        }
        if let Some(error) = &dialog.error {
            body.push(form::note_in(
                backcord_iced_kit::i18n::t(error),
                theme.danger_text,
            ));
            if gate.is_none() {
                row_.push(action(theme, tr("Close"), Kind::Ghost, Some(close.clone())).into());
                row_.push(
                    action(
                        theme,
                        tr("Open in browser"),
                        Kind::Primary,
                        Some(message(Event::MembershipBrowser)),
                    )
                    .into(),
                );
            }
        }
        // Browse Channels, which such a server's list has no row for, as
        // Discord's page has it beside the questions.
        if dialog.asked
            && gate.is_some()
            && matches!(
                dialog.step,
                MembershipStep::Question(_) | MembershipStep::Nothing
            )
            && matches!(&self.cx.state.navigation, Navigation::Server(open) if *open == dialog.server)
        {
            row_.insert(
                0,
                action(
                    theme,
                    tr("Browse channels"),
                    Kind::Ghost,
                    Some(Message::Side(crate::sidebar::Event::Browse)),
                )
                .into(),
            );
        }
        if !row_.is_empty() {
            body.push(buttons(row_));
        }
        Some(self.cx.look.framed(body, NARROW + 40.0, close))
    }

    /// One field of the form: the rules with their box to tick, a field to
    /// type in, or the choices.
    fn member_field(self, at: usize, field: &'a MemberField) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let dialog = self.cx.state.membership.as_ref();
        let answer = dialog
            .and_then(|dialog| dialog.answers.get(at))
            .unwrap_or(&MemberAnswer::Nothing);
        let label = if field.label.is_empty() && field.kind == MemberFieldKind::Verification {
            tr("Verify your email.").to_owned()
        } else {
            field.label.clone()
        };
        let label = if field.required {
            format!("{label} *")
        } else {
            label
        };
        let mut parts = column![
            text(label)
                .size(16)
                .font(backcord_iced_kit::fonts::BOLD)
                .color(theme.text)
        ]
        .spacing(8);
        if let Some(description) = &field.description {
            parts = parts.push(form::note(theme, description.as_str()));
        }
        match field.kind {
            MemberFieldKind::Rules => {
                let mut rules = column![].spacing(8);
                for (number, rule) in field.rules.iter().enumerate() {
                    rules = rules.push(
                        row![
                            text(format!("{}.", number + 1))
                                .size(14)
                                .font(backcord_iced_kit::fonts::BOLD)
                                .color(theme.muted),
                            text(rule.as_str())
                                .size(14)
                                .color(theme.text)
                                .width(Length::Fill),
                        ]
                        .spacing(8),
                    );
                }
                parts = parts.push(
                    container(rules)
                        .padding(12)
                        .width(Length::Fill)
                        .style(move |_| rounded(theme.sunken, 8.0)),
                );
                let agreed = *answer == MemberAnswer::Agreed;
                parts = parts.push(self.member_tick(
                    agreed,
                    tr("I have read and agree to the rules"),
                    message(Event::MemberField(
                        at,
                        if agreed {
                            MemberAnswer::Nothing
                        } else {
                            MemberAnswer::Agreed
                        },
                    )),
                ));
            }
            MemberFieldKind::Short | MemberFieldKind::Paragraph => {
                let typed = match answer {
                    MemberAnswer::Text(typed) => typed.as_str(),
                    _ => "",
                };
                let limit = if field.kind == MemberFieldKind::Short {
                    150
                } else {
                    1000
                };
                let id = FIELDS.get(at).copied().unwrap_or(FIELDS[0]);
                parts = parts.push(
                    form::field(theme, id, field.placeholder.as_deref().unwrap_or(""), typed)
                        .padding([8.0, 10.0])
                        .on_input(move |typed| {
                            let typed: String = typed.chars().take(limit).collect();
                            message(Event::MemberField(at, MemberAnswer::Text(typed)))
                        }),
                );
            }
            MemberFieldKind::Choice => {
                for (index, choice) in field.choices.iter().enumerate() {
                    let picked = *answer == MemberAnswer::Choice(index);
                    parts = parts.push(self.member_tick(
                        picked,
                        choice.as_str(),
                        message(Event::MemberField(at, MemberAnswer::Choice(index))),
                    ));
                }
            }
            MemberFieldKind::Verification => {
                let verified = dialog.is_some_and(|dialog| dialog.email_verified);
                parts = parts.push(if verified {
                    form::note_in(tr("Email Verified"), crate::style::good(theme))
                } else {
                    form::note_in(
                        tr("Verify your email address in Discord's settings first."),
                        theme.danger_text,
                    )
                });
            }
            MemberFieldKind::Unknown => {
                parts = parts.push(form::note(
                    theme,
                    tr("BACKCORD can't show this question yet."),
                ));
            }
        }
        parts.into()
    }

    /// A question whose choices are a dropdown list: the choice picked, or
    /// those ticked.
    fn member_dropdown(
        self,
        at: usize,
        question: &'a MemberQuestion,
        chosen: &[String],
    ) -> Element<'a, Message> {
        let picked: Vec<bool> = question
            .options
            .iter()
            .map(|option| chosen.contains(&option.id))
            .collect();
        let ids: Vec<String> = question
            .options
            .iter()
            .map(|option| option.id.clone())
            .collect();
        let mut list = form::dropdown(
            question
                .options
                .iter()
                .map(|option| option.title.clone())
                .collect(),
            question
                .single
                .then(|| picked.iter().position(|picked| *picked))
                .flatten(),
            self.s.member_drop,
            message(Event::MemberDrop),
            move |index| {
                message(Event::MemberChoice(
                    at,
                    ids.get(index).cloned().unwrap_or_default(),
                ))
            },
        );
        if !question.single {
            let count = picked.iter().filter(|picked| **picked).count();
            list = list.ticks(picked).face(if count == 0 {
                tr("Choose all that apply.").to_owned()
            } else {
                backcord_iced_kit::i18n::t(format!("{count} selected"))
            });
        } else if !picked.contains(&true) {
            list = list.face(tr("Make a selection").to_owned());
        }
        list.view(self.cx.look)
    }

    /// What the choices picked of a question give, in Discord's words: the
    /// channels the member is added to, then the roles they receive.
    fn member_grants(
        self,
        server: &str,
        question: &MemberQuestion,
        chosen: &[String],
    ) -> Vec<String> {
        let mut channels: Vec<&str> = vec![];
        let mut roles: Vec<&str> = vec![];
        for option in question
            .options
            .iter()
            .filter(|option| chosen.contains(&option.id))
        {
            for channel in &option.channels {
                if !channels.contains(&channel.as_str()) {
                    channels.push(channel);
                }
            }
            for role in &option.roles {
                if !roles.contains(&role.as_str()) {
                    roles.push(role);
                }
            }
        }
        if channels.is_empty() && roles.is_empty() {
            return vec![];
        }
        let app = self.cx.app;
        let mut known = app.settings_channels(server, false);
        known.extend(app.settings_channels(server, true));
        let channels: Vec<String> = channels
            .into_iter()
            .filter_map(|id| known.iter().find(|(known, _)| known == id))
            .map(|(_, name)| format!("#{name}"))
            .collect();
        let server_roles = app.server_roles(server);
        let roles: Vec<String> = roles
            .into_iter()
            .filter_map(|id| server_roles.iter().find(|role| role.id == id))
            .map(|role| role.name.clone())
            .collect();
        let mut words = vec![];
        if let Some(line) = grants(&channels, Grant::Channels) {
            words.push(line);
        }
        let kind = if words.is_empty() {
            Grant::Roles
        } else {
            Grant::AlsoRoles
        };
        if let Some(line) = grants(&roles, kind) {
            words.push(line);
        }
        words
    }

    /// A box to tick with its words, all of it clickable.
    fn member_tick(
        self,
        ticked: bool,
        words: impl text::IntoFragment<'a>,
        on: Message,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let words = words.into_fragment();
        key_row(
            words.to_string(),
            Role::Switch(ticked),
            theme.text,
            Some(on.clone()),
            button(
                row![
                    container(self.cx.look.checkbox(ticked, false)).padding(iced::Padding {
                        top: 1.0,
                        ..iced::Padding::ZERO
                    }),
                    text(words)
                        .size(14)
                        .color(theme.secondary)
                        .width(Length::Fill),
                ]
                .spacing(10),
            )
            .padding(0)
            .width(Length::Fill)
            .on_press(on)
            .style(|_, _| button::Style::default()),
        )
    }

    /// A question's choice: its box, emoji, title and what it says,
    /// ringed in the accent while picked.
    fn member_choice(
        self,
        question: usize,
        option: &'a MemberOption,
        chosen: bool,
        single: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ctx = self.cx;
        let handle = match &option.emoji_picture {
            Some(url) => ctx.picture(url, EMOJI, EMOJI, false),
            None => option
                .emoji
                .as_deref()
                .and_then(emojis::get)
                .and_then(|found| ctx.emoji_picture(found.as_str(), EMOJI)),
        };
        let playing = option
            .emoji_picture
            .as_deref()
            .and_then(|url| ctx.playing_emoji(url, EMOJI, &ctx.pictures.players));
        let mut line = row![container(self.cx.look.checkbox(chosen, single))]
            .spacing(12)
            .align_y(iced::Alignment::Center);
        if option.emoji.is_some() || option.emoji_picture.is_some() {
            line = line.push(match (playing, handle) {
                (Some(playing), _) => Element::from(playing),
                (None, Some(handle)) => Element::from(Pic::square(handle, EMOJI as f32)),
                (None, None) => Space::new().width(EMOJI as f32).height(EMOJI as f32).into(),
            });
        }
        let mut words = column![
            text(option.title.as_str())
                .size(16)
                .font(backcord_iced_kit::fonts::BOLD)
                .color(theme.text)
        ]
        .spacing(2)
        .width(Length::Fill);
        if let Some(description) = &option.description {
            words = words.push(text(description.as_str()).size(14).color(theme.muted));
        }
        line = line.push(words);
        let choose = message(Event::MemberChoice(question, option.id.clone()));
        let role = if single {
            Role::Option { chosen }
        } else {
            Role::Switch(chosen)
        };
        let press = Some(choose.clone());
        let face = button(line)
            .padding([10.0, 12.0])
            .width(Length::Fill)
            .on_press(choose)
            .style(move |_, status| {
                let ground = match status {
                    button::Status::Hovered | button::Status::Pressed => theme.selection,
                    _ => theme.sunken,
                };
                button::Style {
                    background: Some(ground.into()),
                    border: Border {
                        color: if chosen { theme.accent } else { ground },
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..button::Style::default()
                }
            });
        key_row(option.title.as_str(), role, theme.text, press, face)
    }
}

/// What an onboarding question's choices give.
#[derive(Clone, Copy)]
enum Grant {
    Channels,
    Roles,
    /// Roles, after the channels' line.
    AlsoRoles,
}

/// Discord's line for the channels or roles the choices picked give, by
/// their names: two named, and how many others.
fn grants(names: &[String], grant: Grant) -> Option<String> {
    use backcord_iced_kit::i18n::t;
    let first = names.first()?;
    let lead = match grant {
        Grant::Channels => "You will be added to",
        Grant::Roles => "You will receive the",
        Grant::AlsoRoles => "You will also receive the",
    };
    let roles = !matches!(grant, Grant::Channels);
    Some(t(match (names, roles) {
        ([_], false) => format!("{lead} {first}."),
        ([_], true) => format!("{lead} {first} role."),
        ([_, second], false) => format!("{lead} {first} and {second}."),
        ([_, second], true) => format!("{lead} {first} and {second} roles."),
        ([_, second, rest @ ..], _) => {
            let others = match (rest.len(), roles) {
                (1, false) => "other",
                (_, false) => "others",
                (1, true) => "other role",
                (_, true) => "other roles",
            };
            format!("{lead} {first}, {second}, and {} {others}.", rest.len())
        }
        ([], _) => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::{Grant, grants};

    #[test]
    fn grants_name_two_and_count_the_rest_as_discord_does() {
        let names =
            |count: usize| -> Vec<String> { (1..=count).map(|n| format!("#c{n}")).collect() };
        assert_eq!(grants(&[], Grant::Channels), None);
        assert_eq!(
            grants(&names(1), Grant::Channels).as_deref(),
            Some("You will be added to #c1.")
        );
        assert_eq!(
            grants(&names(2), Grant::Roles).as_deref(),
            Some("You will receive the #c1 and #c2 roles.")
        );
        assert_eq!(
            grants(&names(3), Grant::AlsoRoles).as_deref(),
            Some("You will also receive the #c1, #c2, and 1 other role.")
        );
        assert_eq!(
            grants(&names(5), Grant::Channels).as_deref(),
            Some("You will be added to #c1, #c2, and 3 others.")
        );
    }
}
