//! Dialogs over the dimmed window, drawn in the kit's frame
//! ([`crate::dialog`]): Delete's confirmation and the question before
//! following a masked link.

use backcord_core::application::Action;
use iced::{
    Element, Length, Task,
    keyboard::key,
    widget::{Space, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    dialog::{CONFIRM_WIDTH, dialog},
    fonts::{BOLD, MEDIUM},
};

/// The dialogs' answers.
#[derive(Clone, Debug)]
pub enum Event {
    /// The delete confirmation's answers.
    ConfirmDelete,
    CancelDelete,
    /// The question before a masked link: visit it, or go back; and its
    /// "Trust ... links from now on" ticked or not.
    Leave(bool),
    TrustSite,
    /// The question before removing a message's reactions or embeds:
    /// yes, or no.
    Answer(bool),
    /// Set Custom Reminder's fields and buttons (`reminders.rs`).
    Reminder(crate::reminders::Event),
    /// Time passed while a reminder waits: those come due notify.
    RemindersDue,
}

/// What each answer does.
pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::ConfirmDelete => {
            app.client.dispatch(Action::ConfirmDelete);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::CancelDelete => {
            app.client.dispatch(Action::CancelDelete);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Leave(visit) => leave(app, visit),
        Event::TrustSite => {
            app.trust_leaving = !app.trust_leaving;
            Task::none()
        }
        Event::Answer(yes) => {
            let command = matches!(
                app.client.state().asked.as_ref().map(|asked| &asked.ask),
                Some(
                    backcord_core::application::MessageAsk::UseCommand(_)
                        | backcord_core::application::MessageAsk::BotCommand(_)
                )
            );
            // A program let send game invites is remembered.
            if yes
                && let Some(backcord_core::application::MessageAsk::GameInvites {
                    application,
                    name,
                    ..
                }) = app.client.state().asked.as_ref().map(|asked| &asked.ask)
            {
                app.layout
                    .prefs
                    .rpc_inviters
                    .insert(application.clone(), name.clone());
                crate::layout::store(
                    app.client.root(),
                    "rpc_inviters",
                    &app.layout.prefs.rpc_inviters,
                );
            }
            // As is what an Activity was let do.
            let consent = match app.client.state().asked.as_ref().map(|asked| &asked.ask) {
                Some(backcord_core::application::MessageAsk::Activity(consent)) if yes => {
                    Some(consent.clone())
                }
                _ => None,
            };
            if let Some(consent) = consent {
                crate::call::activities::remember(app, &consent);
            }
            app.client.dispatch(Action::AnswerAboutMessage(yes));
            if command && yes {
                return crate::timeline::command_written(app);
            }
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Reminder(event) => crate::reminders::update(app, event),
        // A chat window leaves reminders to the main window.
        Event::RemindersDue if crate::chatwin::is_child() => Task::none(),
        Event::RemindersDue => {
            app.client.dispatch(Action::Reminder(
                backcord_core::application::ReminderAction::Due,
            ));
            app.sync()
        }
    }
}

/// The confirmation's keys: Escape cancels, Enter does what the focused
/// button does, Tab and the side arrows go round the two buttons.
pub fn confirm_key(app: &mut App, named: Option<key::Named>) -> Task<Message> {
    match named {
        Some(key::Named::Escape) => app.update(Message::Dialog(Event::CancelDelete)),
        Some(key::Named::Enter) => {
            if app.confirm_focus {
                app.update(Message::Dialog(Event::ConfirmDelete))
            } else {
                app.update(Message::Dialog(Event::CancelDelete))
            }
        }
        Some(key::Named::Tab | key::Named::ArrowLeft | key::Named::ArrowRight) => {
            app.confirm_focus = !app.confirm_focus;
            let label = if app.confirm_focus {
                "Delete"
            } else {
                "Cancel"
            };
            crate::app::focus::tell_lit(|| {
                crate::app::focus::spoken(
                    backcord_iced_kit::i18n::tr(label),
                    crate::widgets::press::Role::Button,
                )
            });
            Task::none()
        }
        _ => Task::none(),
    }
}

/// Delete's confirmation over the dimmed window: the question, the
/// message as it shows, Cancel and Delete (focused when `focus`, as it is
/// first). A click on the dimmed window cancels; nothing under it takes a
/// key.
pub fn delete_view(focus: bool, cx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let state = cx.state;
    let item = state.confirm_delete.as_ref()?;
    // Several picked together: how many, and none shown.
    let many = state.confirm_delete_more.len() + 1;
    let message = state.message(item).filter(|_| many == 1);
    let theme = cx.look.theme;
    let line = theme.line;
    let (title, question) = if many == 1 {
        (
            backcord_iced_kit::i18n::tr("Delete Message").to_owned(),
            backcord_iced_kit::i18n::tr("Are you sure you want to delete this message?").to_owned(),
        )
    } else {
        (
            backcord_iced_kit::i18n::tr("Delete Messages").to_owned(),
            backcord_iced_kit::i18n::t(format!(
                "Are you sure you want to delete these {many} messages?"
            )),
        )
    };
    let mut body = column![
        text(title).size(20).font(BOLD).color(theme.text),
        text(question).size(16).color(theme.secondary),
    ]
    .spacing(12)
    .padding(16);
    if let Some(message) = message {
        body = body.push(
            container(
                column![
                    text(message.author.as_str()).font(MEDIUM).color(theme.text),
                    // Its words as they read, not its Markdown's marks.
                    text(message.snippet())
                        .color(theme.text)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(2),
            )
            .padding(12)
            .width(Length::Fill)
            .max_height(160)
            .clip(true)
            .style(move |_| container::Style {
                border: crate::style::edge(line, 6.0),
                ..Default::default()
            }),
        );
        // As Discord's says: Shift skips the question.
        body = body.push(
            column![
                text(backcord_iced_kit::i18n::tr("Protip:"))
                    .size(14)
                    .font(BOLD)
                    .color(crate::style::green(theme, 0x5eb479)),
                text(backcord_iced_kit::i18n::tr(
                    "You can hold down shift when clicking delete message to bypass this confirmation entirely."
                ))
                .size(14)
                .color(theme.secondary),
            ]
            .spacing(2),
        );
    }
    body = body.push(
        row![
            Space::new().width(Length::Fill),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                Some(Message::Dialog(Event::CancelDelete))
            )
            .ring(!focus),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Delete"),
                Kind::Danger,
                Some(Message::Dialog(Event::ConfirmDelete))
            )
            .ring(focus),
        ]
        .spacing(8),
    );
    Some(dialog(
        theme,
        body.into(),
        CONFIRM_WIDTH,
        Message::Dialog(Event::CancelDelete),
    ))
}

/// The question before removing a message's reactions or embeds for
/// everyone, in Discord's words: Yes and No for reactions, Cancel and
/// Remove All Embeds for embeds, with the tip that Shift skips it; Cancel
/// and Clear before clearing the composer for a message's command; Don't
/// Allow and Allow for a program's game invites and for an Activity to use
/// the account. Escape says no, Enter yes (but to a program or an Activity,
/// whose question can come while typing); a click on the
/// dimmed window says no.
pub fn ask_view(cx: Ctx<'_>) -> Option<Element<'_, Message>> {
    use backcord_core::application::MessageAsk;
    use backcord_iced_kit::i18n::tr;
    let asked = cx.state.asked.as_ref()?;
    let theme = cx.look.theme;
    let (title, question, no, yes) = match &asked.ask {
        MessageAsk::RemoveAllReactions => (
            tr("Remove All Reactions"),
            tr("Are you sure you want to remove all reactions from this message?"),
            tr("No"),
            tr("Yes"),
        ),
        MessageAsk::RemoveReactions(_) => (
            tr("Remove Reactions for Emoji"),
            tr(
                "Are you sure you want to remove all of the reactions for this emoji from this message?",
            ),
            tr("No"),
            tr("Yes"),
        ),
        MessageAsk::RemoveEmbeds => (
            tr("Remove All Embeds"),
            tr("This will remove all embeds on this message for everyone."),
            tr("Cancel"),
            tr("Remove All Embeds"),
        ),
        MessageAsk::Unpin => (
            tr("Unpin Message"),
            tr("You sure you want to remove this pinned message?"),
            tr("Cancel"),
            tr("Remove it please!"),
        ),
        MessageAsk::UseCommand(_) | MessageAsk::BotCommand(_) => (
            tr("Clear message?"),
            tr(
                "Looks like you've already written something. Do you want to clear it and use a command?",
            ),
            tr("Cancel"),
            tr("Clear"),
        ),
        MessageAsk::GameInvites { .. } => (
            tr("Let it send game invites?"),
            tr(
                "This app wants to send people invites to its game from your account. Once allowed, it won't ask again.",
            ),
            tr("Don't Allow"),
            tr("Allow"),
        ),
        MessageAsk::Activity(_) => (
            tr("Let this Activity use your account?"),
            tr("It asks for what's below. Once allowed, it won't ask again unless it wants more."),
            tr("Don't Allow"),
            tr("Allow"),
        ),
    };
    let comes_unasked = matches!(
        asked.ask,
        MessageAsk::GameInvites { .. } | MessageAsk::Activity(_)
    );
    let writes = matches!(
        asked.ask,
        MessageAsk::UseCommand(_) | MessageAsk::BotCommand(_)
    );
    let kind = if comes_unasked || writes {
        Kind::Primary
    } else {
        Kind::Danger
    };
    let mut body = column![
        text(title).size(20).font(BOLD).color(theme.text),
        text(question).size(16).color(theme.secondary),
    ];
    if let MessageAsk::GameInvites { name, .. } = &asked.ask {
        body = body.push(text(name.clone()).size(16).font(BOLD).color(theme.text));
    }
    if let MessageAsk::Activity(consent) = &asked.ask {
        body = body.push(
            text(consent.name.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text),
        );
        for scope in &consent.scopes {
            let words = match backcord_core::backcord_discord::oauth::scope_wants(scope) {
                Some(wants) => tr(wants),
                None if scope == "applications.entitlements" => {
                    tr("See what you've bought in its apps")
                }
                None => scope.as_str(),
            };
            body = body.push(text(format!("• {words}")).size(14).color(theme.text));
        }
        body = body.push(
            text(tr(
                "It's added to your account's authorized apps, or to the server of this call.",
            ))
            .size(14)
            .color(theme.secondary),
        );
    }
    if asked.ask == MessageAsk::RemoveEmbeds {
        body = body.push(
            text(tr("Hold shift when clearing embeds to skip this modal."))
                .size(14)
                .color(theme.muted),
        );
    }
    // The pin asked about, its author and how it starts, and the tip.
    if asked.ask == MessageAsk::Unpin {
        let pinned = cx
            .state
            .pins
            .as_ref()
            .and_then(|pins| pins.messages.as_ref()?.as_ref().ok())
            .and_then(|pinned| pinned.iter().find(|message| message.item == asked.item));
        if let Some(message) = pinned {
            let (ground, edge) = (theme.panel, theme.line);
            body = body.push(
                container(
                    column![
                        text(message.author.clone())
                            .size(16)
                            .font(BOLD)
                            .color(theme.text),
                        text(message.snippet()).size(14).color(theme.secondary),
                    ]
                    .spacing(2),
                )
                .padding(12)
                .width(Length::Fill)
                // A long line mustn't push the buttons out of the window.
                .max_height(160)
                .clip(true)
                .style(move |_| crate::style::outlined(ground, edge, 8.0)),
            );
        }
        body = body.push(
            column![
                text(tr("Protip:"))
                    .size(14)
                    .font(BOLD)
                    .color(crate::style::green(theme, 0x5eb479)),
                text(tr(
                    "You can hold down shift when clicking unpin message to bypass this confirmation entirely."
                ))
                .size(14)
                .color(theme.secondary),
            ]
            .spacing(2),
        );
    }
    let foot = row![
        Space::new().width(Length::Fill),
        action(
            theme,
            no,
            Kind::Ghost,
            Some(Message::Dialog(Event::Answer(false)))
        ),
        action(theme, yes, kind, Some(Message::Dialog(Event::Answer(true)))).ring(!comes_unasked),
    ]
    .spacing(8);
    Some(dialog(
        theme,
        // An Activity may ask for more than fits.
        crate::dialog::footed(body, foot, 12.0, 16.0),
        CONFIRM_WIDTH,
        Message::Dialog(Event::Answer(false)),
    ))
}

/// The question before following a masked link (one whose words aren't
/// where it goes), one with a login in it, or one whose site's letters could
/// pass for another's: where it goes, by the name browsers look up, Go back and
/// Visit site. Another program's link, as `steam:`, names no site: its scheme
/// shows, and there's nothing to trust. Escape goes back, Enter visits.
pub fn leaving_view<'a>(
    link: Option<&'a str>,
    trust: bool,
    cx: Ctx<'a>,
) -> Option<Element<'a, Message>> {
    let link = link?;
    let web = backcord_core::links::web(link);
    let written = backcord_core::links::host(link);
    let host = if !web {
        format!("{}:", backcord_core::links::scheme(link))
    } else if written.is_ascii() {
        written.to_owned()
    } else {
        backcord_core::links::ascii_host(link)
    };
    let trusts = backcord_iced_kit::i18n::t(format!("Trust {host} links from now on"));
    let lookalike = web && backcord_core::links::lookalike(link);
    let lookalike: Option<Element<'a, Message>> = lookalike.then(|| {
        text(backcord_iced_kit::i18n::tr(
            "This site's name has letters that can pass for others. Check that it's the site you expect.",
        ))
        .size(14)
        .color(cx.look.theme.danger_text)
        .into()
    });
    let theme = cx.look.theme;
    let sunken = theme.sunken;
    let trust_row: Option<Element<'a, Message>> = web.then(|| {
        crate::widgets::press::key_row(
            trusts.clone(),
            crate::widgets::press::Role::Switch(trust),
            theme.text,
            Some(Message::Dialog(Event::TrustSite)),
            iced::widget::button(
                row![
                    cx.look.checkbox(trust, false),
                    text(trusts)
                        .size(14)
                        .color(theme.secondary)
                        .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center),
            )
            .padding(0)
            .width(Length::Fill)
            .on_press(Message::Dialog(Event::TrustSite))
            .style(|_, _| iced::widget::button::Style::default()),
        )
    });
    let body = column![
        text(backcord_iced_kit::i18n::tr("Leaving BACKCORD"))
            .size(18)
            .font(BOLD)
            .color(theme.text),
        text(backcord_iced_kit::i18n::tr("This link goes to"))
            .size(16)
            .color(theme.secondary),
        text(host)
            .size(18)
            .font(BOLD)
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph),
        lookalike,
        // A long address scrolls, rather than push the buttons out of the
        // window.
        container(crate::widgets::scroll_view(
            text(link)
                .size(14)
                .color(theme.secondary)
                .wrapping(text::Wrapping::Glyph)
                .width(Length::Fill),
        ),)
        .padding([8, 10])
        .max_height(160)
        .width(Length::Fill)
        .style(move |_| crate::style::rounded(sunken, 6)),
        trust_row,
        row![
            Space::new().width(Length::Fill),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Go back"),
                Kind::Ghost,
                Some(Message::Dialog(Event::Leave(false)))
            ),
            action(
                theme,
                backcord_iced_kit::i18n::tr(if web { "Visit site" } else { "Open Link" }),
                Kind::Primary,
                Some(Message::Dialog(Event::Leave(true)))
            ),
        ]
        .spacing(8),
    ]
    .spacing(12)
    .padding(20);
    Some(dialog(
        theme,
        body.into(),
        CONFIRM_WIDTH,
        Message::Dialog(Event::Leave(false)),
    ))
}

/// Discord's "Your message is too long." for a draft past the limit
/// without Split Long Messages: how long it is and the limit, Back and
/// Upload as File, which sends it as message.txt. Escape goes back, Enter
/// uploads.
pub fn too_long_view(
    too_long: Option<(usize, usize)>,
    cx: Ctx<'_>,
) -> Option<Element<'_, Message>> {
    let (length, limit) = too_long?;
    let theme = cx.look.theme;
    let answer = |upload| Message::Write(crate::composer::Event::TooLong(upload));
    let body = column![
        text(backcord_iced_kit::i18n::tr("Your message is too long."))
            .size(20)
            .font(BOLD)
            .color(theme.text),
        text(backcord_iced_kit::i18n::t(format!(
            "Please make your message of {length} characters shorter. We've set the limit at {limit} characters to be courteous to others."
        )))
        .size(16)
        .color(theme.secondary),
        row![
            Space::new().width(Length::Fill),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Back"),
                Kind::Ghost,
                Some(answer(false))
            ),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Upload as File"),
                Kind::Primary,
                cx.state.can_attach().then(|| answer(true))
            ),
        ]
        .spacing(8),
    ]
    .spacing(12)
    .padding(20);
    Some(dialog(theme, body.into(), CONFIRM_WIDTH, answer(false)))
}

/// The question's answer: the link opens, or not.
pub fn leave(app: &mut App, visit: bool) -> Task<Message> {
    let trust = std::mem::take(&mut app.trust_leaving);
    if let Some(link) = app.leaving.take()
        && visit
    {
        if trust && backcord_core::links::web(&link) {
            let host = backcord_core::links::ascii_host(&link);
            if !host.is_empty() && app.layout.trusted_domains.insert(host) {
                crate::layout::store(
                    app.client.root(),
                    "trusted_domains",
                    &app.layout.trusted_domains,
                );
            }
        }
        return crate::links::use_link(app, &link, backcord_core::chat::LinkUse::Open);
    }
    Task::none()
}

/// An emoji to pick in a form: 40 px on a sunken ground, the emoji chosen
/// (`key`) or a smile with a plus, and with one, a small badge on its
/// corner that takes it off.
pub fn emoji_slot<'a>(
    ctx: crate::ctx::Ctx<'a>,
    key: Option<&'a str>,
    pick: Message,
    remove: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let face: Element<'a, Message> = match key {
        Some(key) => crate::suggest::emoji_face(ctx, key, 22),
        None => ctx
            .look
            .glyph(crate::pictures::Icon::SmilePlus, 20, theme.secondary)
            .into(),
    };
    let pick = iced::widget::button(container(face).center(40))
        .padding(0)
        .width(40)
        .height(40)
        .on_press(pick)
        .style(crate::controls::lit_style(
            Some(theme.sunken),
            theme.hover,
            6.0,
        ))
        .by_keys(
            key.unwrap_or_else(|| backcord_iced_kit::i18n::tr("Emoji")),
            theme.text,
        );
    if key.is_none() {
        return pick;
    }
    let (faint, danger, raised) = (theme.faint, theme.danger, theme.raised);
    let remove = iced::widget::button(
        container(
            ctx.look
                .glyph(crate::pictures::Icon::X, 10, theme.text)
                .exact(),
        )
        .center(14),
    )
    .padding(0)
    .width(18)
    .height(18)
    .on_press(remove)
    .style(move |_, status| iced::widget::button::Style {
        background: Some(
            if crate::controls::lights(status) {
                danger
            } else {
                faint
            }
            .into(),
        ),
        border: iced::Border {
            color: raised,
            width: 2.0,
            radius: 9.0.into(),
        },
        ..Default::default()
    })
    .by_keys(backcord_iced_kit::i18n::tr("Remove"), theme.text);
    let remove = iced::widget::tooltip(
        remove,
        crate::controls::tip(theme, backcord_iced_kit::i18n::tr("Remove")),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6);
    iced::widget::stack![pick, crate::controls::placed(remove, 28.0, 0.0)].into()
}
