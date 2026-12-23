//! Access: how people join the server, which BACKCORD shows and Discord
//! alone changes; Server Rules, the ones a new member agrees to first,
//! written in rows dragged into order; and Age-Restricted Server. The bar
//! saves them.

use backcord_core::{
    application::{AccessPage, Action, RULES_MOST, ServerAccessInput, ServerSettings},
    chat::{AccessSettings, JoinWay},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Id, column, container, operation, row},
};

use super::View;
use super::{Event, community::GRIP, message};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    form,
    pictures::Icon,
    reorder::Reorder,
    style::rounded,
};

/// The room between the page's parts.
const PARTS: f32 = 32.0;
/// Rules to begin with, each added by its button.
const EXAMPLES: [&str; 4] = [
    "Treat everyone with respect. Insults and harassment aren't welcome here.",
    "No spam or advertising, in the channels or in members' direct messages.",
    "Nothing violent or explicit: no such words, pictures or links.",
    "If something here makes you feel unsafe, tell a moderator.",
];

fn access(input: ServerAccessInput) -> Message {
    message(Event::Access(input))
}

/// A rule's field, by its place.
fn field_id(at: usize) -> Id {
    Id::from(format!("access-rule-{at}"))
}

/// Something done on the page: an empty rule added takes the keys.
pub(super) fn update(input: ServerAccessInput, cx: &mut Cx<'_>) -> Task<Message> {
    let writes = match &input {
        ServerAccessInput::Add(text) => text.is_empty(),
        ServerAccessInput::Rules(on) => *on,
        _ => false,
    };
    cx.dispatch(Action::ServerAccess(input));
    let page = cx.state().server_settings.as_ref();
    match page.and_then(|core| core.page.as_ref()) {
        Some(super::SettingsPage::Access(page)) if writes => {
            match page.draft.rules.last().filter(|rule| rule.is_empty()) {
                Some(_) => operation::focus(field_id(page.draft.rules.len() - 1)),
                None => Task::none(),
            }
        }
        _ => Task::none(),
    }
}

impl<'a> View<'a> {
    pub(super) fn access_page(
        self,
        core: &ServerSettings,
        page: &'a AccessPage,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let ready = !core.saving;
        let draft = &page.draft;
        let on = draft.rules_on;
        let mut rules = column![
            form::switch(
                tr("Server Rules"),
                on,
                ready.then(|| access(ServerAccessInput::Rules(!on))),
            )
            .description(tr(
                "New members read your rules and agree to them before they can talk, react or join a voice channel.",
            ))
            .view(look)
        ]
        .spacing(form::GAP)
        .width(Length::Fill);
        if on {
            rules = rules.push(self.rules(&draft.rules, ready));
        }
        let restricted = draft.age_restricted;
        form::divided(
            theme,
            PARTS,
            [
                self.joining(draft),
                rules.into(),
                form::switch(
                    tr("Age-Restricted Server"),
                    restricted,
                    ready.then(|| access(ServerAccessInput::AgeRestricted(!restricted))),
                )
                .description(tr(
                    "Everyone confirms they're of legal age before they see any channel of this server.",
                ))
                .view(look),
            ],
        )
    }

    /// The page's title, over how people join the server now.
    fn joining(self, draft: &AccessSettings) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let (icon, title, words) = match draft.way {
            JoinWay::Invite => (
                Icon::Lock,
                "Invite Only",
                "People join this server with an invite.",
            ),
            JoinWay::Apply => (
                Icon::UserCheck,
                "Apply to Join",
                "People send an application, and a moderator approves it.",
            ),
            JoinWay::Discoverable => (
                Icon::Explore,
                "Discoverable",
                "Anyone can find this server and join it.",
            ),
        };
        let raised = theme.raised;
        let card = container(
            row![
                look.glyph(icon, 24, theme.text),
                column![form::label(theme, tr(title)), form::note(theme, tr(words))]
                    .spacing(2)
                    .width(Length::Fill),
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center),
        )
        .padding(form::GAP)
        .width(Length::Fill)
        .style(move |_| rounded(raised, 8));
        let questions = match draft.questions {
            0 => None,
            1 => Some(tr("Its application asks 1 question, which stays as it is.").to_owned()),
            count => Some(t(format!(
                "Its application asks {count} questions, which stay as they are."
            ))),
        };
        column![
            form::headline(theme, tr("Access")),
            form::note(
                theme,
                tr("How people join your server, and what they agree to first."),
            ),
            card,
        ]
        .push(questions.map(|words| form::note(theme, words)))
        .push(form::note(
            theme,
            tr("Changing how people join takes Discord's own app for now."),
        ))
        .spacing(form::GAP)
        .width(Length::Fill)
        .into()
    }

    /// The rules in their order, each with its field and Remove, dragged by
    /// its dots; Add a Rule; and the examples not among them yet.
    fn rules(self, rules: &'a [String], ready: bool) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let rows: Vec<Element<'a, Message>> = rules
            .iter()
            .enumerate()
            .map(|(at, rule)| {
                let line = row![
                    self.grip(),
                    form::entry(theme, field_id(at), tr("Write a rule"), rule.as_str())
                        .on_input_maybe(ready.then_some(move |text: String| {
                            access(ServerAccessInput::Rule(at, text))
                        })),
                    look.icon_button(
                        Icon::Trash,
                        tr("Remove Rule"),
                        ready.then(|| access(ServerAccessInput::Remove(at))),
                    )
                    .size(32.0, 20)
                    .danger(None),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center);
                // The room under a rule is in its row, so they drag evenly.
                container(line)
                    .padding(Padding::ZERO.bottom(form::TIGHT))
                    .width(Length::Fill)
                    .into()
            })
            .collect();
        let movable = vec![ready; rows.len()];
        let list: Element<'a, Message> = Reorder::new(rows, movable, GRIP, |from, to| {
            access(ServerAccessInput::Move(from, to))
        })
        .into();
        let room = ready && rules.len() < RULES_MOST;
        let add = form::beside(
            form::note(theme, t(format!("{} of {RULES_MOST} rules", rules.len()))),
            action(
                theme,
                tr("Add a Rule"),
                Kind::Plain,
                room.then(|| access(ServerAccessInput::Add(String::new()))),
            )
            .small(),
        );
        let mut page = column![list, add].spacing(form::TIGHT).width(Length::Fill);
        let mut examples = EXAMPLES
            .map(tr)
            .into_iter()
            .filter(|example| !rules.iter().any(|rule| rule.trim() == *example))
            .peekable();
        if examples.peek().is_some() {
            page = page.push(form::label(theme, tr("Examples to start from")));
        }
        for example in examples {
            page = page.push(form::beside(
                form::note(theme, example),
                action(
                    theme,
                    tr("Add"),
                    Kind::Plain,
                    room.then(|| access(ServerAccessInput::Add(example.to_owned()))),
                )
                .small(),
            ));
        }
        page.into()
    }
}
