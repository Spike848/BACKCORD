//! Services & Privacy: every service outside this computer BACKCORD can
//! talk to, what each is sent and when, with the way to the switch that stops
//! it; what each custom plug-in may use; and the problem report
//! (`backcord_core::problem_report`), shown before it's copied.

use backcord_core::{
    application::AppState,
    plugins::{Permission, Plugin},
    problem_report::{self, Facts},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Font, Length, Task,
    widget::{column, container, row, text},
};

use services::{SERVICES, Service, Stop};

use super::super::{Event as Change, Page, Section, Settings, page_room};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    fonts::BOLD,
    form,
    layout::Layout,
    theme::Theme,
};

pub mod services;

/// Under this width the table of plug-ins goes on a line for each cell.
const TABLE: f32 = 520.0;

#[derive(Clone, Debug)]
pub enum Event {
    /// Make the report, and it as made, to read.
    Make,
    Made(String),
    Copy,
    Discard,
}

/// The problem report, from its button to its copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Report {
    #[default]
    None,
    Making,
    Ready(String),
}

fn send(event: Event) -> Option<Message> {
    Some(Message::Settings(Change::Trust(event)))
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn services_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (needed, others): (Vec<_>, Vec<_>) = SERVICES
            .iter()
            .partition(|service| matches!(service.stop, Stop::Needed));
        let list = |services: Vec<&'static Service>| {
            form::group(services.into_iter().map(|one| service(theme, one)))
        };
        form::page([
            form::title(theme, tr("Services & Privacy")),
            form::note(
                theme,
                tr(
                    "What BACKCORD can talk to outside this computer. Each of them sees your IP address, as any site does, unless a proxy or a tunnel is on. Nothing else is contacted, and BACKCORD has no server of its own.",
                ),
            ),
            form::group([form::heading(theme, tr("NEEDED TO WORK")), list(needed)]),
            form::group([form::heading(theme, tr("OUTSIDE SERVICES")), list(others)]),
            self.plugins_table(),
            self.problem_report(),
        ])
    }

    /// What each custom plug-in may use, a row each.
    fn plugins_table(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::heading(theme, tr("WHAT CUSTOM PLUGINS MAY USE"))];
        // They run in the main window alone, as their cards say.
        if crate::chatwin::is_child() {
            parts.push(form::note(
                theme,
                tr("Custom plugins are in BACKCORD's main window: turn them on and off there."),
            ));
            return form::group(parts);
        }
        let plugins = backcord_core::plugins::list();
        if plugins.is_empty() {
            parts.push(form::note(theme, tr("No custom plugins are installed.")));
            return form::group(parts);
        }
        parts.push(form::note(
            theme,
            tr(
                "As each plugin's plugin.toml asks. One that asks for more after an update stays off until you turn it on again.",
            ),
        ));
        let wide = page_room(self.cx.look.window) >= TABLE;
        if wide {
            let names = [tr("Plugin")].into_iter().chain(COLUMNS.map(tr));
            parts.push(cells(names.map(|name| {
                text(name).size(13).font(BOLD).color(theme.muted).into()
            })));
        }
        for plugin in &plugins {
            parts.push(form::rule(theme));
            parts.push(plugin_row(theme, plugin, wide));
        }
        parts.push(form::buttons([action(
            theme,
            tr("Manage Custom Plugins"),
            Kind::Plain,
            Some(Message::Settings(Change::Find(
                Section::Extras,
                tr("Custom Plugins").to_owned(),
            ))),
        )
        .into()]));
        form::group(parts)
    }

    fn problem_report(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::heading(theme, tr("PROBLEM REPORT")),
            form::note(
                theme,
                tr(
                    "The version, Windows, the graphics card, the settings that matter and the last errors, to paste where you ask for help. Names, ids, messages, addresses, folders and passwords are taken out. Nothing is sent: read it, then copy it.",
                ),
            ),
        ];
        let make = |label| action(theme, label, Kind::Plain, send(Event::Make));
        match &self.s.report {
            Report::None => parts.push(form::buttons([make(tr("Prepare Report")).into()])),
            Report::Making => parts.push(form::note(theme, tr("Preparing the report..."))),
            Report::Ready(report) => {
                let ground = theme.sidebar;
                parts.push(
                    container(
                        text(report.as_str())
                            .size(12)
                            .font(Font::MONOSPACE)
                            .wrapping(text::Wrapping::WordOrGlyph)
                            .color(theme.text),
                    )
                    .padding(16)
                    .width(Length::Fill)
                    .style(move |_| crate::style::rounded(ground, 8))
                    .into(),
                );
                parts.push(form::buttons([
                    action(theme, tr("Copy report"), Kind::Primary, send(Event::Copy)).into(),
                    make(tr("Prepare Again")).into(),
                    action(theme, tr("Discard"), Kind::Plain, send(Event::Discard)).into(),
                ]));
            }
        }
        form::group(parts)
    }
}

/// A service: its name and hosts, what it's sent and when, and the way to its
/// switch.
fn service<'a>(theme: &Theme, service: &'static Service) -> Element<'a, Message> {
    let line = |name: &'static str, words: &'static str| {
        text(format!("{name}: {}", tr(words)))
            .size(13)
            .color(theme.secondary)
    };
    let mut about = column![text(tr(service.name)).size(16).font(BOLD).color(theme.text)]
        .spacing(4)
        .width(Length::Fill);
    if !service.hosts.is_empty() {
        about = about.push(
            text(service.hosts.join(", "))
                .size(12)
                .wrapping(text::Wrapping::WordOrGlyph)
                .color(theme.muted),
        );
    }
    about = about
        .push(line(tr("What it gets"), service.sends))
        .push(line(tr("When"), service.when));
    let goes = match service.stop {
        Stop::Needed => {
            about = about.push(line(
                tr("How to stop it"),
                "BACKCORD is a Discord client: only signing out stops it.",
            ));
            None
        }
        Stop::Never(why) => {
            about = about.push(line(tr("How to stop it"), why));
            None
        }
        Stop::Plugin(name) => Some(Change::ToPlugin(name)),
        Stop::Setting(section, label) => Some(Change::Find(section, tr(label).to_owned())),
        Stop::Page(section) => Some(Change::Open(section)),
    };
    let shown: Element<'a, Message> = match goes {
        Some(event) => form::beside(
            about,
            action(
                theme,
                tr("Go to Its Switch"),
                Kind::Plain,
                Some(Message::Settings(event)),
            )
            .small(),
        ),
        None => about.into(),
    };
    let ground = theme.sidebar;
    container(shown)
        .padding(16)
        .width(Length::Fill)
        .style(move |_| crate::style::rounded(ground, 8))
        .into()
}

/// The table's columns after the plug-in's name.
pub const COLUMNS: [&str; 4] = ["Internet", "Files", "Programs", "Discord"];

/// What a plug-in with `permissions`, and `sites` listed, may use, for each
/// of [`COLUMNS`].
pub fn may_use(permissions: &[Permission], sites: &[String]) -> [String; 4] {
    let has = |permission| permissions.contains(&permission);
    let full = has(Permission::FullAccess);
    let internet = if full {
        tr("Any site").to_owned()
    } else if !has(Permission::Network) {
        tr("No").to_owned()
    } else if sites.is_empty() {
        tr("none listed").to_owned()
    } else {
        sites.join(", ")
    };
    let files = if full {
        tr("Any file")
    } else if has(Permission::Files) {
        tr("Only its own folder")
    } else {
        tr("No")
    };
    let mut discord = Vec::new();
    if has(Permission::Gateway) {
        discord.push(tr("Sees everything"));
    } else if has(Permission::Read) {
        discord.push(tr("Reads messages"));
    }
    if has(Permission::Send) {
        discord.push(tr("Sends messages"));
    }
    if discord.is_empty() {
        discord.push(tr("No"));
    }
    [
        internet,
        files.to_owned(),
        if full { tr("Any program") } else { tr("No") }.to_owned(),
        discord.join(", "),
    ]
}

/// The table's cells, the name's wider.
fn cells<'a>(parts: impl Iterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    let mut line = row![].spacing(12).width(Length::Fill);
    for (at, part) in parts.enumerate() {
        let share = if at == 0 { 4 } else { 3 };
        line = line.push(container(part).width(Length::FillPortion(share)));
    }
    line.into()
}

fn plugin_row<'a>(theme: &Theme, plugin: &Plugin, wide: bool) -> Element<'a, Message> {
    let name = if plugin.manifest.name.is_empty() {
        &plugin.id
    } else {
        &plugin.manifest.name
    };
    let said = |words: String, colour: iced::Color| -> Element<'a, Message> {
        text(words)
            .size(13)
            .wrapping(text::Wrapping::WordOrGlyph)
            .color(colour)
            .into()
    };
    let state = if plugin.asks_more.is_some() {
        tr("Off: it asks for more")
    } else if plugin.enabled {
        tr("On")
    } else {
        tr("Off")
    };
    let named = column![
        text(name.clone())
            .size(14)
            .font(BOLD)
            .wrapping(text::Wrapping::WordOrGlyph)
            .color(theme.text),
        said(state.to_owned(), theme.muted),
    ]
    .spacing(2);
    let uses = may_use(&plugin.permissions, &plugin.manifest.domains);
    if wide {
        let uses = uses.into_iter().map(|use_| said(use_, theme.text));
        return cells(std::iter::once(named.into()).chain(uses));
    }
    let mut lines = named;
    for (column, use_) in COLUMNS.into_iter().zip(uses) {
        lines = lines.push(said(format!("{}: {use_}", tr(column)), theme.text));
    }
    lines.width(Length::Fill).into()
}

impl Settings {
    pub(in crate::settings) fn trust(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Make if self.report != Report::Making => {
                self.report = Report::Making;
                let root = cx.client.root().to_owned();
                let build = cx.build;
                let facts = Facts {
                    version: format!("{} ({})", build.version, build.channel),
                    settings: matter(cx.layout),
                    names: names(cx.state()),
                };
                // Its log and the graphics card are asked off the window's
                // thread.
                let make = async move {
                    tokio::task::spawn_blocking(move || problem_report::make(&root, &facts))
                        .await
                        .unwrap_or_default()
                };
                return Task::perform(make, |report| {
                    Message::Settings(Change::Trust(Event::Made(report)))
                });
            }
            Event::Make => {}
            Event::Made(report) => self.report = Report::Ready(report),
            Event::Copy => {
                if let Report::Ready(report) = &self.report {
                    let report = report.clone();
                    cx.dispatch(backcord_core::application::Action::Notice(
                        "Report copied. Nothing was sent.".to_owned(),
                    ));
                    return iced::clipboard::write(report);
                }
            }
            Event::Discard => self.report = Report::None,
        }
        Task::none()
    }
}

/// The settings that change how BACKCORD draws, connects and starts. What the
/// person wrote or picked is only said to be there.
pub fn matter(layout: &Layout) -> Vec<(&'static str, &'static str)> {
    let on = |on: bool| if on { "on" } else { "off" };
    let prefs = &layout.prefs;
    let voice = &layout.voice;
    vec![
        ("Safe Mode", on(backcord_core::sysplus_safe::active())),
        (
            "Graphics card draws the window",
            on(prefs.gpu_rendering.unwrap_or(true)),
        ),
        (
            "Low-power graphics card",
            match prefs.gpu_low_power {
                None => "automatic",
                Some(low) => on(low),
            },
        ),
        (
            "Graphics card encodes video",
            on(voice.gpu_encoding.unwrap_or(true)),
        ),
        (
            "Graphics card decodes video",
            match voice.gpu_decoding {
                None => "automatic",
                Some(uses) => on(uses),
            },
        ),
        ("Reduced motion", on(prefs.reduce_motion.unwrap_or(false))),
        ("Trim memory", on(prefs.trim_memory.unwrap_or(false))),
        ("Data Saver", on(prefs.data_saver.unwrap_or(false))),
        ("Battery mode", on(prefs.battery_mode.unwrap_or(false))),
        ("Slow frames noted", on(prefs.slow_frames.unwrap_or(false))),
        (
            "System title bar",
            on(layout.system_title_bar.unwrap_or(false)),
        ),
        ("Detailed logs", on(prefs.detailed_logs.unwrap_or(false))),
        ("Proxy", on(prefs.proxy_on.unwrap_or(false))),
        (
            "DNS",
            match prefs.dns {
                None | Some(0) => "system",
                Some(1) => "Cloudflare",
                Some(2) => "Google",
                Some(3) => "Quad9",
                Some(_) => "custom",
            },
        ),
        ("Nightly updates", on(prefs.update_nightlies)),
        (
            "Theme",
            if layout.theme.is_some() {
                "chosen"
            } else {
                "default"
            },
        ),
        (
            "Custom plug-ins on",
            match backcord_core::plugins::list()
                .iter()
                .filter(|plugin| plugin.enabled)
                .count()
            {
                0 => "none",
                1 => "one",
                _ => "several",
            },
        ),
    ]
}

/// The names BACKCORD knows, for the report to take out.
pub fn names(state: &AppState) -> Vec<String> {
    let mut names: Vec<String> = [&state.account_name, &state.account_username]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    names.extend(state.saved_accounts.iter().map(|one| one.name.clone()));
    names.extend(state.servers.iter().map(|server| server.name.clone()));
    names.extend(state.rooms.iter().map(|room| room.name.clone()));
    for friend in &state.friends {
        names.push(friend.name.clone());
        names.extend(friend.nickname.clone());
    }
    for person in &state.discord_blocked {
        names.push(person.name.clone());
        names.extend(person.username.clone());
    }
    if let Some(Ok(members)) = &state.members {
        for member in members.iter() {
            names.push(member.name.clone());
            names.extend(member.username.clone());
        }
    }
    names.extend(state.messages.iter().map(|message| message.author.clone()));
    names
}
