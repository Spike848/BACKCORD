//! DevTools, as Discord's staff panel, in BACKCORD's own style: F12 or
//! Ctrl+Shift+I docks it at the window's right. Events (BACKCORD's own,
//! where they came from and what they carried), Dispatcher (what the
//! gateways said and were told), Network (the HTTP requests and the
//! websockets), Stores (what the app holds now) and, when Discord assigned
//! any, Experiments. Everything comes from
//! [`backcord_core::backcord_discord::devtools`], in memory only: nothing
//! is sent anywhere or written down, and secrets were hidden as it was
//! kept. Stores' memory table (`memory_table.rs`), which names nobody, goes
//! to the log too with its debug lines on.

use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

use backcord_core::backcord_discord::devtools::{self as kept, Kind, List, Source};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    keyboard::{self, key},
    widget::{column, container, mouse_area, row, scrollable, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind as Button},
    fonts::BOLD,
    pictures::Icon,
    style::rounded,
};

/// The panel, for the tests to find.
pub const PANEL: &str = "devtools-panel";
/// Its search field.
const SEARCH: &str = "devtools-search";
/// Its width, where the window has room.
pub const WIDTH: f32 = 660.0;
/// The most rows a list shows: the newest.
const ROWS: usize = 300;

/// The panel's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Events,
    Dispatcher,
    Network,
    Stores,
    Experiments,
    /// Phoenix's type scale and BACKCORD's drawings, each shown.
    Playground,
}

/// What the panel shows: open or not, its tab, what's searched, the Events
/// tab's chips (events, impressions, network), the row opened, and the
/// Stores' sections folded.
#[derive(Debug, Default)]
pub struct DevTools {
    pub open: bool,
    pub tab: Tab,
    pub search: String,
    pub chips: [bool; 3],
    pub expanded: Option<u64>,
    pub folded: HashSet<&'static str>,
    /// Where the memory is, under Performance.
    pub memory: crate::memory_table::Table,
}

#[derive(Clone, Debug)]
pub enum Event {
    Toggle,
    Close,
    Tab(Tab),
    Search(String),
    Chip(usize),
    Expand(u64),
    Fold(&'static str),
    Clear,
    Pause,
    Tick,
    Memory(crate::memory_table::Event),
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let tools = &mut app.devtools;
    match event {
        Event::Toggle => {
            tools.open = !tools.open;
            if tools.chips == [false; 3] {
                tools.chips = [true; 3];
            }
            kept::set_open(tools.open);
            if tools.open {
                kept::event(Kind::Impression, "devtools_opened", "DevTools", &[]);
            }
        }
        Event::Close => {
            tools.open = false;
            kept::set_open(false);
        }
        Event::Tab(tab) => {
            tools.tab = tab;
            tools.expanded = None;
        }
        Event::Search(search) => tools.search = search,
        Event::Chip(chip) => {
            if let Some(on) = tools.chips.get_mut(chip) {
                *on = !*on;
            }
        }
        Event::Expand(id) => {
            tools.expanded = (tools.expanded != Some(id)).then_some(id);
        }
        Event::Fold(section) => {
            if !tools.folded.remove(section) {
                tools.folded.insert(section);
            }
        }
        Event::Clear => match tools.tab {
            Tab::Events => kept::clear(List::Events),
            Tab::Dispatcher => kept::clear(List::Messages),
            Tab::Network => kept::clear(List::Requests),
            Tab::Stores | Tab::Experiments | Tab::Playground => {}
        },
        Event::Pause => kept::set_paused(!kept::is_paused()),
        // Draws again with what came since.
        Event::Tick => {}
        Event::Memory(event) => return crate::memory_table::update(app, event),
    }
    crate::memory_table::follow(app, std::time::Instant::now())
}

/// Whether a key pressed toggles the panel: F12, or Ctrl+Shift+I.
pub fn toggles(
    key: &keyboard::Key,
    physical: key::Physical,
    modifiers: keyboard::Modifiers,
) -> bool {
    let inspect = modifiers.control()
        && modifiers.shift()
        && !modifiers.alt()
        && (matches!(key.as_ref(), keyboard::Key::Character("i" | "I"))
            || physical == key::Physical::Code(key::Code::KeyI));
    *key == keyboard::Key::Named(key::Named::F12) || inspect
}

/// Whether `now`, what's kept counted by its changes, is another number than
/// `seen`, which it becomes.
pub(crate) fn is_new(seen: &AtomicU64, now: u64) -> bool {
    seen.swap(now, Ordering::Relaxed) != now
}

/// The panel's clock ticked: something was kept since it last did.
fn news() -> bool {
    static SEEN: AtomicU64 = AtomicU64::new(0);
    is_new(&SEEN, kept::changes())
}

/// F12 and Ctrl+Shift+I toggle the panel wherever the keys are; while it's
/// open and the window shows, it looks twice a second whether there's
/// something new, and only then the window is drawn again. Stores has live
/// figures, which are drawn at each look.
pub fn subscription(app: &App) -> Subscription<Message> {
    let keys = iced::event::listen_with(|event, _, _| match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            repeat: false,
            ..
        }) if toggles(&key, physical_key, modifiers) => Some(Message::DevTools(Event::Toggle)),
        _ => None,
    });
    if app.devtools.open && app.window_shows() {
        let looks = iced::time::every(std::time::Duration::from_millis(500));
        let ticks = if app.devtools.tab == Tab::Stores {
            looks.map(|_| Message::DevTools(Event::Tick))
        } else {
            looks.filter_map(|_| news().then_some(Message::DevTools(Event::Tick)))
        };
        Subscription::batch([keys, ticks])
    } else {
        keys
    }
}

/// The window shows again: the memory's table is worked out anew, as the one
/// of before may be old.
pub fn seen_again(app: &mut App) -> Option<Message> {
    app.devtools.open.then(|| {
        app.devtools.memory = crate::memory_table::Table::default();
        Message::DevTools(Event::Tick)
    })
}

/// When something was kept, as a clock reads it.
fn clock(at: std::time::SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(at)
        .format("%H:%M:%S%.3f")
        .to_string()
}

/// A count of bytes, short.
fn size(bytes: u64) -> String {
    backcord_core::call_details::bytes(bytes)
}

/// Whether `words` holds what's searched, whatever the case.
fn found(search: &str, words: &[&str]) -> bool {
    let search = search.trim().to_lowercase();
    search.is_empty()
        || words
            .iter()
            .any(|word| word.to_lowercase().contains(&search))
}

/// A table's cell, `portion` of its row, its words wrapped inside.
fn cell<'a>(words: String, portion: u16, ink: iced::Color, bold: bool) -> Element<'a, Message> {
    let mut words = text(words)
        .size(12)
        .color(ink)
        .wrapping(text::Wrapping::WordOrGlyph);
    if bold {
        words = words.font(BOLD);
    }
    container(words).width(Length::FillPortion(portion)).into()
}

/// A table's row of cells.
fn cells<'a>(
    cells: Vec<(String, u16)>,
    ink: iced::Color,
    bold: bool,
) -> iced::widget::Row<'a, Message> {
    cells
        .into_iter()
        .fold(row![].spacing(6), |line, (words, portion)| {
            line.push(cell(words, portion, ink, bold))
        })
}

/// A row that opens to show `detail` when it's the one opened.
fn entry<'a>(
    app: &'a App,
    id: u64,
    line: iced::widget::Row<'a, Message>,
    detail: impl FnOnce() -> String,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let open = app.devtools.expanded == Some(id);
    let mut shown = column![
        mouse_area(container(line).padding([3, 4]).width(Length::Fill))
            .interaction(iced::mouse::Interaction::Pointer)
            .on_press(Message::DevTools(Event::Expand(id)))
            .by_keys(backcord_iced_kit::i18n::tr("Details"), theme.text)
    ];
    if open {
        let sunken = theme.sunken;
        shown = shown.push(
            container(
                text(detail())
                    .size(12)
                    .color(theme.secondary)
                    .width(Length::Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
            )
            .width(Length::Fill)
            .padding(8)
            .style(move |_| rounded(sunken, 6)),
        );
    }
    shown.into()
}

/// A list's heads over its rows, the newest last, and a word when only the
/// newest show, or none do.
fn listing<'a>(
    app: &'a App,
    heads: Vec<(String, u16)>,
    rows: Vec<Element<'a, Message>>,
    total: usize,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let mut list = column![cells(heads, theme.secondary, true)].spacing(2);
    if rows.is_empty() {
        list = list.push(
            text(backcord_iced_kit::i18n::tr("Nothing yet."))
                .size(14)
                .color(theme.muted),
        );
    }
    if total > rows.len() {
        list = list.push(
            text(backcord_iced_kit::i18n::t(format!(
                "The newest {} of {total}",
                rows.len()
            )))
            .size(12)
            .color(theme.muted)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    list.extend(rows).into()
}

/// The newest `ROWS` of `items`, and how many there were.
fn newest<T>(items: Vec<T>) -> (Vec<T>, usize) {
    let total = items.len();
    let skip = total.saturating_sub(ROWS);
    (items.into_iter().skip(skip).collect(), total)
}

fn events_page(app: &App) -> Element<'_, Message> {
    let tools = &app.devtools;
    let (shown, total) = kept::newest_events(ROWS, |event| {
        let chip = match event.kind {
            Kind::Event => 0,
            Kind::Impression => 1,
            Kind::Network => 2,
        };
        tools.chips[chip] && found(&tools.search, &[event.name, &event.location])
    });
    let theme = &app.theme;
    let rows = shown
        .into_iter()
        .map(|event| {
            let line = cells(
                vec![
                    (event.name.to_owned(), 5),
                    (event.location.clone(), 3),
                    (clock(event.at), 2),
                ],
                theme.text,
                false,
            );
            entry(app, event.id, line, move || {
                if event.properties.is_empty() {
                    return backcord_iced_kit::i18n::tr("No properties.").to_owned();
                }
                event
                    .properties
                    .iter()
                    .map(|(key, value)| format!("{key}: {value}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        })
        .collect();
    listing(
        app,
        vec![
            (backcord_iced_kit::i18n::tr("Event").to_owned(), 5),
            (backcord_iced_kit::i18n::tr("Location").to_owned(), 3),
            (backcord_iced_kit::i18n::tr("Time").to_owned(), 2),
        ],
        rows,
        total,
    )
}

/// Which way a gateway message went, and which gateway.
fn source(source: Source) -> &'static str {
    match source {
        Source::Gateway => "↓ gateway",
        Source::GatewayOut => "↑ gateway",
        Source::VoiceIn => "↓ voice",
        Source::VoiceOut => "↑ voice",
    }
}

fn dispatcher_page(app: &App) -> Element<'_, Message> {
    let tools = &app.devtools;
    let (shown, total) =
        kept::newest_messages(ROWS, |message| found(&tools.search, &[&message.name]));
    let theme = &app.theme;
    let rows = shown
        .into_iter()
        .map(|message| {
            let number = match (message.seq, message.op) {
                (Some(seq), Some(op)) => format!("#{seq} · op {op}"),
                (None, Some(op)) => format!("op {op}"),
                (Some(seq), None) => format!("#{seq}"),
                (None, None) => String::new(),
            };
            let line = cells(
                vec![
                    (message.name.clone(), 5),
                    (source(message.source).to_owned(), 2),
                    (number, 2),
                    (size(message.bytes as u64), 2),
                    (clock(message.at), 3),
                ],
                theme.text,
                false,
            );
            entry(app, message.id, line, move || {
                message.payload.as_deref().map_or_else(
                    || {
                        backcord_iced_kit::i18n::tr(
                            "No payload: it came while DevTools was closed, or it's binary (DAVE's keys are never kept).",
                        )
                        .to_owned()
                    },
                    str::to_owned,
                )
            })
        })
        .collect();
    listing(
        app,
        vec![
            (backcord_iced_kit::i18n::tr("Event").to_owned(), 5),
            (backcord_iced_kit::i18n::tr("Way").to_owned(), 2),
            (backcord_iced_kit::i18n::tr("Seq · op").to_owned(), 2),
            (backcord_iced_kit::i18n::tr("Size").to_owned(), 2),
            (backcord_iced_kit::i18n::tr("Time").to_owned(), 3),
        ],
        rows,
        total,
    )
}

/// A request's details: its headers and bodies, as kept.
fn request_detail(request: &kept::Request) -> String {
    let mut lines = vec![format!(
        "{} https://{}{}",
        request.method, request.host, request.path
    )];
    if let Some(error) = &request.error {
        lines.push(format!("{} {error}", backcord_iced_kit::i18n::tr("Error:")));
    }
    if let (Some(bucket), Some(remaining)) = (&request.bucket, &request.remaining) {
        lines.push(backcord_iced_kit::i18n::t(format!(
            "Rate limit bucket {bucket}: {remaining} left"
        )));
    }
    for (title, headers) in [
        ("Request headers", &request.request_headers),
        ("Response headers", &request.response_headers),
    ] {
        if !headers.is_empty() {
            lines.push(String::new());
            lines.push(backcord_iced_kit::i18n::tr(title).to_owned());
            lines.extend(
                headers
                    .iter()
                    .map(|(name, value)| format!("  {name}: {value}")),
            );
        }
    }
    for (title, body) in [
        ("Request body", &request.request_body),
        ("Response body", &request.response_body),
    ] {
        if let Some(body) = body {
            lines.push(String::new());
            lines.push(backcord_iced_kit::i18n::tr(title).to_owned());
            lines.push(body.to_string());
        }
    }
    lines.join("\n")
}

fn network_page(app: &App) -> Element<'_, Message> {
    let tools = &app.devtools;
    let (shown, total) = kept::newest_requests(ROWS, |request| {
        found(
            &tools.search,
            &[&request.path, &request.method, &request.host],
        )
    });
    let theme = &app.theme;
    let rows = shown
        .into_iter()
        .map(|request| {
            let status = match (request.status, &request.error) {
                (Some(status), _) => status.to_string(),
                (None, Some(_)) => backcord_iced_kit::i18n::tr("failed").to_owned(),
                (None, None) => "…".to_owned(),
            };
            let limit = match &request.remaining {
                Some(remaining) => backcord_iced_kit::i18n::t(format!("{remaining} left")),
                None => String::new(),
            };
            let line = cells(
                vec![
                    (request.method.clone(), 1),
                    (request.path.clone(), 6),
                    (status, 1),
                    (
                        request
                            .millis
                            .map_or_else(String::new, |ms| format!("{ms} ms")),
                        2,
                    ),
                    (request.bytes.map_or_else(String::new, size), 2),
                    (limit, 2),
                ],
                theme.text,
                false,
            );
            entry(app, request.id, line, move || request_detail(&request))
        })
        .collect();
    listing(
        app,
        vec![
            (backcord_iced_kit::i18n::tr("Method").to_owned(), 1),
            (backcord_iced_kit::i18n::tr("Route").to_owned(), 6),
            (backcord_iced_kit::i18n::tr("Status").to_owned(), 1),
            (backcord_iced_kit::i18n::tr("Time##taken").to_owned(), 2),
            (backcord_iced_kit::i18n::tr("Size").to_owned(), 2),
            (backcord_iced_kit::i18n::tr("Rate limit").to_owned(), 2),
        ],
        rows,
        total,
    )
}

/// What the app holds now, in sections of labels and values.
pub fn stores(app: &App) -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    let state = app.client.state();
    let yes = |on: bool| if on { "Yes" } else { "No" }.to_owned();
    let direct = state.rooms.iter().filter(|room| room.direct).count();
    let unread = state.rooms.iter().filter(|room| room.unread > 0).count();
    let channels: usize = state
        .servers
        .iter()
        .map(|server| server.channels.len())
        .sum();
    let voice = &state.voice;
    let mut sections = vec![
        (
            "Session",
            vec![
                (
                    "Account:",
                    state
                        .account_username
                        .clone()
                        .unwrap_or_else(|| "–".to_owned()),
                ),
                ("Connected to Discord:", yes(state.discord_online)),
                ("Preview:", yes(state.preview)),
            ],
        ),
        (
            "Guilds and channels",
            vec![
                ("Servers:", state.servers.len().to_string()),
                ("Server channels:", channels.to_string()),
                ("Conversations:", state.rooms.len().to_string()),
                ("Direct messages:", direct.to_string()),
                ("Unread conversations:", unread.to_string()),
                (
                    "Open conversation:",
                    state.selected.clone().unwrap_or_else(|| "–".to_owned()),
                ),
                ("Messages in it:", state.messages.len().to_string()),
                (
                    "Members in it:",
                    match &state.members {
                        Some(Ok(members)) => members.len().to_string(),
                        _ => "–".to_owned(),
                    },
                ),
                (
                    "Typing now:",
                    state
                        .typing
                        .values()
                        .map(Vec::len)
                        .sum::<usize>()
                        .to_string(),
                ),
            ],
        ),
        (
            "People",
            vec![
                ("Friends:", state.friends.len().to_string()),
                ("Friend requests:", state.friend_requests.len().to_string()),
                ("Blocked:", state.discord_blocked.len().to_string()),
                ("Pictures held:", state.pictures.len().to_string()),
            ],
        ),
        (
            "Call",
            vec![
                ("Phase:", format!("{:?}", voice.phase)),
                (
                    "Call:",
                    if voice.name.is_empty() {
                        "–".to_owned()
                    } else {
                        voice.name.clone()
                    },
                ),
                ("People in it:", voice.participants.len().to_string()),
                ("Muted:", yes(voice.muted)),
                ("Deafened:", yes(voice.deafened)),
                ("End-to-end encrypted:", yes(voice.end_to_end)),
                ("Streams watched:", voice.watching.len().to_string()),
            ],
        ),
        (
            "Settings",
            vec![
                ("Sync read states:", yes(state.sync_discord_reads)),
                ("Ping on reply:", yes(state.reply_ping)),
                ("Strip tracking from links:", yes(state.strip_tracking)),
                ("Show hidden channels:", yes(state.show_hidden_channels)),
                ("Hide blocked:", yes(state.hide_blocked)),
                ("Anti-disconnect:", yes(state.anti_disconnect)),
                ("Auto unmute:", yes(state.auto_unmute)),
            ],
        ),
    ];
    let [events, messages, requests] = kept::counts();
    let mut kept_lines = vec![
        ("Events:", events.to_string()),
        ("Gateway messages:", messages.to_string()),
        ("Requests:", requests.to_string()),
        ("Payloads held:", size(kept::held() as u64)),
    ];
    // The working set: one call to Windows. Where that reading isn't to be had,
    // the longer way to the same figure.
    let memory = backcord_core::memory_ceiling::read().map(|reading| reading.now);
    if let Some(memory) = memory.or_else(kept::memory) {
        kept_lines.push(("Memory in use:", size(memory)));
    }
    sections.push(("DevTools and memory", kept_lines));
    // How long the window's work took over its last two busy seconds.
    let mut performance = crate::perf::last();
    if performance.is_empty() {
        performance.push(("Measured:", "not yet".to_owned()));
    }
    sections.insert(0, ("Performance", performance));
    sections
}

/// A section's heading, which folds it.
fn heading<'a>(app: &App, title: &'static str) -> Element<'a, Message> {
    let theme = &app.theme;
    let folded = app.devtools.folded.contains(title);
    let head = row![
        text(if folded { "▸" } else { "▾" })
            .size(14)
            .color(theme.muted),
        text(backcord_iced_kit::i18n::tr(title))
            .size(14)
            .font(BOLD)
            .color(theme.text)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph),
    ]
    .spacing(6);
    mouse_area(head)
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(Message::DevTools(Event::Fold(title)))
        .by_keys(backcord_iced_kit::i18n::tr(title), theme.text)
}

/// The memory table's title.
const MEMORY: &str = "Where the memory is";

/// What a row of the memory table is called; the renderer's labels are among
/// them, and stay as they are.
fn memory_name(row: &backcord_core::held::Row) -> String {
    backcord_iced_kit::i18n::t(row.name.to_string())
}

/// Where the memory is ([`crate::memory_table`]): its heading and rows, those
/// whose bytes are in another row too in the muted ink.
fn memory_page(app: &App) -> Vec<Element<'_, Message>> {
    let theme = &app.theme;
    let tools = &app.devtools;
    let tr = backcord_iced_kit::i18n::tr;
    let whole = found(&tools.search, &[MEMORY, tr(MEMORY)]);
    let rows: Vec<_> = tools
        .memory
        .rows
        .iter()
        .filter(|row| {
            whole
                || found(
                    &tools.search,
                    &[row.area, tr(row.area), &row.name, &memory_name(row)],
                )
        })
        .collect();
    if rows.is_empty() {
        return Vec::new();
    }
    let mut page = vec![heading(app, MEMORY)];
    if tools.folded.contains(MEMORY) {
        return page;
    }
    page.extend(memory_lines(theme, rows.into_iter()));
    page
}

/// The memory table's `rows` under their heads, and what to know of the
/// sizes.
pub(crate) fn memory_lines<'a, 'r>(
    theme: &crate::theme::Theme,
    rows: impl Iterator<Item = &'r backcord_core::held::Row>,
) -> Vec<Element<'a, Message>> {
    let tr = backcord_iced_kit::i18n::tr;
    let line = |words: [String; 4], ink: iced::Color, bold: bool| -> Element<'a, Message> {
        let [area, name, bytes, count] = words;
        cells(
            vec![(area, 3), (name, 6), (bytes, 2), (count, 2)],
            ink,
            bold,
        )
        .padding(iced::Padding::ZERO.left(16))
        .into()
    };
    let mut page = vec![line(
        ["Part", "What", "Size", "How many"].map(|head| tr(head).to_owned()),
        theme.text,
        true,
    )];
    for row in rows {
        let words = [
            tr(row.area).to_owned(),
            memory_name(row),
            row.bytes.map_or_else(|| "–".to_owned(), size),
            row.count.map(|count| count.to_string()).unwrap_or_default(),
        ];
        let ink = if row.part { theme.muted } else { theme.text };
        page.push(line(words, ink, false));
    }
    page.push(
        text(tr(
            "Sizes are near ones. Those in grey are in another row too, or aren't in the heap.",
        ))
        .size(12)
        .color(theme.muted)
        .width(Length::Fill)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into(),
    );
    page
}

fn stores_page(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let tools = &app.devtools;
    let mut page = column![].spacing(6);
    for (place, (title, lines)) in stores(app).into_iter().enumerate() {
        // Right under the first, Performance.
        if place == 1 {
            page = page.extend(memory_page(app));
        }
        let whole = found(&tools.search, &[title, backcord_iced_kit::i18n::tr(title)]);
        let lines: Vec<_> = lines
            .into_iter()
            .filter(|(label, _)| {
                whole || found(&tools.search, &[label, backcord_iced_kit::i18n::tr(label)])
            })
            .collect();
        if lines.is_empty() {
            continue;
        }
        page = page.push(heading(app, title));
        if tools.folded.contains(title) {
            continue;
        }
        for (label, value) in lines {
            page = page.push(
                cells(
                    vec![
                        (backcord_iced_kit::i18n::tr(label).to_owned(), 2),
                        (backcord_iced_kit::i18n::t(value), 3),
                    ],
                    theme.text,
                    false,
                )
                .padding(iced::Padding::ZERO.left(16)),
            );
        }
    }
    page.into()
}

fn experiments_page(app: &App) -> Element<'_, Message> {
    let tools = &app.devtools;
    let theme = &app.theme;
    let (experiments, guild) = kept::experiments();
    let shown: Vec<_> = experiments
        .into_iter()
        .filter(|experiment| found(&tools.search, &[&experiment.hash.to_string()]))
        .collect();
    let (shown, total) = newest(shown);
    let rows = shown
        .into_iter()
        .map(|experiment| {
            cells(
                vec![
                    (experiment.hash.to_string(), 4),
                    (experiment.bucket.to_string(), 2),
                    (experiment.revision.to_string(), 2),
                    (experiment.population.to_string(), 2),
                    (
                        if experiment.overridden {
                            backcord_iced_kit::i18n::tr("Yes")
                        } else {
                            ""
                        }
                        .to_owned(),
                        2,
                    ),
                ],
                theme.text,
                false,
            )
            .into()
        })
        .collect();
    column![
        text(backcord_iced_kit::i18n::t(format!(
            "Assigned in READY; {guild} server experiments came as well. Discord names them only by their hash."
        )))
        .size(12)
        .color(theme.muted)
        .width(Length::Fill)
        .wrapping(text::Wrapping::WordOrGlyph),
        listing(
            app,
            vec![
                (backcord_iced_kit::i18n::tr("Hash").to_owned(), 4),
                (backcord_iced_kit::i18n::tr("Bucket").to_owned(), 2),
                (backcord_iced_kit::i18n::tr("Revision").to_owned(), 2),
                (backcord_iced_kit::i18n::tr("Population").to_owned(), 2),
                (backcord_iced_kit::i18n::tr("Override").to_owned(), 2),
            ],
            rows,
            total,
        ),
    ]
    .spacing(8)
    .into()
}

/// The attachment pages drawn for BACKCORD, by name.
const PAGES: [(Icon, &str); 9] = [
    (Icon::FileDocument, "file-type-document"),
    (Icon::FileSpreadsheet, "file-type-spreadsheet"),
    (Icon::FilePdf, "file-type-pdf"),
    (Icon::FileImage, "file-type-image"),
    (Icon::FileVideo, "file-type-video"),
    (Icon::FileAudio, "file-type-audio"),
    (Icon::FileCode, "file-type-code"),
    (Icon::FileArchive, "file-type-archive"),
    (Icon::FileUnknown, "file-type-unknown"),
];

/// Phoenix's type scale, each style set in itself with its numbers, and
/// the drawings BACKCORD took from Phoenix's playground.
fn playground_page(app: &App) -> Element<'_, Message> {
    use backcord_iced_kit::typography::{Face, Type};
    let tools = &app.devtools;
    let theme = &app.theme;
    let ctx = app.ctx();
    let section = |title: &'static str| {
        text(backcord_iced_kit::i18n::tr(title))
            .size(14)
            .font(BOLD)
            .color(theme.secondary)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    };
    let mut page = column![section("Type scale")].spacing(8);
    for style in Type::ALL {
        if !found(&tools.search, &[style.name()]) {
            continue;
        }
        let spec = style.spec();
        let face = match spec.face {
            Face::Sans => "",
            Face::Display => " · display",
            Face::Mono => " · mono",
        };
        let numbers = format!("{}/{} · {}{face}", spec.size, spec.line_height, spec.weight);
        page = page.push(
            row![
                style
                    .text(text(style.name()))
                    .color(theme.text)
                    .width(Length::FillPortion(3))
                    .wrapping(text::Wrapping::WordOrGlyph),
                text(numbers)
                    .size(12)
                    .color(theme.muted)
                    .width(Length::FillPortion(1))
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    page = page.push(section("Attachment pages"));
    for (icon, name) in PAGES {
        if !found(&tools.search, &[name]) {
            continue;
        }
        page = page.push(
            row![
                ctx.look.drawn(icon, 30),
                text(name)
                    .size(12)
                    .color(theme.text)
                    .width(Length::Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    page.into()
}

/// The panel, docked at the window's right, while it's open.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let tools = &app.devtools;
    if !tools.open {
        return None;
    }
    let ctx = app.ctx();
    let theme = &app.theme;
    let experiments = kept::assigned();
    let tab = |label: &'static str, tab: Tab| {
        let chosen = tools.tab == tab;
        controls::tab(
            controls::Tab {
                label: backcord_iced_kit::i18n::tr(label),
                chosen,
                ink: theme.text,
                rest: theme.muted,
                bar: theme.accent,
                height: 26.0,
                rest_font: BOLD,
            },
            Message::DevTools(Event::Tab(tab)),
        )
    };
    let mut tabs = row![
        tab("Events", Tab::Events),
        tab("Dispatcher", Tab::Dispatcher),
        tab("Network", Tab::Network),
        tab("Stores", Tab::Stores),
        tab("Playground", Tab::Playground),
    ]
    .spacing(16);
    if experiments {
        tabs = tabs.push(tab("Experiments", Tab::Experiments));
    }
    let shown = match tools.tab {
        Tab::Experiments if !experiments => Tab::Events,
        tab => tab,
    };
    let username = app
        .client
        .state()
        .account_username
        .as_deref()
        .map(|name| format!("@{name}"))
        .unwrap_or_default();
    let header = row![
        ctx.look.glyph(Icon::Settings, 18, theme.text),
        text(backcord_iced_kit::i18n::tr("DevTools"))
            .size(16)
            .font(BOLD)
            .color(theme.text),
        text(username)
            .size(14)
            .color(theme.muted)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph),
        controls::action(
            theme,
            backcord_iced_kit::i18n::tr("Close"),
            Button::Ghost,
            Some(Message::DevTools(Event::Close)),
        )
        .small()
        .icon(ctx.look.icon(Icon::X, 14, crate::theme::rgb(theme.text))),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    // The tools over a list: clear, the chips, pause, the search.
    let mut tools_row = row![].spacing(6).align_y(Alignment::Center);
    if matches!(shown, Tab::Events | Tab::Dispatcher | Tab::Network) {
        tools_row = tools_row.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Clear"),
                Button::Plain,
                Some(Message::DevTools(Event::Clear)),
            )
            .small()
            .icon(
                ctx.look
                    .icon(Icon::Trash, 14, crate::theme::rgb(theme.text)),
            )
            .exact(),
        );
    }
    if shown == Tab::Events {
        for (index, label) in ["Events", "Impressions", "Network"].into_iter().enumerate() {
            let on = tools.chips[index];
            tools_row = tools_row.push(
                controls::action(
                    theme,
                    backcord_iced_kit::i18n::tr(label),
                    if on { Button::Primary } else { Button::Plain },
                    Some(Message::DevTools(Event::Chip(index))),
                )
                .small(),
            );
        }
    }
    if shown == Tab::Dispatcher {
        let paused = kept::is_paused();
        tools_row = tools_row.push(
            controls::action(
                theme,
                if paused {
                    backcord_iced_kit::i18n::tr("Resume")
                } else {
                    backcord_iced_kit::i18n::tr("Pause")
                },
                if paused {
                    Button::Primary
                } else {
                    Button::Plain
                },
                Some(Message::DevTools(Event::Pause)),
            )
            .small(),
        );
    }
    let placeholder = match shown {
        Tab::Events | Tab::Dispatcher => "Search by event name",
        Tab::Network => "Search by route",
        Tab::Stores => "Search the stores",
        Tab::Experiments => "Search by hash",
        Tab::Playground => "Search by style or drawing",
    };
    let search = controls::field(
        theme,
        iced::widget::Id::new(SEARCH),
        backcord_iced_kit::i18n::tr(placeholder),
        &tools.search,
        false,
        true,
    )
    .size(14)
    .padding([5, 8])
    .width(Length::Fill)
    .on_input(|search| Message::DevTools(Event::Search(search)));
    let page = match shown {
        Tab::Events => events_page(app),
        Tab::Dispatcher => dispatcher_page(app),
        Tab::Network => network_page(app),
        Tab::Stores => stores_page(app),
        Tab::Experiments => experiments_page(app),
        Tab::Playground => playground_page(app),
    };
    // The newest at the foot, followed as it comes unless scrolled up.
    let mut body = scrollable(container(page).padding(iced::Padding::ZERO.right(12)))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(scrollable::Direction::Vertical(crate::widgets::no_bar()));
    if !matches!(shown, Tab::Stores | Tab::Playground) {
        body = body.anchor_bottom();
    }
    let note = text(backcord_iced_kit::i18n::tr(
        "Kept in memory only, never sent or saved; secrets are hidden.",
    ))
    .size(12)
    .color(theme.muted)
    .width(Length::Fill)
    .wrapping(text::Wrapping::WordOrGlyph);
    let panel = column![
        header,
        tabs.wrap().vertical_spacing(4),
        tools_row.wrap().vertical_spacing(4),
        search,
        body,
        note,
    ]
    .spacing(10)
    .padding(14);
    let (ground, edge) = (theme.raised, theme.edge);
    Some(
        container(
            container(panel)
                .id(PANEL)
                .width(Length::Fill)
                .max_width(WIDTH)
                .height(Length::Fill)
                .clip(true)
                .style(move |_| crate::style::panel(ground, edge, 8.0)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .padding([40, 16])
        .into(),
    )
}
