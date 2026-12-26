//! Backy Scanner's page, the mutual scan (`backcord_core::mutual_scanner`):
//! its hero and metric tags; Server scope, the servers chosen, filtered; Live run, its
//! switch and options, Refresh from cache and its badges; and three tabs:
//! the live matches, each a card with what it shares with this account and
//! Load profile; the run history, searched; and the profile cache, what
//! each profile opened or kept said. It reads only what BACKCORD already
//! holds: Refresh from cache asks Discord for nothing, and Load profile
//! opens that one person's profile, one request, as clicking their name
//! does; the mutual friends fill in once it comes.

use backcord_core::{
    application::Action,
    member_collect, member_profiles,
    mutual_scanner::{self, Match, Options, Run},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, row, text},
};

use super::{
    Setting,
    kit::{self, Tone},
    setting, when,
};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::{Ctx, Cx},
    elide::elide,
    fonts::BOLD,
    form::{self, switch},
    layout::Prefs,
    pictures::Icon,
    settings::{
        Event as SettingsEvent, ToolJob as Job,
        tool_plugins::{MembersOut, collected_report, exporting, members_found},
    },
};

/// The most matches, and profiles kept, the page shows.
pub const SHOWN: usize = 200;
pub const CACHE_SHOWN: usize = 100;
const SERVERS_FIELD: &str = "backy-mutual-servers";
const RUNS_FIELD: &str = "backy-mutual-runs";
const CACHE_FIELD: &str = "backy-mutual-cache";

/// The tabs under Live run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Matches,
    Runs,
    Cache,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Matches, Tab::Runs, Tab::Cache];

    fn name(self) -> &'static str {
        match self {
            Tab::Matches => tr("Live matches"),
            Tab::Runs => tr("Run history"),
            Tab::Cache => tr("Profile cache"),
        }
    }
}

/// A profile whose mutuals are known, as the profile cache lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cached {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub servers: usize,
    pub friends: usize,
    pub at: u64,
}

/// Mutual Scanner as the page shows it: the last refresh's matches, and
/// what's kept, as last read; the tab chosen and the searches.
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
    pub tab: Tab,
    pub servers_query: String,
    pub runs_query: String,
    pub cache_query: String,
    /// The profile cache, newest first, as last read.
    cache: Vec<Cached>,
    /// The members of the last export read in, which the matches are
    /// made again from as profiles say more; none after a refresh from
    /// the cache.
    imported: Vec<mutual_scanner::Member>,
    /// What the last export read in, or Export and analyse, said.
    pub note: Option<String>,
}

impl Mutual {
    pub fn read(&mut self) {
        self.version = Some(mutual_scanner::version());
        self.runs = mutual_scanner::runs();
        self.profiles = mutual_scanner::profiles();
    }

    /// Reads what's kept again if it changed: whether it did.
    pub fn fresh(&mut self) -> bool {
        let changed = self.version != Some(mutual_scanner::version());
        if changed {
            self.read();
        }
        changed
    }

    /// The runs, the newest first.
    #[cfg(test)]
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// The pictures the page shows: the matches', and the cache's.
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        let cache = (self.tab == Tab::Cache).then_some(&self.cache);
        self.found
            .iter()
            .take(SHOWN)
            .filter_map(|found| found.avatar.as_deref())
            .chain(
                cache
                    .into_iter()
                    // `read_cache` keeps at most `CACHE_SHOWN`.
                    .flatten()
                    .filter_map(|cached| cached.avatar.as_deref()),
            )
    }

    /// The profile cache read again, the names as BACKCORD knows them.
    fn read_cache(&mut self, app: &backcord_core::application::Application) {
        let words = self.cache_query.trim().to_lowercase();
        self.cache = mutual_scanner::learned()
            .into_iter()
            .filter_map(|(id, learned)| {
                let (name, avatar) = app.known_user(&id).unwrap_or_else(|| (id.clone(), None));
                (words.is_empty() || id.starts_with(&words) || name.to_lowercase().contains(&words))
                    .then_some(Cached {
                        servers: learned.servers.len(),
                        friends: learned.friends.len(),
                        at: learned.at,
                        id,
                        name,
                        avatar,
                    })
            })
            .take(CACHE_SHOWN)
            .collect();
    }

    /// The runs the history's search keeps.
    fn runs_found(&self) -> Vec<&Run> {
        let words = self.runs_query.trim().to_lowercase();
        self.runs
            .iter()
            .filter(|run| {
                words.is_empty()
                    || run
                        .servers
                        .iter()
                        .any(|server| server.to_lowercase().contains(&words))
            })
            .collect()
    }
}

/// Something done to Mutual Scanner on the page.
#[derive(Clone, Debug)]
pub enum Event {
    /// Refresh from cache.
    Refresh,
    Clear,
    ConfirmClear(bool),
    /// A match's Load profile, or a click on them: in the server, by id,
    /// the user's profile.
    LoadProfile(String, String),
    Tab(usize),
    ServersQuery(String),
    /// Every server the filter shows chosen, or none.
    SelectVisible,
    ClearServers,
    RunsQuery(String),
    CacheQuery(String),
    /// A chosen server's Export and analyse, by the window's id: every
    /// member this account can get, as Member Export collects them, with
    /// their profiles, then read in.
    ExportAnalyse(String),
    /// Its members collected for the account given, or why not; their
    /// profiles are asked next.
    Collected(
        Option<String>,
        String,
        Box<Result<member_collect::Collected, String>>,
    ),
    /// The export done, for the account given: read in, then saved as
    /// Member Export saves it.
    Exported(Option<String>, Box<MembersOut>),
    /// Stop, while the export collects members or asks for profiles.
    StopExport,
    /// Import an export…: a Member Export file to pick, and what was in
    /// it (none when none was picked).
    Import,
    Imported(Option<(String, String)>),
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

/// The matches again from the cache, and the servers scanned; none while
/// it's off or no server is chosen.
fn scan(cx: &Cx<'_>) -> Option<(Vec<Match>, Vec<String>)> {
    let prefs = &cx.layout.prefs;
    if !prefs.mutual_scanner.unwrap_or(false) || prefs.mutual_scanner_servers.is_empty() {
        return None;
    }
    Some(
        cx.client
            .app
            .mutual_scan(&prefs.mutual_scanner_servers, options(prefs)),
    )
}

/// The Discord servers the filter keeps, by the window's id.
fn servers_shown<'a>(
    servers: &'a [std::sync::Arc<backcord_core::chat::ChatServer>],
    query: &str,
) -> Vec<&'a std::sync::Arc<backcord_core::chat::ChatServer>> {
    let words = query.trim().to_lowercase();
    servers
        .iter()
        .filter(|server| server.discord)
        .filter(|server| {
            words.is_empty()
                || server.name.to_lowercase().contains(&words)
                || server.id.contains(&words)
        })
        .collect()
}

pub fn update(mutual: &mut Mutual, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    match event {
        Event::Refresh => {
            let Some((found, scanned)) = scan(cx) else {
                return Task::none();
            };
            mutual.imported.clear();
            mutual.note = None;
            mutual_scanner::note_run(Run {
                at: backcord_core::clock::now_ms(),
                servers: scanned.clone(),
                matches: found.len(),
            });
            mutual.found = found;
            mutual.scanned = Some(scanned);
            mutual.tab = Tab::Matches;
        }
        Event::Clear => mutual.clearing = true,
        Event::ConfirmClear(clear) => {
            mutual.clearing = false;
            if clear {
                mutual_scanner::clear();
                mutual.found.clear();
                mutual.scanned = None;
                // Nor an export read in, which the tick would match again.
                mutual.imported.clear();
                mutual.note = None;
            }
        }
        Event::LoadProfile(guild, user) => {
            cx.dispatch(Action::ShowScannedProfile {
                guild: Some(guild).filter(|guild| !guild.is_empty()),
                user,
            });
        }
        Event::Tab(index) => {
            mutual.tab = Tab::ALL.get(index).copied().unwrap_or_default();
        }
        Event::ServersQuery(query) => mutual.servers_query = query,
        Event::SelectVisible | Event::ClearServers => {
            let mut chosen = cx.layout.prefs.mutual_scanner_servers.clone();
            if matches!(event, Event::SelectVisible) {
                for server in servers_shown(&cx.state().servers, &mutual.servers_query) {
                    if !chosen.contains(&server.id) {
                        chosen.push(server.id.clone());
                    }
                }
            } else {
                chosen.clear();
            }
            super::set(Setting::MutualServers(chosen), cx);
        }
        Event::RunsQuery(query) => mutual.runs_query = query,
        Event::CacheQuery(query) => mutual.cache_query = query,
        Event::ExportAnalyse(server) => {
            if !cx.layout.prefs.mutual_scanner.unwrap_or(false) || exporting() {
                return Task::none();
            }
            let Some(guild) = backcord_core::discord::parse_server(&server).map(str::to_owned)
            else {
                return Task::none();
            };
            // One of its channels, whose member list's rows are asked for
            // too: the one open, else its first.
            let state = cx.state();
            let channel = state
                .selected
                .iter()
                .chain(
                    state
                        .servers
                        .iter()
                        .filter(|known| known.id == server)
                        .flat_map(|known| &known.channels),
                )
                .filter_map(|room| backcord_core::discord::parse_room(room))
                .find(|(of, _)| *of == guild)
                .map(|(_, channel)| channel.to_owned());
            let account = state.discord_user.clone();
            mutual.note = None;
            // Every member this account can get, as Member Export collects
            // them.
            return Task::perform(member_collect::collect(guild, channel), move |collected| {
                message(Event::Collected(account, server, Box::new(collected)))
            });
        }
        // Another account since: who shares what with the one left would be
        // kept as this one's.
        Event::Collected(account, ..) | Event::Exported(account, _)
            if account != cx.state().discord_user => {}
        Event::Collected(account, server, collected) => {
            // Not connected: the members BACKCORD holds, as before.
            let Some((guild, place, held)) = cx.client.app.mutual_export(&server) else {
                return Task::none();
            };
            let (members, report, finished) = match *collected {
                Ok(collected) => {
                    let report = collected_report(&collected);
                    (collected.members, report, collected.finished)
                }
                Err(why) => (
                    held,
                    t(format!("Couldn't collect every member: {why}")),
                    true,
                ),
            };
            mutual.note = Some(report.clone());
            // Member Export's own profile requests: one after another,
            // waiting out Discord's limits, with its progress and Stop. Stop
            // pressed while collecting asks for none.
            let users: Vec<String> = members
                .iter()
                .filter(|member| finished && !member.bot)
                .map(|member| member.id.clone())
                .collect();
            return Task::perform(
                member_profiles::fetch(users, Some(guild.clone())),
                move |profiles| {
                    message(Event::Exported(
                        account,
                        Box::new(
                            MembersOut::new(members, place, Some(profiles), Some(guild))
                                .reporting(report),
                        ),
                    ))
                },
            );
        }
        Event::Exported(_, out) => {
            let label = out.place().to_owned();
            analyse(mutual, &out.json(), label, cx);
            // How many were found, against the server's count, stays said.
            if let Some(report) = out.report() {
                let read = mutual.note.take().unwrap_or_default();
                mutual.note = Some(format!("{report} {read}").trim().to_owned());
            }
            mutual.fresh();
            // Saved as Member Export saves it, the file chosen.
            return Task::done(Message::ToolJob(Job::SaveMembers(out)));
        }
        Event::StopExport => {
            member_collect::stop();
            member_profiles::stop();
        }
        // Off, what's kept isn't read, so nothing read in would be kept.
        Event::Import | Event::Imported(Some(_))
            if !cx.layout.prefs.mutual_scanner.unwrap_or(false) =>
        {
            mutual.note = Some(tr("Turn it on to use this.").to_owned());
        }
        Event::Import => {
            return Task::perform(
                async {
                    let file = crate::file_dialog::new()
                        .set_title(tr("Import an export"))
                        .add_filter("JSON", &["json"])
                        .pick_file()
                        .await?;
                    let text = String::from_utf8_lossy(&file.read().await).into_owned();
                    Some((file.file_name(), text))
                },
                |picked| message(Event::Imported(picked)),
            );
        }
        Event::Imported(Some((name, text))) => analyse(mutual, &text, name, cx),
        Event::Imported(None) => {}
    }
    mutual.fresh();
    if mutual.tab == Tab::Cache {
        mutual.read_cache(&cx.client.app);
    }
    Task::none()
}

/// Reads in a Member Export file's JSON: its members and what their
/// profiles said join the scanner, the matches among them show, and a run
/// is kept under `label` (the server exported, or the file); or what was
/// wrong with it.
fn analyse(mutual: &mut Mutual, text: &str, label: String, cx: &Cx<'_>) {
    match cx.client.app.mutual_import(text, options(&cx.layout.prefs)) {
        Ok((imported, found)) => {
            mutual_scanner::note_run(Run {
                at: backcord_core::clock::now_ms(),
                servers: vec![label.clone()],
                matches: found.len(),
            });
            mutual.note = Some(t(format!(
                "Read {} members, {} with their profiles.",
                imported.members.len(),
                imported.profiles
            )));
            mutual.imported = imported.members;
            mutual.found = found;
            mutual.scanned = Some(vec![label]);
            mutual.tab = Tab::Matches;
        }
        Err(why) => mutual.note = Some(t(format!("Couldn't read the export: {why}"))),
    }
}

/// The page's look for changes: what's kept read again, and as a profile
/// opened says more, the matches shown made again from the cache, or from
/// the export read in, with no run kept.
pub fn tick(mutual: &mut Mutual, cx: &Cx<'_>) {
    if !mutual.fresh() {
        return;
    }
    if !mutual.imported.is_empty() {
        let options = options(&cx.layout.prefs);
        mutual.found = mutual_scanner::with_learned(|learned| {
            mutual_scanner::scan(mutual.imported.clone(), learned, options)
        });
    } else if mutual.scanned.is_some()
        && let Some((found, scanned)) = scan(cx)
    {
        mutual.found = found;
        mutual.scanned = Some(scanned);
    }
    if mutual.tab == Tab::Cache {
        mutual.read_cache(&cx.client.app);
    }
}

/// Backy Scanner's page, in order: the hero,
/// Server scope, and Live run with its tabs.
pub fn page<'a>(mutual: &'a Mutual, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    vec![
        kit::hero(
            look,
            tr("Backy Scanner"),
            tr("Cache and Member Export"),
            tr(
                "Lists the members of the servers you choose who share mutual friends or other servers with you.",
            ),
            vec![
                kit::metric_tag(
                    look,
                    Icon::Link,
                    tr("Match mode"),
                    tr("Any mutual").to_owned(),
                ),
                kit::metric_tag(
                    look,
                    Icon::Folder,
                    tr("Selected servers"),
                    prefs.mutual_scanner_servers.len().to_string(),
                ),
                kit::metric_tag(
                    look,
                    Icon::Clock,
                    tr("Saved runs"),
                    mutual.runs.len().to_string(),
                ),
                kit::metric_tag(
                    look,
                    Icon::User,
                    tr("Profiles known"),
                    mutual.profiles.to_string(),
                ),
            ],
        ),
        kit::notice(
            look,
            tr(
                "Refresh from cache only uses people BACKCORD has already loaded: the member lists you opened, your friends and the profiles you opened, and asks Discord for nothing. Export and analyse runs Member Export on a chosen server: it collects every member this account can get, a little at a time within Discord's limits, asks for each one's profile, one after another, then reads the file in. Import an export reads in one made before.",
            ),
        ),
        scope(mutual, cx),
        live(mutual, cx),
    ]
}

/// Server Scope: the servers, filtered, each chosen or not, with Select
/// visible and Clear.
fn scope<'a>(mutual: &'a Mutual, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let chosen = &cx.layout.prefs.mutual_scanner_servers;
    let shown = servers_shown(&cx.state.servers, &mutual.servers_query);
    let mut body = column![
        kit::head(
            theme,
            tr("Server scope"),
            tr("Pick the servers whose cached members are checked for a mutual friend or another server in common."),
            Some(
                row![
                    action(
                        theme,
                        tr("Select visible"),
                        Kind::Ghost,
                        (!shown.is_empty()).then(|| message(Event::SelectVisible)),
                    )
                    .small(),
                    action(
                        theme,
                        tr("Clear"),
                        Kind::Ghost,
                        (!chosen.is_empty()).then(|| message(Event::ClearServers)),
                    )
                    .small(),
                ]
                .spacing(6)
                .into()
            ),
        ),
        kit::search(
            cx.look,
            SERVERS_FIELD,
            tr("Filter servers by name or id"),
            &mutual.servers_query,
            |query| message(Event::ServersQuery(query)),
        ),
        row![
            text(tr("Only the members BACKCORD already holds are read."))
                .size(13)
                .color(theme.muted)
                .width(Length::Fill),
            kit::chip(theme, t(format!("{} selected", chosen.len())), true),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(kit::INSIDE);
    if cx.state.servers.iter().all(|server| !server.discord) {
        body = body.push(kit::empty(
            cx.look,
            Icon::Folder,
            tr("No Discord servers yet."),
            tr("Join or open a server and it shows here."),
        ));
    } else if shown.is_empty() {
        body = body.push(kit::empty(
            cx.look,
            Icon::Folder,
            tr("No servers match this filter."),
            tr("Broaden the search."),
        ));
    }
    let on = cx.layout.prefs.mutual_scanner.unwrap_or(false);
    let busy = exporting();
    let said = member_collect::progress()
        .map(|(found, total)| members_found(found, total))
        .or_else(|| {
            member_profiles::progress()
                .map(|(done, total)| t(format!("Profiles: {done} of {total}")))
        });
    if let Some(said) = said {
        body = body.push(
            row![
                text(said)
                    .size(13)
                    .color(theme.secondary)
                    .width(Length::Fill),
                action(
                    theme,
                    tr("Stop"),
                    Kind::Danger,
                    Some(message(Event::StopExport))
                )
                .small(),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    let mut list = column![].spacing(4);
    for server in shown {
        let picked = chosen.contains(&server.id);
        // A chosen server's Export and analyse, while it's on and no
        // export runs.
        let export = picked.then(|| {
            action(
                theme,
                tr("Export and analyse"),
                Kind::Plain,
                (on && !busy).then(|| message(Event::ExportAnalyse(server.id.clone()))),
            )
            .small()
        });
        let pick = kit::pressable(
            theme,
            &server.name,
            row![
                cx.look.checkbox(picked, false),
                cx.avatar(server.icon.as_deref(), &server.name, 28.0, 8.0, 1.0),
                column![
                    elide(server.name.as_str())
                        .size(14)
                        .font(BOLD)
                        .color(theme.text),
                    text(
                        backcord_core::discord::parse_server(&server.id)
                            .unwrap_or(&server.id)
                            .to_owned()
                    )
                    .size(11)
                    .color(theme.muted),
                ]
                .spacing(1)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            setting(Setting::MutualServer(server.id.clone())),
        );
        list = list.push(match export {
            Some(export) => row![pick, export]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            None => pick,
        });
    }
    kit::panel(theme, body.push(list))
}

/// Live Run: the switch and options, Refresh from cache and Clear, the
/// last refresh's badges, and the tabs.
fn live<'a>(mutual: &'a Mutual, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    let on = prefs.mutual_scanner.unwrap_or(false);
    let bots = prefs.mutual_scanner_bots.unwrap_or(false);
    let skip = prefs.mutual_scanner_skip_friends.unwrap_or(false);
    let state = match &mutual.scanned {
        Some(_) => t(format!("{} matches", mutual.found.len())),
        None => tr("Idle").to_owned(),
    };
    let mut body = column![
        kit::head(
            theme,
            tr("Live run"),
            tr("Refresh from cache builds the list at once from memory; open a match's profile to learn its mutual friends."),
            Some(kit::chip(theme, state, mutual.scanned.is_some())),
        ),
        switch(tr("Scan cached members"), on, Some(setting(Setting::Mutual(!on))))
            .description(tr("Also learns the mutuals of every profile opened while it's on, and of those BACKCORD kept from before."))
            .view(look),
        switch(
            tr("Include bots"),
            bots,
            Some(setting(Setting::MutualBots(!bots))),
        )
        .description(tr("Leave off if you only care about people."))
        .view(look),
        switch(
            tr("Skip existing friends"),
            skip,
            Some(setting(Setting::MutualSkipFriends(!skip))),
        )
        .description(tr("Useful if you only want people who aren't your friends yet."))
        .view(look),
    ]
    .spacing(kit::GAP);
    let clear = (!mutual.runs.is_empty() || mutual.profiles > 0).then(|| message(Event::Clear));
    body = body.push(
        // On as many lines as they need: the last was squeezed to its dots.
        form::beside(
            row![
                kit::run(
                    theme,
                    tr("Refresh from cache"),
                    (on && !prefs.mutual_scanner_servers.is_empty())
                        .then(|| message(Event::Refresh)),
                ),
                action(
                    theme,
                    tr("Import an export…"),
                    Kind::Plain,
                    Some(message(Event::Import)),
                )
                .small(),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .wrap()
            .vertical_spacing(8),
            action(theme, tr("Clear scanner data"), Kind::Danger, clear).small(),
        ),
    );
    if let Some(note) = &mutual.note {
        body = body.push(form::note(theme, note.clone()));
    }
    if mutual.clearing {
        body = body.push(form::note_in(
            tr("Forget the runs and what opened profiles said? Nothing changes on Discord."),
            theme.text,
        ));
        body = body.push(form::buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                Some(message(Event::ConfirmClear(false))),
            )
            .small()
            .into(),
            action(
                theme,
                tr("Clear scanner data"),
                Kind::Danger,
                Some(message(Event::ConfirmClear(true))),
            )
            .small()
            .into(),
        ]));
    }
    if let Some(scanned) = &mutual.scanned {
        let unknown = mutual
            .found
            .iter()
            .filter(|found| found.friends.is_none())
            .count();
        let mut badges = vec![
            kit::badge(
                theme,
                t(format!("{} matches", mutual.found.len())),
                Tone::Plain,
            ),
            kit::badge(theme, t(format!("{} servers", scanned.len())), Tone::Quiet),
            kit::badge(
                theme,
                t(format!("{} profiles known", mutual.profiles)),
                Tone::Quiet,
            ),
        ];
        if unknown > 0 {
            badges.push(kit::badge(
                theme,
                t(format!("{unknown} without a profile")),
                Tone::Warn,
            ));
        }
        body = body.push(kit::card(
            theme,
            column![
                form::note_in(
                    t(format!(
                        "{} matches in {}",
                        mutual.found.len(),
                        scanned.join(", ")
                    )),
                    theme.secondary,
                ),
                row(badges).spacing(8).wrap(),
            ]
            .spacing(10),
        ));
    }
    let tab = Tab::ALL
        .iter()
        .position(|each| *each == mutual.tab)
        .unwrap_or(0);
    body = body.push(kit::tabs(
        theme,
        Tab::ALL.iter().map(|tab| tab.name().to_owned()).collect(),
        tab,
        |index| message(Event::Tab(index)),
    ));
    body = body.push(match mutual.tab {
        Tab::Matches => matches(mutual, cx),
        Tab::Runs => runs(mutual, cx),
        Tab::Cache => cache(mutual, cx),
    });
    kit::panel(theme, body)
}

/// The live matches, a card each, or what to do for some.
fn matches<'a>(mutual: &'a Mutual, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    if mutual.found.is_empty() {
        return kit::empty(
            cx.look,
            Icon::Search,
            if mutual.scanned.is_some() {
                tr("No one shares more with you here yet")
            } else {
                tr("Run a scan to populate live matches")
            },
            tr(
                "Matches appear here once Refresh from cache finds members with a mutual friend or another server in common.",
            ),
        );
    }
    let mut list = column![].spacing(10);
    for found in mutual.found.iter().take(SHOWN) {
        list = list.push(match_card(found, cx));
    }
    if mutual.found.len() > SHOWN {
        list = list.push(form::note(
            theme,
            t(format!("{} more not shown.", mutual.found.len() - SHOWN)),
        ));
    }
    list.into()
}

/// A match: avatar and name (a click opens their profile),
/// the badges, the servers in common and the mutual friends, and Load
/// profile.
fn match_card<'a>(found: &'a Match, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let load = message(Event::LoadProfile(found.guild.clone(), found.id.clone()));
    let mut badges = vec![match &found.friends {
        Some(friends) => kit::badge(theme, t(format!("{} mutual", friends.len())), Tone::Plain),
        None => kit::badge(theme, tr("Profile not loaded"), Tone::Warn),
    }];
    if found.friend {
        badges.push(kit::badge(theme, tr("Already your friend"), Tone::Quiet));
    }
    if found.bot {
        badges.push(kit::badge(theme, tr("Bot"), Tone::Quiet));
    }
    let friends = match &found.friends {
        Some(friends) if !friends.is_empty() => t(format!("Mutuals: {}", friends.join(", "))),
        Some(_) => tr("No mutual friends").to_owned(),
        None => tr("Mutual friends unknown until their profile is opened").to_owned(),
    };
    let identity = kit::clickable(
        theme,
        &found.name,
        row![
            cx.avatar(found.avatar.as_deref(), &found.name, 40.0, 20.0, 1.0),
            column![
                elide(found.name.as_str())
                    .size(15)
                    .font(BOLD)
                    .color(theme.text),
                text(found.id.as_str()).size(12).color(theme.muted),
            ]
            .spacing(2),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        load.clone(),
    );
    kit::card(
        theme,
        column![
            row![
                iced::widget::container(identity).width(Length::Fill),
                row(badges).spacing(6),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(t(format!(
                "Servers in common: {}",
                found.servers.join(", ")
            )))
            .size(13)
            .color(theme.secondary),
            row![
                text(friends)
                    .size(13)
                    .color(theme.muted)
                    .width(Length::Fill),
                action(
                    theme,
                    if found.friends.is_some() {
                        tr("Open profile")
                    } else {
                        tr("Load profile")
                    },
                    Kind::Plain,
                    Some(load),
                )
                .small(),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(8),
    )
}

/// The run history, searched, the newest first.
fn runs<'a>(mutual: &'a Mutual, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    let found = mutual.runs_found();
    let mut list = column![
        row![
            text(tr("Saved on this computer, for this account."))
                .size(13)
                .color(theme.muted)
                .width(Length::Fill),
            kit::chip(theme, t(format!("{} runs", mutual.runs.len())), false),
        ]
        .align_y(Alignment::Center),
        kit::search(
            cx.look,
            RUNS_FIELD,
            tr("Search history by server"),
            &mutual.runs_query,
            |query| message(Event::RunsQuery(query)),
        ),
    ]
    .spacing(10);
    let on = cx.layout.prefs.mutual_scanner.unwrap_or(false);
    if mutual.runs.is_empty() && !on {
        list = list.push(kit::off(cx.look, Icon::History));
    } else if found.is_empty() {
        list = list.push(kit::empty(
            cx.look,
            Icon::History,
            if mutual.runs.is_empty() {
                tr("No runs yet.")
            } else {
                tr("No saved runs match this filter")
            },
            tr("Each Refresh from cache is kept here."),
        ));
    }
    for run in found {
        list = list.push(kit::card(
            theme,
            row![
                column![
                    text(when(run.at, twelve_hour))
                        .size(14)
                        .font(BOLD)
                        .color(theme.text),
                    elide(run.servers.join(", ")).size(13).color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                kit::badge(theme, t(format!("{} matches", run.matches)), Tone::Plain),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
    }
    list.into()
}

/// The profile cache: what each profile opened, or kept from before,
/// said, the newest first.
fn cache<'a>(mutual: &'a Mutual, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    let mut list = column![
        row![
            text(tr(
                "The mutuals each profile opened, or kept from before, said."
            ))
            .size(13)
            .color(theme.muted)
            .width(Length::Fill),
            kit::chip(theme, t(format!("{} cached", mutual.profiles)), false),
        ]
        .align_y(Alignment::Center),
        kit::search(
            cx.look,
            CACHE_FIELD,
            tr("Search by name or id"),
            &mutual.cache_query,
            |query| message(Event::CacheQuery(query)),
        ),
    ]
    .spacing(10);
    if mutual.cache.is_empty() {
        list = list.push(if cx.layout.prefs.mutual_scanner.unwrap_or(false) {
            kit::empty(
                cx.look,
                Icon::User,
                tr("No profiles yet"),
                tr("Open a profile, or press Load profile on a match: what it says shows here."),
            )
        } else {
            kit::off(cx.look, Icon::User)
        });
    }
    for cached in &mutual.cache {
        list = list.push(kit::card(
            theme,
            row![
                cx.avatar(cached.avatar.as_deref(), &cached.name, 32.0, 16.0, 1.0),
                column![
                    elide(cached.name.as_str())
                        .size(14)
                        .font(BOLD)
                        .color(theme.text),
                    text(t(format!(
                        "{} servers · {} mutual friends",
                        cached.servers, cached.friends
                    )))
                    .size(12)
                    .color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                kit::chip(theme, when(cached.at, twelve_hour), false),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
    }
    list.into()
}
