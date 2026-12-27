//! The end of Settings' Performance: Memory, what BACKCORD's memory is taken by
//! as a bar for each part, and the times the window stopped answering
//! (`backcord_core::hang_watch`).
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
    hang_watch::{self, Hang},
    held::Row,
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
        parts::{self, Painted},
    },
};

/// Performance's own part, from when it opens until another page does.
#[derive(Debug, Default)]
pub struct State {
    /// The memory table's rows, none until they were first worked out.
    pub rows: Arc<Vec<Row>>,
    /// When they were last asked for.
    pub asked: Option<Instant>,
    /// Memory's Details are open.
    details: bool,
    /// The times the window stopped answering, once read.
    hangs: Option<Vec<Hang>>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Memory's Details open or close.
    Details,
    /// The times the window stopped answering, as read.
    Hangs(Vec<Hang>),
    /// All of them, copied as text.
    Copy,
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Usage(event))
}

/// As the page opens: the memory is worked out, and the hangs that `root`
/// keeps are read.
pub fn open(root: PathBuf) -> Task<Message> {
    let read = async move {
        tokio::task::spawn_blocking(move || hang_watch::kept(&root))
            .await
            .unwrap_or_default()
    };
    Task::batch([
        Task::done(crate::memory_table::look_now()),
        Task::perform(read, |hangs| message(Event::Hangs(hangs))),
    ])
}

impl Settings {
    pub(in crate::settings) fn usage_event(&mut self, event: Event, cx: &Cx<'_>) -> Task<Message> {
        match event {
            Event::Details => self.usage.details = !self.usage.details,
            Event::Hangs(hangs) => self.usage.hangs = Some(hangs),
            Event::Copy => {
                let hangs = self.usage.hangs.as_deref().unwrap_or_default();
                let lines = std::iter::once(cx.build.summary.clone())
                    .chain(hangs.iter().map(Hang::line))
                    .collect::<Vec<_>>();
                return iced::clipboard::write(lines.join("\n"));
            }
        }
        Task::none()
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

fn line_text<'a>(words: String, ink: Color) -> iced::widget::Text<'a> {
    text(words).size(14).font(MEDIUM).color(ink)
}

impl<'a> Page<'a> {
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
fn bar<'a>(share: f32, ink: Color, rest: Color) -> Element<'a, Message> {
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
