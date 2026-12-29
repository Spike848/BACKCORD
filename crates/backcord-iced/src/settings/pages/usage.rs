//! The end of Settings' Performance: what the start spent its time on
//! (`backcord_discord::startup`), what each thing that moves costs the
//! processor, Memory, what BACKCORD's memory is taken by as a bar for each part,
//! and the times the window stopped answering (`backcord_core::hang_watch`).
//!
//! What moves is counted as it's drawn (`widgets::parts::cost`), only while the
//! page shows, and read by the clock that has the memory worked out.
//!
//! The sizes are DevTools' memory table's (`memory_table.rs`), added up. They're
//! worked out while the page and the window show, and let go of with the page;
//! the files of the hangs are read once, as it opens.

use std::{
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::{
    backcord_discord::startup::{self, Part, Step},
    hang_watch::{self, Hang},
    held::Row,
    slow_frames::{self, Day},
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Color, Element, Length, Rectangle, Task,
    advanced::{Shell, renderer},
    widget::{Space, column, container, text},
    window::{self, RedrawRequest},
};
use iced_wgpu::swap::Shape;

use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    fonts::{BOLD, MEDIUM},
    form,
    settings::{Event as SettingsEvent, Folder, Page, Settings},
    widgets::{
        At, Hooks, Inner, Wrap,
        come::arrivals,
        parts::{
            self, Painted,
            cost::{self, Cost},
        },
    },
};

/// Performance's own part, from when it opens until another page does.
#[derive(Debug, Default)]
pub struct State {
    /// The memory table's rows, none until they were first worked out.
    pub rows: Arc<Vec<Row>>,
    /// When they were last asked for.
    pub asked: Option<Instant>,
    /// What moved while it was last counted, once it was.
    moves: Option<Vec<Moves>>,
    /// It's being counted since the page opened.
    counting: bool,
    /// Memory's Details are open.
    details: bool,
    /// What the start spent its time on, as the page opened.
    start: Vec<Step>,
    /// The times the window stopped answering, once read.
    hangs: Option<Vec<Hang>>,
    /// The last days' slow frames, oldest first, once read.
    pub(super) slow: Vec<Day>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Memory's Details open or close.
    Details,
    /// What the start spent its time on.
    Started(Vec<Step>),
    /// The times the window stopped answering, as read.
    Hangs(Vec<Hang>),
    /// All of them, copied as text.
    Copy,
    /// The last days' slow frames, as read or once deleted.
    Slow(Vec<Day>),
    CopySlow,
    DeleteSlow,
}

pub(super) fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Usage(event))
}

/// As the page opens: the memory is worked out, and the hangs and slow frames
/// that `root` keeps are read.
pub fn open(root: PathBuf) -> Task<Message> {
    let of_slow = root.clone();
    let read = async move {
        tokio::task::spawn_blocking(move || hang_watch::kept(&root))
            .await
            .unwrap_or_default()
    };
    let slow = async move {
        tokio::task::spawn_blocking(move || slow_frames::kept(&of_slow))
            .await
            .unwrap_or_default()
    };
    Task::batch([
        Task::done(crate::memory_table::look_now()),
        Task::done(message(Event::Started(startup::report()))),
        Task::perform(read, |hangs| message(Event::Hangs(hangs))),
        Task::perform(slow, |days| message(Event::Slow(days))),
    ])
}

impl Settings {
    pub(in crate::settings) fn usage_event(&mut self, event: Event, cx: &Cx<'_>) -> Task<Message> {
        match event {
            Event::Details => self.usage.details = !self.usage.details,
            Event::Started(steps) => self.usage.start = steps,
            Event::Hangs(hangs) => self.usage.hangs = Some(hangs),
            Event::Copy => {
                let hangs = self.usage.hangs.as_deref().unwrap_or_default();
                let lines = std::iter::once(cx.build.summary.clone())
                    .chain(hangs.iter().map(Hang::line))
                    .collect::<Vec<_>>();
                return iced::clipboard::write(lines.join("\n"));
            }
            Event::Slow(days) => self.usage.slow = days,
            Event::CopySlow => {
                let mut lines = vec![cx.build.summary.clone()];
                lines.extend(slow_frames::report(&self.usage.slow));
                return iced::clipboard::write(lines.join("\n"));
            }
            Event::DeleteSlow => {
                let root = cx.client.root().to_owned();
                let delete = async move {
                    tokio::task::spawn_blocking(move || {
                        // One that couldn't be deleted still shows.
                        if slow_frames::clear(&root) {
                            Vec::new()
                        } else {
                            slow_frames::kept(&root)
                        }
                    })
                    .await
                    .unwrap_or_default()
                };
                return Task::perform(delete, |days| message(Event::Slow(days)));
            }
        }
        Task::none()
    }
}

// ---------------------------------------------------------------------------
// What moves

/// What each file whose parts of the window move draws, by the end of its
/// path; what gives a name of its own (`swaps`, `perf`) is called that.
const MOVERS: [(&str, &str); 25] = [
    ("backcord-iced/src/typing.rs", "Typing"),
    ("backcord-iced/src/confetti.rs", "Confetti"),
    ("backcord-iced/src/audio_scope.rs", "Audio Scope"),
    ("backcord-iced/src/fun.rs", "Snowfall"),
    ("backcord-iced/src/island.rs", "Dynamic Island"),
    ("backcord-iced/src/notices.rs", "Cards of new messages"),
    ("backcord-iced/src/eye_glow.rs", "The background's glow"),
    ("backcord-iced/src/idle_games.rs", "Idle Games"),
    ("backcord-iced/src/playback.rs", "Playback bars"),
    ("backcord-iced/src/profile/activity.rs", "Playback bars"),
    ("backcord-iced/src/message/upload_bar.rs", "Upload bars"),
    ("backcord-iced/src/message/glow.rs", "Super reactions' glow"),
    ("backcord-iced/src/call/dm.rs", "Ringing calls"),
    ("backcord-iced/src/call/backy.rs", "Backy"),
    (
        "backcord-iced/src/call/popups/device.rs",
        "Microphone's level",
    ),
    ("backcord-iced/src/settings/voice.rs", "Microphone's level"),
    ("backcord-iced/src/settings/view.rs", "The search's light"),
    (
        "backcord-iced/src/settings/pages/usage.rs",
        "This page's bars",
    ),
    ("backcord-iced-kit/src/elide.rs", "Styled names"),
    ("backcord-iced-kit/src/field.rs", "The text cursor"),
    ("backcord-iced-kit/src/tile.rs", "Rings of who speaks"),
    (
        "backcord-iced-kit/src/widgets/tile_motion.rs",
        "Cameras on their way",
    ),
    (
        "backcord-iced-kit/src/widgets/skeleton.rs",
        "Shapes of what loads",
    ),
    ("backcord-iced-kit/src/widgets/picture.rs", "Moving icons"),
    ("backcord-iced-kit/src/widgets/flames.rs", "Flaming buttons"),
];
/// Every clock, readout and count the kit writes.
const CLOCKS: (&str, &str) = (
    "backcord-iced-kit/src/widgets/live.rs",
    "Clocks and counters",
);

/// What it's called on the page.
fn called(who: &'static str) -> &'static str {
    let path = who.replace('\\', "/");
    MOVERS
        .iter()
        .chain([&CLOCKS])
        .find(|(file, _)| path.ends_with(file))
        .map_or_else(
            || if path.ends_with(".rs") { "Other" } else { who },
            |(_, name)| *name,
        )
}

/// One thing that moves: its name, how many times a second it was drawn, and
/// the processor's time that took, in thousandths of the same second.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moves {
    name: &'static str,
    times: f32,
    ms: f32,
}

/// `costs` over `long` as the page has them, the dearest first; without what
/// was only looked at.
fn moves_of(long: Duration, costs: &[Cost]) -> Vec<Moves> {
    let seconds = long.as_secs_f32().max(0.001);
    let mut all: Vec<Moves> = Vec::new();
    for cost in costs {
        let name = called(cost.who);
        let times = cost.times as f32 / seconds;
        let ms = cost.took.as_secs_f32() * 1000.0 / seconds;
        match all.iter_mut().find(|moves| moves.name == name) {
            Some(moves) => {
                moves.times += times;
                moves.ms += ms;
            }
            None => all.push(Moves { name, times, ms }),
        }
    }
    all.retain(|moves| moves.times > 0.0);
    all.sort_by(|a, b| b.ms.total_cmp(&a.ms));
    all
}

impl State {
    /// The page's clock came at `now`, each `every`: what moved since it last
    /// did, counted on past the next one.
    pub fn count_moves(&mut self, now: Instant, every: Duration) {
        if !std::mem::replace(&mut self.counting, true) {
            // What was drawn before the page isn't its business.
            cost::stop();
        }
        if let Some((long, costs)) = cost::look(now, every * 2) {
            self.moves = Some(moves_of(long, &costs));
        }
    }

    /// As if everything that can move had.
    #[cfg(test)]
    pub fn all_moved(&mut self) {
        let named = MOVERS.iter().chain([&CLOCKS]).map(|(_, name)| *name);
        let own = [
            "Cursor Buddy",
            "Other",
            crate::swaps::PICTURES,
            crate::swaps::VIDEOS,
            crate::swaps::BACKGROUND,
            crate::perf::WHOLE_WINDOW,
        ];
        let moves = named.chain(own).map(|name| Moves {
            name,
            times: 144.0,
            ms: 123.4,
        });
        self.moves = Some(moves.collect());
    }
}

// ---------------------------------------------------------------------------
// Memory

/// The bars, and the areas of the memory table each adds up.
const PARTS: [(&str, &[&str]); 6] = [
    ("Pictures and videos", &["Pictures", "Window's pictures"]),
    ("Messages", &["Chat"]),
    ("Servers, people and channels", &["Discord"]),
    ("The window: icons, fonts, text", &["Window"]),
    ("Voice and streams", &["Call"]),
    ("Logs", &["Logs"]),
];

/// And those of the process itself, which no holder names.
const OWN: [(&str, &[&str]); 2] = [
    (
        "Graphics driver and libraries",
        &["Graphics, write-combined", "Private, of drivers and others"],
    ),
    (
        "Free, kept to be used again",
        &["Heap, free but not given back"],
    ),
];

/// What's left, always last.
const UNNAMED: &str = "Not named";

/// What the memory is taken by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Usage {
    /// All of it, as the system counts it.
    total: u64,
    /// Each part's bytes, the largest first, then what nothing names.
    parts: Vec<(&'static str, u64)>,
    /// What the renderer holds on the graphics card.
    card: Option<u64>,
}

/// Adds up the memory table's `rows`: those whose bytes another holds too
/// count once. None until it was made.
fn usage(rows: &[Row]) -> Option<Usage> {
    let own = |name: &str| {
        rows.iter()
            .find(|row| row.area == "Process" && row.name == name)
            .and_then(|row| row.bytes)
    };
    // Only Windows tells the private memory.
    let total = own("Private memory").or_else(|| own("Working set"))?;
    let held = |areas: &[&str]| -> u64 {
        rows.iter()
            .filter(|row| !row.part && areas.contains(&row.area))
            .filter_map(|row| row.bytes)
            .sum()
    };
    let named = PARTS.iter().map(|(name, areas)| (*name, held(areas)));
    let process = OWN.iter().map(|(name, lines)| {
        (
            *name,
            lines.iter().filter_map(|line| own(line)).sum::<u64>(),
        )
    });
    let mut parts: Vec<(&'static str, u64)> = named
        .chain(process)
        .filter(|(_, bytes)| *bytes > 0)
        .collect();
    parts.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    let known: u64 = parts.iter().map(|(_, bytes)| bytes).sum();
    let left = total.saturating_sub(known);
    if left > 0 {
        parts.push((UNNAMED, left));
    }
    Some(Usage {
        total,
        parts,
        card: rows
            .iter()
            .find(|row| row.area == "Graphics card" && !row.part)
            .and_then(|row| row.bytes),
    })
}

/// What each part of the start is called.
fn start_name(part: Part) -> &'static str {
    match part {
        Part::Sync => tr("Settings sync's folder"),
        Part::Settings => tr("Settings and the program"),
        Part::Fonts => tr("Fonts"),
        Part::Graphics => tr("Graphics card"),
        Part::Window => tr("Opening the window"),
        Part::FirstFrame => tr("Drawing it the first time"),
        Part::Saved => tr("Account as last saved"),
        Part::Chat => tr("Messages of the open chat"),
        Part::Connect => tr("Reaching Discord"),
        Part::Hello => tr("Discord's first answer"),
        Part::Account => tr("Signing in"),
        Part::Servers => tr("Making servers and chats ready"),
    }
}

/// A time of the start: `240 ms`, `1.4 s`.
fn start_time(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.1} s", ms as f64 / 1000.0)
    }
}

pub(super) fn line_text<'a>(words: String, ink: Color) -> iced::widget::Text<'a> {
    text(words).size(14).font(MEDIUM).color(ink)
}

impl<'a> Page<'a> {
    /// What this start spent its time on: a bar for each step, then when what
    /// went on beside them was ready.
    pub(in crate::settings) fn start_report(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::heading(theme, tr("THIS START")),
            form::note(
                theme,
                tr(
                    "What BACKCORD spent its time on as it started. Discord is reached while the window opens, so the steps overlap and don't add up to the total.",
                ),
            ),
        ];
        let steps = &self.s.usage.start;
        let Some(whole) = steps.iter().map(|step| step.to).max() else {
            parts.push(form::note(theme, tr("Nothing was timed.")));
            return form::group(parts);
        };
        parts.push(
            text(tf("Everything ready after {}", &[start_time(whole)]))
                .size(20)
                .font(BOLD)
                .color(theme.text)
                .into(),
        );
        for step in steps {
            let Some(from) = step.from else {
                continue;
            };
            let took = step.to - from;
            let line = form::beside(
                line_text(start_name(step.part).to_owned(), theme.text),
                line_text(start_time(took), theme.secondary),
            );
            let share = took as f32 / whole.max(1) as f32;
            parts.push(
                column![line, bar(share, theme.accent, theme.sunken)]
                    .spacing(4)
                    .into(),
            );
        }
        for step in steps.iter().filter(|step| step.from.is_none()) {
            parts.push(form::beside(
                line_text(start_name(step.part).to_owned(), theme.text),
                line_text(
                    tf("ready after {}", &[start_time(step.to)]),
                    theme.secondary,
                ),
            ));
        }
        form::group(parts)
    }

    /// What moves in the window, and what each costs the processor.
    pub(in crate::settings) fn moves(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::heading(theme, tr("WHAT MOVES")),
            form::note(
                theme,
                tr(
                    "How many times a second each thing that moves was drawn, and how many thousandths of each second the processor worked for it. Counted only while this page shows, and read every 10 seconds. The graphics card's own work can't be told apart.",
                ),
            ),
        ];
        if !backcord_iced_kit::renderer::gpu() {
            parts.push(form::note(
                theme,
                tr(
                    "The processor draws the window now, so most of what moves is counted in the whole window.",
                ),
            ));
        }
        let Some(moves) = &self.s.usage.moves else {
            parts.push(form::note(theme, tr("Counting…")));
            return form::group(parts);
        };
        if moves.is_empty() {
            parts.push(form::note(theme, tr("Nothing moved.")));
        }
        let whole: f32 = moves.iter().map(|moves| moves.ms).sum();
        for &Moves { name, times, ms } in moves {
            let cost = tf(
                "{0} a second, {1} ms",
                &[format!("{times:.0}"), format!("{ms:.1}")],
            );
            let line = form::beside(
                line_text(tr(name).to_owned(), theme.text),
                line_text(cost, theme.secondary),
            );
            parts.push(
                column![line, bar(ms / whole.max(0.001), theme.accent, theme.sunken)]
                    .spacing(4)
                    .into(),
            );
        }
        form::group(parts)
    }

    /// Memory: how much in all, a bar for each part, and Details.
    pub(in crate::settings) fn memory_usage(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::heading(theme, tr("MEMORY")),
            form::note(
                theme,
                tr(
                    "What BACKCORD's memory is taken by, worked out again every 10 seconds while this page shows. Sizes are near ones. A stream you watch or share runs in a process of its own, which isn't counted here.",
                ),
            ),
        ];
        let state = &self.s.usage;
        let Some(usage) = usage(&state.rows) else {
            parts.push(form::note(theme, tr("Adding it up…")));
            return form::group(parts);
        };
        let size = backcord_core::call_details::bytes;
        parts.push(
            text(tf("Memory taken: {}", &[size(usage.total)]))
                .size(20)
                .font(BOLD)
                .color(theme.text)
                .into(),
        );
        // Sizes are near ones: together they can come to more than the total.
        let named: u64 = usage.parts.iter().map(|(_, bytes)| bytes).sum();
        let whole = usage.total.max(named).max(1);
        for (name, bytes) in usage.parts {
            let ink = if name == UNNAMED {
                theme.muted
            } else {
                theme.accent
            };
            let line = form::beside(
                line_text(tr(name).to_owned(), theme.text),
                line_text(size(bytes), theme.secondary),
            );
            let share = bytes as f32 / whole as f32;
            parts.push(
                column![line, bar(share, ink, theme.sunken)]
                    .spacing(4)
                    .into(),
            );
        }
        if let Some(card) = usage.card {
            parts.push(form::note(
                theme,
                tf("On the graphics card: {}", &[size(card)]),
            ));
        }
        let details = if state.details {
            tr("Hide details")
        } else {
            tr("Details")
        };
        parts.push(form::buttons([action(
            theme,
            details,
            Kind::Plain,
            Some(message(Event::Details)),
        )
        .small()
        .into()]));
        if state.details {
            let ground = theme.sidebar;
            parts.push(
                container(
                    column(crate::devtools::memory_lines(theme, state.rows.iter())).spacing(6),
                )
                .padding(16)
                .width(Length::Fill)
                .style(move |_| crate::style::rounded(ground, 8))
                .into(),
            );
        }
        form::group(parts)
    }

    /// The times the window stopped answering, the newest first.
    pub(in crate::settings) fn hangs(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::heading(theme, tr("WHEN IT STOPPED ANSWERING")),
            form::note(
                theme,
                tr(
                    "When the window doesn't answer for two seconds, BACKCORD writes down when, for how long and what it was doing: no messages, names or ids. The last five times stay on this computer and are sent nowhere.",
                ),
            ),
        ];
        let hangs = self.s.usage.hangs.as_deref().unwrap_or_default();
        if hangs.is_empty() {
            parts.push(form::note(theme, tr("It hasn't happened.")));
            return form::group(parts);
        }
        for hang in hangs {
            let mut doing = tf(
                "{0} seconds: {1}",
                &[hang.seconds(), tr(hang.step.name()).to_owned()],
            );
            if !hang.kind.is_empty() {
                doing = format!("{doing} ({})", hang.kind);
            }
            let mut lines = column![
                line_text(backcord_core::clock::timestamp(hang.began, 'f'), theme.text),
                text(doing).size(13).color(theme.secondary),
            ]
            .spacing(2)
            .width(Length::Fill);
            if !hang.over {
                lines = lines.push(
                    text(tr("BACKCORD was closed before it answered again."))
                        .size(13)
                        .color(theme.secondary),
                );
            }
            parts.push(lines.into());
        }
        let button = |label, does| action(theme, label, Kind::Plain, Some(does)).small();
        parts.push(form::buttons([
            button(
                tr("Open folder"),
                Message::Settings(SettingsEvent::OpenFolder(Folder::Data)),
            )
            .into(),
            button(tr("Copy report"), message(Event::Copy)).into(),
        ]));
        form::group(parts)
    }
}

// ---------------------------------------------------------------------------
// A bar

const HEIGHT: f32 = 6.0;
/// How long a bar takes to its new size.
const RUN: Duration = Duration::from_millis(500);

/// A bar with `share` of it in `ink`, the rest in `rest`. It grows from
/// nothing as it first shows and glides to each new size, painted without the
/// rest of the window; with Reduce motion on it's there at once.
pub(super) fn bar<'a>(share: f32, ink: Color, rest: Color) -> Element<'a, Message> {
    Wrap::new(
        Space::new().width(Length::Fill).height(HEIGHT),
        Bar {
            share: share.clamp(0.0, 1.0),
            ink,
            rest,
        },
    )
    .into()
}

struct Bar {
    share: f32,
    ink: Color,
    rest: Color,
}

/// Both its boxes, always: a part of the window keeps as many.
fn shapes(bounds: Rectangle, share: f32, ink: Color, rest: Color) -> Vec<Shape> {
    let fill = |width: f32, ink: Color| {
        let quad = renderer::Quad {
            bounds: Rectangle { width, ..bounds },
            border: iced::Border::default().rounded(HEIGHT / 2.0),
            ..Default::default()
        };
        Shape::Quad(quad, ink.into())
    };
    vec![
        fill(bounds.width, rest),
        // At least a round dot, so the smallest shows.
        fill((bounds.width * share).max(HEIGHT), ink),
    ]
}

#[derive(Default)]
struct Run {
    key: parts::Key,
    going: Option<Going>,
}

/// Where a bar runs from and to, since when, and the time of the frame being
/// drawn.
#[derive(Clone, Copy, Debug)]
struct Going {
    from: f32,
    to: f32,
    since: Instant,
    now: Instant,
}

impl Going {
    fn along(&self) -> f32 {
        self.now.saturating_duration_since(self.since).as_secs_f32() / RUN.as_secs_f32()
    }

    /// It's where it goes: nothing moves any more.
    fn rests(&self) -> bool {
        self.along() >= 1.0
    }

    fn share(&self) -> f32 {
        if self.rests() {
            return self.to;
        }
        // Fast at first, then slower and slower.
        let left = 1.0 - self.along();
        self.to + (self.from - self.to) * left * left * left
    }

    /// Takes in the `share` told at `now`.
    fn told(self, share: f32, now: Instant) -> Self {
        let going = Self { now, ..self };
        if going.to == share {
            return going;
        }
        Self {
            from: going.share(),
            to: share,
            since: now,
            now,
        }
    }
}

impl Hooks<Message> for Bar {
    type State = Run;

    fn update(
        &mut self,
        state: &mut Run,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            let from = state.going.unwrap_or(Going {
                from: 0.0,
                to: 0.0,
                since: *now,
                now: *now,
            });
            let going = from.told(self.share, *now);
            state.going = Some(going);
            if arrivals() && !going.rests() && at.bounds.intersects(&at.viewport) {
                parts::asks(&state.key, shell, *now, RedrawRequest::NextFrame);
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Run,
        renderer: &mut iced::Renderer,
        at: At,
        _child: &mut dyn FnMut(&mut iced::Renderer),
    ) {
        let going = state.going.filter(|_| arrivals());
        let share = going.map_or(self.share, |going| going.share());
        let (bounds, ink, rest) = (at.bounds, self.ink, self.rest);
        parts::draw(
            &state.key,
            renderer,
            shapes(bounds, share, ink, rest),
            || {
                let to = self.share;
                Rc::new(move |now| {
                    let going = going.map(|going| Going { now, ..going });
                    Painted {
                        shapes: shapes(bounds, going.map_or(to, |going| going.share()), ink, rest),
                        // There, it rests with the window drawn whole, once.
                        due: going.is_some_and(|going| !going.rests()).then_some(now),
                    }
                })
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1_000_000;

    #[test]
    fn a_time_of_the_start_reads_short() {
        assert_eq!(start_time(240), "240 ms");
        assert_eq!(start_time(1_449), "1.4 s");
    }

    #[test]
    fn what_moves_is_named_and_the_dearest_is_first() {
        let cost = |who, times, ms| Cost {
            who,
            times,
            took: Duration::from_millis(ms),
        };
        let moves = moves_of(
            Duration::from_secs(10),
            &[
                cost("crates\\backcord-iced\\src\\playback.rs", 100, 10),
                cost(crate::swaps::PICTURES, 300, 50),
                cost("crates/backcord-iced/src/profile/activity.rs", 10, 10),
                cost("crates/backcord-iced/src/unheard_of.rs", 10, 5),
                cost(crate::swaps::VIDEOS, 0, 90),
            ],
        );
        let names: Vec<_> = moves.iter().map(|moves| moves.name).collect();
        assert_eq!(names, [crate::swaps::PICTURES, "Playback bars", "Other"]);
        assert!((moves[1].times - 11.0).abs() < 0.01, "{moves:?}");
        assert!((moves[1].ms - 2.0).abs() < 0.01, "{moves:?}");
    }

    /// Whatever draws a part of the window has a name in [`MOVERS`].
    #[test]
    fn every_file_that_moves_something_has_a_name() {
        fn walk(folder: &std::path::Path, nameless: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).expect("the sources").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if !path.ends_with("tests") {
                        walk(&path, nameless);
                    }
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                if !text.contains("parts::draw(") && !text.contains("part_gauge(") {
                    continue;
                }
                let name = path.to_string_lossy().replace('\\', "/");
                let mut known = MOVERS.iter().chain([&CLOCKS]);
                if !known.any(|(file, _)| name.ends_with(file)) {
                    nameless.push(name);
                }
            }
        }
        let own = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut nameless = Vec::new();
        for sources in ["src", "../backcord-iced-kit/src"] {
            walk(&own.join(sources), &mut nameless);
        }
        assert!(nameless.is_empty(), "not in MOVERS: {nameless:#?}");
    }

    #[test]
    fn what_moves_is_counted_from_when_the_page_opens() {
        const EVERY: Duration = Duration::from_secs(10);
        let start = Instant::now();
        // Another page before it left its count going.
        cost::look(start, EVERY);
        cost::add("Backy", 5, Duration::from_millis(5));
        let mut state = State::default();
        state.count_moves(start + EVERY, EVERY);
        assert_eq!(state.moves, None, "counting");
        cost::add("Cursor Buddy", 20, Duration::from_millis(20));
        state.count_moves(start + EVERY * 2, EVERY);
        let expected = Moves {
            name: "Cursor Buddy",
            times: 2.0,
            ms: 2.0,
        };
        assert_eq!(state.moves, Some(vec![expected]));
        cost::stop();
    }

    fn rows() -> Vec<Row> {
        vec![
            Row::sum("Process", "Private memory", 100 * MB),
            Row::sum("Process", "Heap, in use", 60 * MB).part(),
            Row::sum("Process", "Heap, free but not given back", 5 * MB).part(),
            Row::sum("Process", "Private, of drivers and others", 20 * MB).part(),
            Row::sum("Process", "Working set", 150 * MB).part(),
            Row::new("Pictures", "Decoded pictures", 30 * MB, 9),
            Row::new("Window's pictures", "Avatars", 12 * MB, 4).part(),
            Row::new("Chat", "Messages as shown", 7 * MB, 90),
            Row::sum("Graphics card", "Held by the renderer", 40 * MB),
            Row::sum("Graphics card", "Used of it", 30 * MB).part(),
        ]
    }

    #[test]
    fn the_bars_come_to_the_total_and_count_nothing_twice() {
        let found = usage(&rows()).expect("made");
        assert_eq!(found.total, 100 * MB);
        assert_eq!(found.card, Some(40 * MB));
        assert_eq!(
            found.parts,
            [
                ("Pictures and videos", 30 * MB),
                ("Graphics driver and libraries", 20 * MB),
                ("Messages", 7 * MB),
                ("Free, kept to be used again", 5 * MB),
                (UNNAMED, 38 * MB),
            ]
        );
        let sum: u64 = found.parts.iter().map(|(_, bytes)| bytes).sum();
        assert_eq!(sum, found.total);
    }

    #[test]
    fn without_a_table_there_is_nothing_and_the_working_set_does_elsewhere() {
        assert_eq!(usage(&[]), None);
        let found = usage(&[Row::sum("Process", "Working set", 9).part()]).expect("made");
        assert_eq!((found.total, found.parts), (9, vec![(UNNAMED, 9)]));
    }

    #[test]
    fn every_part_is_an_area_or_a_line_the_table_has() {
        for (_, areas) in PARTS {
            for area in areas {
                assert!(crate::memory_table::AREAS.contains(area), "{area}");
            }
        }
        #[cfg(windows)]
        {
            let process = backcord_core::process_memory::rows(0);
            for (_, lines) in OWN {
                for line in lines {
                    assert!(process.iter().any(|row| row.name == *line), "{line}");
                }
            }
        }
    }

    #[test]
    fn a_bar_glides_to_each_new_size_either_way_and_rests_there() {
        let start = Instant::now();
        let still = Going {
            from: 0.0,
            to: 0.0,
            since: start,
            now: start,
        };
        let grows = still.told(0.8, start);
        assert!(!grows.rests() && grows.share() < 0.01);
        let half = grows.told(0.8, start + RUN / 2);
        assert!((half.share() - 0.7).abs() < 0.001, "{}", half.share());
        let shrinks = half.told(0.2, start + RUN / 2);
        assert!((shrinks.share() - 0.7).abs() < 0.001, "from where it is");
        let there = shrinks.told(0.2, start + RUN * 2);
        assert!(there.rests() && (there.share() - 0.2).abs() < 0.001);
    }
}
