//! Mutual Scanner's part of Backy Scanner's page
//! (`backcord_core::mutual_scanner`): its switch, the servers chosen, its
//! options, Refresh from cache, the matches with what each shares with this
//! account, and the run history. It reads only what BACKCORD already holds:
//! Refresh from cache asks Discord for nothing.

use backcord_core::mutual_scanner::{self, Match, Options, Run};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, text},
};

use super::{Setting, setting, when};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    ctx::{Ctx, Cx},
    dialog::buttons,
    elide::elide,
    fonts::BOLD,
    form::{self, switch},
    layout::Prefs,
    settings::Event as SettingsEvent,
};

/// The most matches the page shows.
pub const SHOWN: usize = 200;

/// Mutual Scanner as the page shows it: the last refresh's matches, and
/// what's kept, as last read.
#[derive(Debug, Default)]
pub struct Mutual {
    /// The matches of the last refresh, and the servers it scanned; none
    /// before one.
    pub found: Vec<Match>,
    pub scanned: Option<Vec<String>>,
    runs: Vec<Run>,
    profiles: usize,
    version: Option<u64>,
    clearing: bool,
}

impl Mutual {
    pub fn read(&mut self) {
        self.version = Some(mutual_scanner::version());
        self.runs = mutual_scanner::runs();
        self.profiles = mutual_scanner::profiles();
    }

    pub fn fresh(&mut self) {
        if self.version != Some(mutual_scanner::version()) {
            self.read();
        }
    }

    /// The runs, the newest first.
    #[cfg(test)]
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }
}

/// Something done to Mutual Scanner on the page.
#[derive(Clone, Debug)]
pub enum Event {
    /// Refresh from cache.
    Refresh,
    Clear,
    ConfirmClear(bool),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Backy(super::Event::Mutual(event)))
}

/// What a scan leaves out, as `prefs` say.
pub fn options(prefs: &Prefs) -> Options {
    Options {
        bots: prefs.mutual_scanner_bots.unwrap_or(false),
        skip_friends: prefs.mutual_scanner_skip_friends.unwrap_or(false),
    }
}

pub fn update(mutual: &mut Mutual, event: Event, cx: &Cx<'_>) -> Task<Message> {
    match event {
        Event::Refresh => {
            let prefs = &cx.layout.prefs;
            if !prefs.mutual_scanner.unwrap_or(false) || prefs.mutual_scanner_servers.is_empty() {
                return Task::none();
            }
            let (found, scanned) = cx
                .client
                .app
                .mutual_scan(&prefs.mutual_scanner_servers, options(prefs));
            mutual_scanner::note_run(Run {
                at: backcord_core::clock::now_ms(),
                servers: scanned.clone(),
                matches: found.len(),
            });
            mutual.found = found;
            mutual.scanned = Some(scanned);
        }
        Event::Clear => mutual.clearing = true,
        Event::ConfirmClear(clear) => {
            mutual.clearing = false;
            if clear {
                mutual_scanner::clear();
                mutual.found.clear();
                mutual.scanned = None;
            }
        }
    }
    mutual.fresh();
    Task::none()
}

/// Mutual Scanner's part of the page, in order: its switch and note, the
/// servers, the options, Refresh from cache, the matches and the runs.
pub fn page<'a>(mutual: &'a Mutual, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    let on = prefs.mutual_scanner.unwrap_or(false);
    let bots = prefs.mutual_scanner_bots.unwrap_or(false);
    let skip = prefs.mutual_scanner_skip_friends.unwrap_or(false);
    let mut parts = vec![
        form::title(theme, tr("Mutual Scanner")),
        switch(tr("Scan cached members"), on, Some(setting(Setting::Mutual(!on))))
            .description(tr("Lists the members of the servers you choose who share mutual friends or other servers with you."))
            .view(look),
        form::note(
            theme,
            tr("It only uses people BACKCORD has already loaded: the member lists you opened, your friends and the profiles you opened. It asks Discord for nothing, and gets fuller as you open more profiles."),
        ),
        form::heading(theme, tr("SERVERS")),
    ];
    let servers: Vec<_> = cx
        .state
        .servers
        .iter()
        .filter(|server| server.discord)
        .collect();
    if servers.is_empty() {
        parts.push(form::note(theme, tr("No Discord servers yet.")));
    }
    for server in servers {
        let chosen = prefs.mutual_scanner_servers.contains(&server.id);
        parts.push(
            button(
                row![
                    cx.look.checkbox(chosen, false),
                    cx.avatar(server.icon.as_deref(), &server.name, 20.0, 6.0, 1.0),
                    elide(server.name.as_str()).size(14).color(theme.text),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([4, 6])
            .width(Length::Fill)
            .on_press(setting(Setting::MutualServer(server.id.clone())))
            .style(controls::lit_style(None, theme.hover, 6.0))
            .into(),
        );
    }
    parts.push(
        switch(
            tr("Include bots"),
            bots,
            Some(setting(Setting::MutualBots(!bots))),
        )
        .view(look),
    );
    parts.push(
        switch(
            tr("Skip existing friends"),
            skip,
            Some(setting(Setting::MutualSkipFriends(!skip))),
        )
        .view(look),
    );
    parts.push(buttons([action(
        theme,
        tr("Refresh from cache"),
        Kind::Primary,
        (on && !prefs.mutual_scanner_servers.is_empty()).then(|| message(Event::Refresh)),
    )
    .into()]));
    parts.push(form::note(
        theme,
        t(format!("{} profiles opened so far", mutual.profiles)),
    ));
    if let Some(scanned) = &mutual.scanned {
        parts.push(form::note_in(
            t(format!(
                "{} matches in {}",
                mutual.found.len(),
                scanned.join(", ")
            )),
            theme.secondary,
        ));
        for found in mutual.found.iter().take(SHOWN) {
            parts.push(match_row(found, cx));
        }
        if mutual.found.len() > SHOWN {
            parts.push(form::note(
                theme,
                t(format!("{} more not shown.", mutual.found.len() - SHOWN)),
            ));
        }
    }
    parts.extend(runs(mutual, cx));
    parts
}

/// A match: avatar, name with Bot and Friend, the servers in common and
/// the mutual friends.
fn match_row<'a>(found: &'a Match, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let tags = [(found.bot, tr("Bot")), (found.friend, tr("Friend"))];
    let name = std::iter::once(found.name.as_str())
        .chain(tags.iter().filter(|(on, _)| *on).map(|(_, tag)| *tag))
        .collect::<Vec<_>>()
        .join(" · ");
    let friends = match &found.friends {
        Some(friends) if !friends.is_empty() => t(format!(
            "{} mutual friends: {}",
            friends.len(),
            friends.join(", ")
        )),
        Some(_) => tr("No mutual friends").to_owned(),
        None => tr("Mutual friends unknown until their profile is opened").to_owned(),
    };
    let sunken = theme.sunken;
    container(
        row![
            cx.avatar(found.avatar.as_deref(), &found.name, 32.0, 16.0, 1.0),
            column![
                elide(name).size(15).font(BOLD).color(theme.text),
                text(t(format!(
                    "Servers in common: {}",
                    found.servers.join(", ")
                )))
                .size(12)
                .color(theme.secondary),
                text(friends).size(12).color(theme.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(8)
    .width(Length::Fill)
    .style(move |_| crate::style::rounded(sunken, 8))
    .into()
}

/// The run history, the newest first, and its Clear.
fn runs<'a>(mutual: &'a Mutual, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    let mut parts = vec![form::heading(theme, tr("RUN HISTORY"))];
    if mutual.runs.is_empty() {
        parts.push(form::note(theme, tr("No runs yet.")));
    }
    for run in &mutual.runs {
        parts.push(
            text(t(format!(
                "{} · {} · {} matches",
                when(run.at, twelve_hour),
                run.servers.join(", "),
                run.matches
            )))
            .size(13)
            .color(theme.text)
            .into(),
        );
    }
    let clear = (!mutual.runs.is_empty() || mutual.profiles > 0).then(|| message(Event::Clear));
    if mutual.clearing {
        parts.push(form::note_in(
            tr("Forget the runs and what opened profiles said? Nothing changes on Discord."),
            theme.text,
        ));
        parts.push(buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                Some(message(Event::ConfirmClear(false))),
            )
            .into(),
            action(
                theme,
                tr("Clear scanner data"),
                Kind::Danger,
                Some(message(Event::ConfirmClear(true))),
            )
            .into(),
        ]));
    } else {
        parts.push(buttons([action(
            theme,
            tr("Clear scanner data"),
            Kind::Danger,
            clear,
        )
        .into()]));
    }
    parts
}
