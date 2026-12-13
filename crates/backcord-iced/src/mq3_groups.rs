//! Saved Groups, in Plugins (`settings/pages/mq3_plugins.rs`). While it's
//! on, a group DM that goes from the DM list, because this account was
//! removed from it or left it, is kept as a read-only copy: its name, how
//! many were in it, and the messages BACKCORD had loaded of it since it
//! started (a group never opened has none). Discord gives a group's
//! messages to its members only, so nothing more can be fetched after.
//! The copies are kept in the data folder's [`FILE`], the last [`KEPT`],
//! and shown from the card's settings.

use std::{cell::RefCell, collections::BTreeMap, path::Path, sync::Arc};

use backcord_core::{chat::ChatMessage, network::Network};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Task,
    widget::{column, text},
};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
    settings::mq3_plugins::{self as plugins, Mq3},
};

/// The file in the data folder.
pub const FILE: &str = "mq3-saved-groups.json";
/// The most groups kept, and the most messages of each.
const KEPT: usize = 50;
const MESSAGES: usize = 200;
const WIDTH: f32 = 640.0;

/// A message of a saved group, as its copy shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub author: String,
    pub time: String,
    pub body: String,
}

/// A group DM this account is no longer in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// The account that was in it, and the group's room.
    pub account: String,
    pub id: String,
    pub name: String,
    pub members: u64,
    /// When BACKCORD saw it gone, in Unix milliseconds.
    pub at: u64,
    pub lines: Vec<Line>,
}

/// A group DM in the list, and its messages as last seen open.
struct Seen {
    name: String,
    members: u64,
    messages: Vec<Arc<ChatMessage>>,
}

#[derive(Default)]
struct Groups {
    /// The account whose groups these are.
    account: Option<String>,
    seen: BTreeMap<String, Seen>,
    /// The copies, newest first, once read from the file.
    saved: Option<Vec<Saved>>,
}

thread_local! {
    static GROUPS: RefCell<Groups> = RefCell::default();
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A copy opens, by its place; it's forgotten; its text is copied.
    Open(usize),
    Forget(usize),
    Copy(usize),
}

fn message(event: Event) -> Message {
    Message::Mq3(crate::mq3::Event::Group(event))
}

fn read(root: &Path) -> Vec<Saved> {
    std::fs::read(root.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn keep(root: &Path, saved: &[Saved]) {
    let written = serde_json::to_vec(saved)
        .map_err(|error| error.to_string())
        .and_then(|bytes| {
            std::fs::write(root.join(FILE), bytes).map_err(|error| error.to_string())
        });
    if let Err(error) = written {
        tracing::warn!(%error, "Saved Groups couldn't keep its copies");
    }
}

fn line(message: &ChatMessage) -> Line {
    let mut body = message.body.clone();
    for attachment in &message.attachments {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(attachment.url.as_deref().unwrap_or(&attachment.name));
    }
    Line {
        author: message.author.clone(),
        time: message.time.clone(),
        body,
    }
}

/// After the window took in what changed: the account's group DMs are
/// noted, the open one's messages with it, and one that went is saved.
pub fn sync(app: &App) {
    let root = app.client.root();
    // The copies kept, read once for the card's settings, which show them
    // with the plug-in off or offline as well.
    GROUPS.with_borrow_mut(|groups| {
        groups.saved.get_or_insert_with(|| read(root));
    });
    if !plugins::is_on(&app.layout.prefs, Mq3::SavedGroups) {
        GROUPS.with_borrow_mut(|groups| {
            groups.account = None;
            groups.seen.clear();
        });
        return;
    }
    let state = app.client.state();
    // Offline, or between accounts, the list says nothing of who left.
    if !state.preview && !state.discord_online {
        return;
    }
    let account = state.discord_user.clone().unwrap_or_default();
    let now: BTreeMap<&str, (&str, u64)> = state
        .rooms
        .iter()
        .filter(|room| {
            room.network == Network::Discord
                && room.direct
                && room.person.is_none()
                && !room.request
        })
        .map(|room| (room.id.as_str(), (room.name.as_str(), room.members)))
        .collect();
    let open = state.selected.as_deref().filter(|id| now.contains_key(id));
    GROUPS.with_borrow_mut(|groups| {
        if groups.account.as_deref() != Some(account.as_str()) {
            groups.account = Some(account.clone());
            groups.seen.clear();
        } else {
            let gone: Vec<String> = groups
                .seen
                .keys()
                .filter(|id| !now.contains_key(id.as_str()))
                .cloned()
                .collect();
            for id in gone {
                let Some(seen) = groups.seen.remove(&id) else {
                    continue;
                };
                // Read at the top of `sync`.
                let saved = groups.saved.get_or_insert_default();
                saved.retain(|kept| !(kept.id == id && kept.account == account));
                saved.insert(
                    0,
                    Saved {
                        account: account.clone(),
                        id,
                        name: seen.name,
                        members: seen.members,
                        at: backcord_core::clock::now_ms(),
                        lines: seen.messages.iter().map(|message| line(message)).collect(),
                    },
                );
                saved.truncate(KEPT);
                keep(root, saved);
            }
        }
        for (id, (name, members)) in &now {
            let seen = groups.seen.entry((*id).to_owned()).or_insert_with(|| Seen {
                name: String::new(),
                members: 0,
                messages: Vec::new(),
            });
            if seen.name != *name {
                (*name).clone_into(&mut seen.name);
            }
            seen.members = *members;
        }
        // The open group's messages, shared with the timeline, when they
        // changed.
        if let Some(seen) = open.and_then(|id| groups.seen.get_mut(id)) {
            let loaded = &app.timeline.messages;
            let from = loaded.len().saturating_sub(MESSAGES);
            let same = seen.messages.len() == loaded.len() - from
                && seen
                    .messages
                    .last()
                    .zip(loaded.last())
                    .is_none_or(|(kept, last)| Arc::ptr_eq(kept, last));
            if !same && !loaded.is_empty() {
                seen.messages = loaded[from..].to_vec();
            }
        }
    });
}

/// The copies of the account's groups, with their places among them all.
fn listed<R>(root: &Path, with: impl FnOnce(&[Saved]) -> R) -> R {
    GROUPS.with_borrow_mut(|groups| with(groups.saved.get_or_insert_with(|| read(root))))
}

fn when(at: u64) -> String {
    backcord_core::clock::timestamp(i64::try_from(at / 1000).unwrap_or(0), 'f')
}

/// The card's settings: the groups saved, each with Open and Forget.
pub fn settings<'a>(ctx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let mut options: Vec<Element<'a, Message>> = vec![form::heading(theme, tr("SAVED GROUPS"))];
    GROUPS.with_borrow(|groups| {
        let saved = groups.saved.as_deref().unwrap_or_default();
        if saved.is_empty() {
            options.push(form::note(theme, tr("No group saved yet.")));
        }
        for (place, group) in saved.iter().enumerate() {
            options.push(
                column![
                    text(group.name.clone()).size(15).color(theme.text),
                    text(t(format!(
                        "Gone {} · {} people · {} messages",
                        when(group.at),
                        group.members,
                        group.lines.len()
                    )))
                    .size(13)
                    .color(theme.secondary),
                ]
                .spacing(2)
                .into(),
            );
            options.push(buttons(vec![
                action(
                    theme,
                    tr("Open"),
                    Kind::Plain,
                    Some(message(Event::Open(place))),
                )
                .into(),
                action(
                    theme,
                    tr("Forget"),
                    Kind::Plain,
                    Some(message(Event::Forget(place))),
                )
                .into(),
            ]));
        }
    });
    options.push(form::note(
        theme,
        tr("A copy has the messages BACKCORD had loaded of the group since it started: open a group now and then to have them. Discord gives nothing more of a group once you're out of it."),
    ));
    options
}

/// A copy's messages as text.
fn transcript(group: &Saved) -> String {
    let mut out = String::new();
    for line in &group.lines {
        out.extend([
            line.author.as_str(),
            " — ",
            line.time.as_str(),
            "\n",
            line.body.as_str(),
            "\n\n",
        ]);
    }
    out
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let root = app.client.root().to_owned();
    match event {
        Event::Open(place) => {
            if listed(&root, |saved| saved.get(place).is_none()) {
                return Task::none();
            }
            // Over the conversation: Settings, which it opens from, closes.
            let closed = app.update(Message::Settings(crate::settings::Event::Close));
            app.mq3.group = Some(place);
            closed
        }
        Event::Forget(place) => {
            GROUPS.with_borrow_mut(|groups| {
                let saved = groups.saved.get_or_insert_with(|| read(&root));
                if place < saved.len() {
                    saved.remove(place);
                    keep(&root, saved);
                }
            });
            app.mq3.group = None;
            Task::none()
        }
        Event::Copy(place) => listed(&root, |saved| {
            saved.get(place).map_or_else(Task::none, |group| {
                iced::clipboard::write(transcript(group))
            })
        }),
    }
}

/// A saved group's copy, read-only, over everything.
pub fn view<'a>(place: usize, ctx: Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let close = || Message::Mq3(crate::mq3::Event::Close);
    let mut body: Vec<Element<'a, Message>> = Vec::new();
    GROUPS.with_borrow(|groups| {
        let Some(group) = groups.saved.as_ref().and_then(|saved| saved.get(place)) else {
            body.push(ctx.look.dialog_head(tr("Saved Groups"), close()));
            return;
        };
        body.push(ctx.look.dialog_head(group.name.clone(), close()));
        body.push(form::note(
            theme,
            t(format!(
                "A read-only copy: you're no longer in this group. Gone {}.",
                when(group.at)
            )),
        ));
        if group.lines.is_empty() {
            body.push(
                text(tr("BACKCORD had no messages of this group loaded."))
                    .size(14)
                    .color(theme.secondary)
                    .into(),
            );
        }
        for line in &group.lines {
            body.push(
                column![
                    text(format!("{} — {}", line.author, line.time))
                        .size(13)
                        .color(theme.secondary),
                    text(line.body.clone()).size(15).color(theme.text),
                ]
                .spacing(2)
                .into(),
            );
        }
        body.push(buttons(vec![
            action(
                theme,
                tr("Copy All"),
                Kind::Plain,
                (!group.lines.is_empty()).then(|| message(Event::Copy(place))),
            )
            .into(),
            action(
                theme,
                tr("Forget"),
                Kind::Plain,
                Some(message(Event::Forget(place))),
            )
            .into(),
            action(theme, tr("Close"), Kind::Primary, Some(close())).into(),
        ]));
    });
    ctx.look.framed(body, WIDTH, close())
}

/// The groups saved, for the tests.
#[cfg(test)]
pub fn saved(root: &Path) -> Vec<Saved> {
    listed(root, <[Saved]>::to_vec)
}
