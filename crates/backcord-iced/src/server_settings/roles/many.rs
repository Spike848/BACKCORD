//! Manage Members' From a List: the ids or usernames pasted, whether the
//! role is given or taken, who was found, and after it who Discord refused
//! and why. Nothing changes before its button, which says how many people it
//! changes; how far it is shows here and in the banner, each with Stop. The
//! core does the work (`many_members.rs`).

use backcord_core::{
    application::{ManyDone, ManyInput, ManyMembers, RoleInput, RolesPage, SELECT_LIMIT},
    chat::{ListedMember, PacedKind, RoleCheckAsk},
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Element, Length,
    widget::{column, container, row, text},
};

use super::{DIALOG, check, input};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    fonts::{BOLD, SEMIBOLD},
    form,
    server_settings::View,
    widgets::scroll_view,
};

/// What the dialog leaves of the window's height, and its title and buttons.
const ROOM: f32 = 240.0;
const FIELD: &str = "role-many";

fn many(what: ManyInput) -> Message {
    input(RoleInput::Many(what))
}

/// "1 member" or "3 members".
fn people(count: usize) -> String {
    if count == 1 {
        tr("1 member").to_owned()
    } else {
        tf("{} members", &[count.to_string()])
    }
}

fn names<'m>(members: impl Iterator<Item = &'m ListedMember>) -> Vec<String> {
    members.map(|member| member.person.name.clone()).collect()
}

/// What opens the dialog on the open role.
pub(super) fn open() -> Message {
    many(ManyInput::Open)
}

impl<'a> View<'a> {
    pub(super) fn many_members(
        self,
        page: &'a RolesPage,
        list: &'a ManyMembers,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let role = page
            .role(&list.role)
            .map_or("", |role| role.name.as_str())
            .to_owned();
        let sending = list.sending();
        let ready = !list.finding && !sending;
        let line = |words: String| {
            text(words)
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
        };
        let part = |heading: String, words: Vec<String>| {
            column![
                text(heading)
                    .size(14)
                    .font(SEMIBOLD)
                    .color(theme.text)
                    .width(Length::Fill)
                    .wrapping(text::Wrapping::WordOrGlyph)
            ]
            .extend(words.into_iter().map(|words| line(words).into()))
            .spacing(2)
        };
        let way = |label: &'static str, adding: bool| {
            action(
                theme,
                label,
                if list.adding == adding {
                    Kind::Primary
                } else {
                    Kind::Plain
                },
                ready.then(|| many(ManyInput::Adding(adding))),
            )
        };
        let mut body = column![
            line(tf(
                "Paste up to {} user IDs or usernames, separated by commas or spaces. You see who they are before anything changes.",
                &[SELECT_LIMIT.to_string()],
            )),
            controls::field(theme, FIELD, "", &list.text, false, ready)
                .size(14)
                .on_input(|typed| many(ManyInput::Text(typed)))
                .on_submit(many(ManyInput::Find)),
            row![way(tr("Give the role"), true), way(tr("Take the role"), false)]
                .spacing(8)
                .wrap(),
        ]
        .spacing(12)
        .width(Length::Fill);
        let changes = names(list.changes());
        if let Some(done) = &list.done {
            for (heading, words) in told(done, &role) {
                body = body.push(part(heading, words));
            }
        } else if let Some(found) = &list.found {
            if !changes.is_empty() {
                let who = [people(changes.len()), role];
                let title = if list.adding {
                    tf("{} will get the role {}", &who)
                } else {
                    tf("{} will lose the role {}", &who)
                };
                body = body.push(part(title, vec![changes.join(", ")]));
            }
            let already = names(list.already());
            if !already.is_empty() {
                let heading = if list.adding {
                    tr("They have it already")
                } else {
                    tr("They don't have it")
                };
                body = body.push(part(heading.to_owned(), vec![already.join(", ")]));
            }
            if !found.unmatched.is_empty() {
                body = body.push(part(
                    tr("Not matched").to_owned(),
                    vec![found.unmatched.join(", ")],
                ));
            }
            if changes.is_empty() {
                body = body.push(line(tr("There's nobody to change.").to_owned()));
            }
        }
        if list.finding {
            body = body.push(form::note(theme, tr("Loading...")));
        }
        if sending {
            let gone = self
                .cx
                .state
                .paced
                .as_ref()
                .filter(|run| run.kind == PacedKind::Members)
                .map_or(0, |run| run.done + run.failed);
            body = body.push(line(tf(
                "Changing members: {} of {}…",
                &[gone.to_string(), changes.len().to_string()],
            )));
            body = body.push(form::note(
                theme,
                tr("One at a time, as fast as Discord allows. You can close this: it goes on."),
            ));
        }
        if let Some(error) = &list.error {
            body = body.push(form::error(theme, t(error)));
        }
        let again = list.done.is_some();
        let main = if sending {
            action(
                theme,
                tr("Stop"),
                Kind::Danger,
                Some(Message::StopPaced(PacedKind::Members)),
            )
        } else if list.found.is_none() || (changes.is_empty() && !again) {
            action(
                theme,
                tr("Find Members"),
                Kind::Primary,
                ready.then(|| many(ManyInput::Find)),
            )
        } else {
            let label = if again {
                tr("Try Again").to_owned()
            } else {
                tf(
                    if list.adding {
                        "Give it to {}"
                    } else {
                        "Take it from {}"
                    },
                    &[people(changes.len())],
                )
            };
            action(
                theme,
                label,
                if list.adding {
                    Kind::Primary
                } else {
                    Kind::Danger
                },
                (!changes.is_empty()).then(|| many(ManyInput::Send)),
            )
        };
        // Who loses which permissions, before the role is taken.
        let loses = (ready && !list.adding && !again && !changes.is_empty()).then(|| {
            action(
                theme,
                tr("Who loses what"),
                Kind::Plain,
                Some(check::open(RoleCheckAsk::Members {
                    members: list
                        .changes()
                        .map(|member| member.person.id.clone())
                        .collect(),
                    add: vec![],
                    remove: vec![list.role.clone()],
                })),
            )
        });
        let close = many(ManyInput::Close);
        let body = column![
            text(tr("Members from a List"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            container(scroll_view(body)).max_height((look.window.height - ROOM).max(80.0)),
            crate::dialog::buttons(loses.map(Element::from).into_iter().chain([
                action(theme, tr("Close"), Kind::Ghost, Some(close.clone())).into(),
                main.into(),
            ])),
        ]
        .spacing(12)
        .padding(16);
        crate::dialog::panel(theme, body.into(), DIALOG, None, close)
    }
}

/// How the job went, in parts: how many, who Discord refused and why, and
/// who wasn't reached.
fn told(done: &ManyDone, role: &str) -> Vec<(String, Vec<String>)> {
    let who = [people(done.went), role.to_owned()];
    let title = if done.adding {
        tf("{} got the role {}", &who)
    } else {
        tf("{} lost the role {}", &who)
    };
    let mut parts = vec![(title, Vec::new())];
    if !done.failed.is_empty() {
        let failed = done
            .failed
            .iter()
            .map(|(name, why)| {
                if why.is_empty() {
                    name.clone()
                } else {
                    format!("{name}: {}", t(why))
                }
            })
            .collect();
        parts.push((tr("Discord refused these").to_owned(), failed));
    }
    if !done.missed.is_empty() {
        parts.push((
            tr("Not reached before Stop").to_owned(),
            vec![done.missed.join(", ")],
        ));
    }
    parts
}
