//! The plug-ins that say which servers the rail lists, Workspaces and Server
//! Hours, and how the list beside it is ordered, My Channel Order and Quiet
//! Chats Folder. Each is off unless turned on. Kept in `layout.json` as
//! `ms1_on` and `ms1_text`, by key. What they do is `crate::place_tools`'s,
//! `crate::own_order`'s and `crate::quiet_chats`'s.

use backcord_core::{application::Action, backcord_discord::kept_secrets::is_sealed};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Length,
    widget::{row, text as words},
};

use super::batches::{Backed, BatchPlugin, Rule::Safe};
use super::extras::PluginGroup;
pub use super::notify_plugins::{minutes, within};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::place_tools::{self, Hours};
use crate::quiet_chats;
use crate::settings::Page;
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of these plug-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceTools {
    Workspaces,
    ServerHours,
    ChannelOrder,
    QuietChats,
}

/// The workspace the rail shows, by its key; none shows every server.
pub const LIT: &str = "workspace_lit";
/// A workspace's own name, and its servers' ids apart by spaces, each
/// before its key.
pub const NAME: &str = "workspace_name:";
pub const SERVERS: &str = "workspace_servers:";
/// When a server hides, before its id, as [`Hours::kept`] writes it.
pub const HOURS: &str = "hours:";
/// A server's own order, before its id, as `own_order::OwnOrder` writes it.
pub const ORDER: &str = "order:";
/// The days without a message that make a DM quiet, and whether their folder
/// is open.
pub const QUIET_DAYS: &str = "quiet_days";
pub const QUIET_OPEN: &str = "quiet_open";
/// The workspaces: each one's key, and its name until it's given another.
pub const SPACES: [(&str, &str); 3] = [("1", "Games"), ("2", "Work"), ("3", "Friends")];
/// The most letters of a workspace's name.
const NAME_MOST: usize = 24;
/// The days, Monday first, as [`Hours::days`] has them from 1.
const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl PlaceTools {
    pub const ALL: [PlaceTools; 4] = [
        PlaceTools::Workspaces,
        PlaceTools::ServerHours,
        PlaceTools::ChannelOrder,
        PlaceTools::QuietChats,
    ];

    /// Its key in `ms1_on`.
    pub fn key(self) -> &'static str {
        match self {
            PlaceTools::Workspaces => "workspaces",
            PlaceTools::ServerHours => "server_hours",
            PlaceTools::ChannelOrder => "channel_order",
            PlaceTools::QuietChats => "quiet_chats",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PlaceTools::Workspaces => "Workspaces",
            PlaceTools::ServerHours => "Server Hours",
            PlaceTools::ChannelOrder => "My Channel Order",
            PlaceTools::QuietChats => "Quiet Chats Folder",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            PlaceTools::Workspaces => {
                "Three small buttons on top of the server list, Games, Work and Friends, or the names you give them: a click shows only that group's servers, another click shows them all. Only here: nothing changes on Discord."
            }
            PlaceTools::ServerHours => {
                "Hides a server from the server list at the hours and on the days you choose, from its menu: work out of sight in the evening, say. It comes back by itself."
            }
            PlaceTools::ChannelOrder => {
                "Drag a server's channels, voice channels and categories into an order of your own, from the server's menu. Only you see it: nothing changes on Discord, and one click brings the server's order back."
            }
            PlaceTools::QuietChats => {
                "Puts the direct messages that are muted, or had no message for a while, in a folder at the end of the list. A new message brings a quiet one back by itself. Nothing is closed or left."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            PlaceTools::QuietChats => PluginGroup::People,
            _ => PluginGroup::Servers,
        }
    }
}

impl BatchPlugin for PlaceTools {
    const BACKUP: &'static [Backed] = &[
        (
            "workspaces",
            Safe,
            &[
                ("workspace_lit", Safe),
                ("workspace_name:*", Safe),
                ("workspace_servers:*", Safe),
            ],
        ),
        ("server_hours", Safe, &[("hours:*", Safe)]),
        ("channel_order", Safe, &[("order:*", Safe)]),
        (
            "quiet_chats",
            Safe,
            &[("quiet_days", Safe), ("quiet_open", Safe)],
        ),
    ];

    /// A chat window has no server list.
    fn main_window_only(self) -> bool {
        true
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: PlaceTools) -> bool {
    prefs.ms1_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written; one sealed on another computer is none.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs
        .ms1_text
        .get(key)
        .map(String::as_str)
        .filter(|text| !is_sealed(text))
        .unwrap_or("")
}

/// One of these plug-ins' settings changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(PlaceTools, bool),
    Text(String, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.ms1_on.insert(plugin.key().to_owned(), on);
            cx.keep("ms1_on", &cx.layout.prefs.ms1_on);
        }
        Setting::Text(key, text) => {
            let text = if key.starts_with(NAME) {
                text.chars().take(NAME_MOST).collect()
            } else {
                text
            };
            let there = prefs.ms1_text.get_mut(&key);
            if !crate::layout::reads(cx.client.root(), &key, there) {
                cx.dispatch(Action::Notice(tr(crate::layout::SEALED).to_owned()));
                return;
            }
            if text.is_empty() {
                prefs.ms1_text.remove(&key);
            } else {
                prefs.ms1_text.insert(key, text);
            }
            cx.keep("ms1_text", &cx.layout.prefs.ms1_text);
        }
    }
    // The rail follows on the next sync (`place_tools::rail_key`).
    *cx.dirty = true;
}

/// The change that writes `text` under `key`.
fn written(key: String, text: String) -> Message {
    pref(Pref::PlaceTools(Setting::Text(key, text)))
}

/// A choice among others: filled while it's chosen.
fn choice(chosen: bool) -> Kind {
    if chosen { Kind::Primary } else { Kind::Plain }
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn place_tools_extra(
        self,
        plugin: PlaceTools,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let options = match plugin {
            PlaceTools::Workspaces => self.workspaces(),
            PlaceTools::ServerHours => self.server_hours(),
            PlaceTools::ChannelOrder => self.channel_orders(),
            PlaceTools::QuietChats => self.quiet_chats(),
        };
        (tr(plugin.name()), tr(plugin.about()), options)
    }

    /// The three names, then every server with the workspaces it's in.
    fn workspaces(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut options = vec![form::heading(theme, tr("NAMES"))];
        for (space, name) in SPACES {
            let key = format!("{NAME}{space}");
            let shown = text(prefs, &key);
            options.push(
                form::field(theme, format!("workspace-name-{space}"), tr(name), shown)
                    .on_input(move |typed| written(key.clone(), typed))
                    .into(),
            );
        }
        options.push(form::heading(theme, tr("SERVERS")));
        for server in &self.cx.state.servers {
            let spaces: [Element<'a, Message>; 3] = SPACES.map(|(space, _)| {
                let inside = place_tools::members(prefs, space).any(|id| id == server.id);
                let next = place_tools::with_member(prefs, space, &server.id, !inside);
                action(
                    theme,
                    place_tools::space_name(prefs, space),
                    choice(inside),
                    Some(written(format!("{SERVERS}{space}"), next)),
                )
                .into()
            });
            options.push(form::beside(
                words(server.name.as_str()).size(15).color(theme.text),
                row(spaces).spacing(6),
            ));
        }
        if self.cx.state.servers.is_empty() {
            options.push(form::note(theme, tr("No servers yet.")));
        }
        options.push(form::note(
            theme,
            tr("A server can be in more than one, or in none. The open server and the one you're in a call in always show, and one you join goes into the workspace shown."),
        ));
        options
    }

    /// The servers in an order of one's own, each with the way back.
    fn channel_orders(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut options = vec![form::note(
            theme,
            tr(
                "Choose My Channel Order in a server's menu, then drag. A channel can go under another category too: only here, and its permissions stay the server's.",
            ),
        )];
        for server in &self.cx.state.servers {
            let key = format!("{ORDER}{}", server.id);
            if text(prefs, &key).is_empty() {
                continue;
            }
            options.push(form::beside(
                words(server.name.as_str()).size(15).color(theme.text),
                action(
                    theme,
                    tr("Back to the Server's Order"),
                    Kind::Plain,
                    Some(written(key, String::new())),
                ),
            ));
        }
        options
    }

    /// After how many days a DM is quiet.
    fn quiet_chats(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let chosen = quiet_chats::days(&self.cx.layout.prefs);
        vec![
            form::heading(theme, tr("QUIET AFTER")),
            form::buttons(quiet_chats::DAYS.map(|days| {
                action(
                    theme,
                    t(format!("{days} days")),
                    choice(days == chosen),
                    Some(written(QUIET_DAYS.to_owned(), days.to_string())),
                )
                .into()
            })),
            form::note(
                theme,
                tr(
                    "Pinned conversations, those in a folder of yours and those in a call stay where they are. Mentions in it show on its name.",
                ),
            ),
        ]
    }

    /// Each server with hours of its own, then those to add.
    fn server_hours(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut options = Vec::new();
        let mut others: Vec<Element<'a, Message>> = Vec::new();
        for server in &self.cx.state.servers {
            let key = format!("{HOURS}{}", server.id);
            let hours = text(prefs, &key);
            if hours.is_empty() {
                others.push(
                    action(
                        theme,
                        server.name.as_str(),
                        Kind::Plain,
                        Some(written(key, Hours::NIGHT.kept())),
                    )
                    .into(),
                );
                continue;
            }
            let hours = Hours::read(hours);
            options.push(form::beside(
                words(server.name.as_str()).size(15).color(theme.text),
                action(
                    theme,
                    tr("Remove"),
                    Kind::Plain,
                    Some(written(key.clone(), String::new())),
                ),
            ));
            let (starts, ends) = (key.clone(), key.clone());
            let from = form::field(theme, format!("from-{key}"), "HH:MM", hours.from).on_input(
                move |typed| {
                    let next = Hours {
                        from: &typed,
                        ..hours
                    };
                    written(starts.clone(), next.kept())
                },
            );
            let to =
                form::field(theme, format!("to-{key}"), "HH:MM", hours.to).on_input(move |typed| {
                    let next = Hours {
                        to: &typed,
                        ..hours
                    };
                    written(ends.clone(), next.kept())
                });
            options.push(
                row![
                    words(tr("Hidden from")).size(15).color(theme.secondary),
                    from.width(Length::Fill),
                    words(tr("until")).size(15).color(theme.secondary),
                    to.width(Length::Fill),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
            );
            options.push(form::buttons((1..).zip(DAYS).map(|(day, name)| {
                let days = hours.with_day(day);
                let next = Hours {
                    days: &days,
                    ..hours
                };
                action(
                    theme,
                    tr(name),
                    choice(hours.on_day(day)),
                    Some(written(key.clone(), next.kept())),
                )
                .into()
            })));
        }
        if !others.is_empty() {
            options.push(form::heading(theme, tr("ADD A SERVER")));
            options.push(form::buttons(others));
        }
        options.push(form::note(
            theme,
            tr("Hours past midnight belong to the day they start on; a time that isn't one hides nothing. Hiding doesn't mute: its notifications still come. The open server and the one you're in a call in always show."),
        ));
        options
    }
}
