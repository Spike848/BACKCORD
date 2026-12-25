//! Report Message, Report User and Report User Profile's dialog. What it
//! asks is Discord's: the core holds the report menu Discord sent and the
//! person's way through it (`AppState::report`), and this draws the node
//! they're at: its header, the choices that lead on, the elements it has
//! (checkboxes, a dropdown, a text, the message or person reported) and its
//! button, then the success node with what more can be done. Nothing here
//! says what a report asks. See "Reports" in docs/discord/people.md.

use backcord_core::application::{
    Action, ReportButton, ReportDialog, ReportElement, ReportElementKind, ReportInput, ReportMenu,
    ReportOffer, ReportPreview, ReportProblem, ReportRemedy, ReportStage, ReportStep, ReportTarget,
    ReportWalk,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Length, Task,
    widget::{button, column, container, row, text},
};

use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::{Ctx, Cx, Focus, Request},
    dialog::buttons,
    fonts::BOLD,
    form,
    pictures::Icon,
    widgets::press::{Role, key_row},
};

/// The dialog's width.
const WIDTH: f32 = 460.0;
/// The field of a node's free text.
const REPORT_FIELD: &str = "report-field";
/// How much of the message reported its preview quotes.
const QUOTE: usize = 240;

#[derive(Clone, Debug)]
pub enum Event {
    /// A choice of the node, by its place.
    Choose(usize),
    Next,
    Back,
    /// A dropdown's option, by its value.
    Pick {
        element: String,
        value: String,
    },
    /// A checkbox's choice, by its name.
    Toggle {
        element: String,
        name: String,
    },
    Text {
        element: String,
        text: String,
    },
    Submit,
    /// One of what the success node offers.
    Remedy(ReportRemedy),
    /// An external link the node shows.
    Link(String),
    Close,
}

fn message(event: Event) -> Message {
    Message::ReportDialog(event)
}

pub fn update(event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    let input = match event {
        Event::Choose(index) => ReportInput::Choose(index),
        Event::Next => ReportInput::Next,
        Event::Back => ReportInput::Back,
        Event::Pick { element, value } => ReportInput::Pick { element, value },
        Event::Toggle { element, name } => ReportInput::Toggle { element, name },
        Event::Text { element, text } => ReportInput::Text { element, text },
        Event::Submit => ReportInput::Submit,
        Event::Remedy(remedy) => ReportInput::Remedy(remedy),
        Event::Link(url) => {
            crate::browser::open(&url);
            return Task::none();
        }
        Event::Close => {
            cx.dispatch(Action::Report(ReportInput::Close));
            cx.request(Request::Focus(Focus::Default));
            return Task::none();
        }
    };
    cx.dispatch(Action::Report(input));
    Task::none()
}

/// What the dialog is called, by what it reports.
fn title(target: &ReportTarget) -> &'static str {
    match target {
        ReportTarget::Message { .. } => tr("Report Message"),
        ReportTarget::User { profile: false, .. } => tr("Report User"),
        ReportTarget::User { profile: true, .. } => tr("Report User Profile"),
    }
}

/// The dialog over the dimmed window, while it's open.
pub fn view(cx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let dialog = cx.state.report.as_ref()?;
    let theme = cx.look.theme;
    let mut body = vec![
        cx.look
            .dialog_head(title(&dialog.target), message(Event::Close)),
    ];
    match &dialog.stage {
        ReportStage::Loading => body.push(form::coming(theme, tr("Loading…"))),
        ReportStage::Failed(why) => {
            body.push(form::note_in(
                tr("Couldn't open the report form."),
                theme.danger_text,
            ));
            body.push(form::note(theme, why.as_str()));
            body.push(buttons([action(
                theme,
                tr("Close"),
                Kind::Primary,
                Some(message(Event::Close)),
            )
            .into()]));
        }
        ReportStage::Walking(walk) => body.extend(node(cx, dialog, walk)),
    }
    Some(cx.look.framed(body, WIDTH, message(Event::Close)))
}

/// The parts of the node the walk is at.
fn node<'a>(
    cx: Ctx<'a>,
    dialog: &'a ReportDialog,
    walk: &'a ReportWalk,
) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let Some(node) = walk.node() else {
        return vec![];
    };
    let sending = walk.step == ReportStep::Sending;
    let mut parts: Vec<Element<'a, Message>> = vec![
        text(node.header.as_str())
            .size(16)
            .font(BOLD)
            .color(theme.text)
            .width(Length::Fill)
            .into(),
    ];
    if let Some(sub) = &node.subheader {
        parts.push(form::note(theme, sub.as_str()));
    }
    if let Some(info) = &node.info {
        parts.push(form::note(theme, info.as_str()));
    }
    for element in &node.elements {
        parts.extend(element_view(cx, dialog, walk, node, element));
    }
    // The choices that lead on.
    for (index, (name, _)) in node.children.iter().enumerate() {
        parts.push(
            action(
                theme,
                name.as_str(),
                Kind::Plain,
                (!sending).then(|| message(Event::Choose(index))),
            )
            .wide(36.0)
            .into(),
        );
    }
    match &walk.problem {
        Some(ReportProblem::Choose) => parts.push(form::note_in(
            tr("Choose an option to continue."),
            theme.danger_text,
        )),
        Some(ReportProblem::AtLeastOne) => parts.push(form::note_in(
            tr("Choose at least one option."),
            theme.danger_text,
        )),
        Some(ReportProblem::Unsendable) => parts.push(form::note_in(
            tr("This report can't be sent from here."),
            theme.danger_text,
        )),
        Some(ReportProblem::Refused(why)) => {
            parts.push(form::note_in(
                tr("There was an error trying to submit this report. Please try again!"),
                theme.danger_text,
            ));
            parts.push(form::note(theme, why.as_str()));
        }
        None => {}
    }
    let mut foot = Vec::new();
    let asking = matches!(walk.step, ReportStep::Asking | ReportStep::Sending);
    if (asking && walk.path.len() > 1) || walk.step == ReportStep::Refused {
        foot.push(
            action(
                theme,
                tr("Back"),
                Kind::Ghost,
                (!sending).then(|| message(Event::Back)),
            )
            .into(),
        );
    }
    match walk.step {
        ReportStep::Sent => foot.push(
            action(
                theme,
                tr("Done"),
                Kind::Primary,
                Some(message(Event::Close)),
            )
            .into(),
        ),
        ReportStep::Refused => {
            foot.push(action(theme, tr("Close"), Kind::Plain, Some(message(Event::Close))).into());
        }
        ReportStep::Asking | ReportStep::Sending => match node.button {
            Some(ReportButton::Next(_)) => foot.push(
                action(
                    theme,
                    tr("Next"),
                    Kind::Primary,
                    (!sending).then(|| message(Event::Next)),
                )
                .into(),
            ),
            Some(ReportButton::Submit) => {
                parts.push(form::note(
                    theme,
                    tr("By submitting this report you confirm that it is truthful and made in good faith. Please follow our Community Guidelines and do not submit false or duplicate reports."),
                ));
                foot.push(
                    action(
                        theme,
                        if sending {
                            tr("Sending…")
                        } else {
                            tr("Submit Report")
                        },
                        Kind::Primary,
                        (!sending).then(|| message(Event::Submit)),
                    )
                    .into(),
                );
            }
            Some(ReportButton::Done | ReportButton::Cancel) => foot
                .push(action(theme, tr("Close"), Kind::Plain, Some(message(Event::Close))).into()),
            None => {}
        },
    }
    if !foot.is_empty() {
        parts.push(buttons(foot));
    }
    parts
}

/// One element of the node.
fn element_view<'a>(
    cx: Ctx<'a>,
    dialog: &'a ReportDialog,
    walk: &'a ReportWalk,
    node: &'a backcord_core::application::ReportNode,
    element: &'a ReportElement,
) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let locked = walk.step == ReportStep::Sending;
    match &element.kind {
        ReportElementKind::Checkbox(choices) => choices
            .iter()
            .map(|choice| {
                let ticked = walk.answer(&element.name).contains(&choice.name);
                let mut words =
                    column![text(choice.label.as_str()).size(15).color(theme.text)].spacing(2);
                if let Some(about) = &choice.about {
                    words = words.push(text(about.as_str()).size(13).color(theme.secondary));
                }
                let (element, name) = (element.name.clone(), choice.name.clone());
                let toggle = (!locked).then(|| message(Event::Toggle { element, name }));
                key_row(
                    choice.label.as_str(),
                    Role::Switch(ticked),
                    theme.accent,
                    toggle.clone(),
                    button(
                        row![
                            container(cx.look.checkbox(ticked, false)).padding(iced::Padding {
                                top: 1.0,
                                ..iced::Padding::ZERO
                            }),
                            words.width(Length::Fill)
                        ]
                        .spacing(10),
                    )
                    .padding(0)
                    .width(Length::Fill)
                    .on_press_maybe(toggle)
                    .style(|_, _| button::Style::default()),
                )
            })
            .collect(),
        ReportElementKind::Dropdown { title, options } => {
            let chosen = options
                .iter()
                .position(|(value, _)| walk.answer(&element.name).contains(value));
            let choices = options
                .iter()
                .map(|(_, label)| controls_choice(label.as_str()))
                .collect();
            let values: Vec<String> = options.iter().map(|(value, _)| value.clone()).collect();
            let name = element.name.clone();
            vec![
                form::heading(theme, title.as_str()),
                form::options(theme, choices, chosen, !locked, move |index| {
                    message(Event::Pick {
                        element: name.clone(),
                        value: values[index].clone(),
                    })
                }),
            ]
        }
        ReportElementKind::FreeText(free) => {
            let mut parts = Vec::new();
            if let Some(title) = &free.title {
                parts.push(form::heading(theme, title.as_str()));
            }
            if let Some(subtitle) = &free.subtitle {
                parts.push(form::note(theme, subtitle.as_str()));
            }
            let typed = walk
                .answer(&element.name)
                .first()
                .map_or("", String::as_str);
            let name = element.name.clone();
            let mut field = form::field(
                theme,
                REPORT_FIELD,
                free.placeholder.as_deref().unwrap_or(""),
                typed,
            )
            .padding([8.0, 10.0]);
            if !locked {
                let on_submit =
                    (node.button == Some(ReportButton::Submit)).then(|| message(Event::Submit));
                field = field.on_input(move |text| {
                    message(Event::Text {
                        element: name.clone(),
                        text,
                    })
                });
                if let Some(submit) = on_submit {
                    field = field.on_submit(submit);
                }
            }
            parts.push(field.into());
            if free.limit > 0 {
                let left = free.limit.saturating_sub(typed.chars().count());
                parts.push(form::note(theme, t(format!("{left} left"))));
            }
            parts
        }
        ReportElementKind::Text { header, body } => vec![
            text(header.as_str())
                .size(14)
                .font(BOLD)
                .color(theme.text)
                .into(),
            form::note(theme, body.as_str()),
        ],
        ReportElementKind::TextLine {
            title,
            body,
            sms,
            sms_body,
        } => {
            let mut parts = vec![
                text(title.as_str())
                    .size(14)
                    .font(BOLD)
                    .color(theme.text)
                    .into(),
                form::note(theme, body.as_str()),
                text(sms.as_str())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
                    .into(),
            ];
            if let Some(example) = sms_body {
                parts.push(form::note(theme, example.as_str()));
            }
            parts
        }
        ReportElementKind::Link {
            url,
            text: label,
            about,
        } => {
            let mut parts = vec![
                action(
                    theme,
                    if label.is_empty() {
                        url.as_str()
                    } else {
                        label.as_str()
                    },
                    Kind::Ghost,
                    Some(message(Event::Link(url.clone()))),
                )
                .into(),
            ];
            if let Some(about) = about {
                parts.push(form::note(theme, about.as_str()));
            }
            parts
        }
        ReportElementKind::Breadcrumbs => breadcrumbs(cx, walk),
        ReportElementKind::Preview(which) => preview(cx, dialog, *which),
        ReportElementKind::Remedy(remedy) => remedy_row(cx, dialog, node, *remedy),
        ReportElementKind::Success | ReportElementKind::Fail | ReportElementKind::Other => vec![],
    }
}

fn controls_choice(label: &str) -> form::Choice<'_> {
    form::Choice {
        title: label.into(),
        description: "".into(),
        colour: None,
        offered: true,
    }
}

/// The choices the person made on the way here, as Discord's Report Category
/// line: each child's words of the node it led from, in order.
fn breadcrumbs<'a>(cx: Ctx<'a>, walk: &'a ReportWalk) -> Vec<Element<'a, Message>> {
    let menu: &ReportMenu = &walk.menu;
    let chosen: Vec<&str> = walk
        .path
        .windows(2)
        .filter_map(|pair| {
            let from = menu.node(pair[0])?;
            from.children
                .iter()
                .find(|(_, to)| *to == pair[1])
                .map(|(name, _)| name.as_str())
        })
        .collect();
    if chosen.is_empty() || walk.step != ReportStep::Asking && walk.step != ReportStep::Sending {
        return vec![];
    }
    vec![
        form::heading(cx.look.theme, tr("REPORT CATEGORY")),
        form::note(cx.look.theme, chosen.join(" › ")),
    ]
}

/// The message or person reported, as the node shows it.
fn preview<'a>(
    cx: Ctx<'a>,
    dialog: &'a ReportDialog,
    which: ReportPreview,
) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let quote = match (which, &dialog.target) {
        (ReportPreview::Message, ReportTarget::Message { item, .. }) => {
            let body: String = cx
                .state
                .message(item)
                .map(|message| message.as_text().chars().take(QUOTE).collect())
                .unwrap_or_default();
            column![
                text(dialog.name.as_str())
                    .size(14)
                    .font(BOLD)
                    .color(theme.text),
                text(body).size(14).color(theme.secondary)
            ]
        }
        (ReportPreview::User, ReportTarget::User { .. }) => {
            column![
                text(dialog.name.as_str())
                    .size(14)
                    .font(BOLD)
                    .color(theme.text)
            ]
        }
        _ => return vec![],
    };
    vec![
        container(quote.spacing(2).width(Length::Fill))
            .padding(10)
            .width(Length::Fill)
            .style(move |_| crate::style::rounded(theme.sunken, 6.0))
            .into(),
    ]
}

/// One of what the success node offers: a button, or what's done.
fn remedy_row<'a>(
    cx: Ctx<'a>,
    dialog: &'a ReportDialog,
    node: &'a backcord_core::application::ReportNode,
    remedy: ReportRemedy,
) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let offer = cx.state.report_offer(remedy);
    if offer == ReportOffer::No {
        return vec![];
    }
    let first = node
        .elements
        .iter()
        .find(|element| matches!(element.kind, ReportElementKind::Remedy(_)))
        .is_some_and(|first| first.kind == ReportElementKind::Remedy(remedy));
    let name = dialog.name.as_str();
    let (label, done) = match remedy {
        ReportRemedy::Block => (t(format!("Block {name}")), tr("Blocked")),
        ReportRemedy::Ignore => (t(format!("Ignore {name}")), tr("Ignored")),
        ReportRemedy::DeleteMessage => (tr("Delete Message").to_owned(), tr("Message deleted")),
    };
    let icon = match remedy {
        ReportRemedy::Block => Icon::Ban,
        ReportRemedy::Ignore => Icon::EyeOff,
        ReportRemedy::DeleteMessage => Icon::Trash,
    };
    let mut parts = Vec::new();
    if first {
        parts.push(form::heading(theme, tr("MORE YOU CAN DO")));
    }
    parts.push(match offer {
        ReportOffer::Taken => row![
            cx.look.glyph(Icon::Tick, 16, theme.muted),
            text(done).size(15).color(theme.muted)
        ]
        .spacing(8)
        .into(),
        _ => row![
            cx.look.glyph(icon, 16, theme.danger),
            action(
                theme,
                label,
                Kind::Ghost,
                Some(message(Event::Remedy(remedy)))
            )
        ]
        .spacing(4)
        .align_y(iced::Alignment::Center)
        .into(),
    });
    parts
}
