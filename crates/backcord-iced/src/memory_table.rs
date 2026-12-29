//! Where BACKCORD's memory is: the table under DevTools' Performance, what
//! Settings' Performance adds up as bars (`settings/pages/usage.rs`), and the
//! log's `memory:` lines. Each holder says what it holds
//! ([`backcord_core::held`]), beside what the system says of the process, so
//! what nothing names shows too.
//!
//! It's worked out only while one of the pages shows, every [`EVERY`], as
//! DevTools' opens for the log, and with the log's debug lines on every [`LOG_EVERY`].
//! The window's thread only adds up what it holds itself; what goes through
//! the messages, the servers or the address space runs beside it.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::held::{self, Row, Sheet};
use iced::{Subscription, Task};

use crate::{
    app::{App, Message},
    devtools::{self, Tab},
    settings::Section,
};

/// How often the table is made again while it shows.
const EVERY: Duration = Duration::from_secs(10);
/// How often the log has it, with its debug lines on.
const LOG_EVERY: Duration = Duration::from_secs(600);
/// How long the backend and the renderer's next frame have to say theirs.
const WAIT: Duration = Duration::from_secs(1);
/// The renderer's labels listed; the rest are one line.
const LABELS: usize = 16;

const WINDOW: &str = "Window";
const PROCESS: &str = "Process";
const GPU: &str = "Graphics card";
/// The areas in the table's order.
pub const AREAS: [&str; 9] = [
    PROCESS,
    "Pictures",
    "Window's pictures",
    WINDOW,
    "Chat",
    "Discord",
    "Call",
    "Logs",
    GPU,
];

/// The table as last made, and when it was last asked for.
#[derive(Debug, Default)]
pub struct Table {
    pub rows: Arc<Vec<Row>>,
    asked: Option<Instant>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The log's time for it came.
    Due,
    /// Settings' Performance opened, or its clock ticked.
    Look,
    /// It's made, and whether the log has it.
    Read(Arc<Vec<Row>>, bool),
}

/// The log's clock: only while its debug lines are on.
pub fn subscription() -> Option<Subscription<Message>> {
    tracing::enabled!(tracing::Level::DEBUG).then(|| {
        iced::time::every(LOG_EVERY).map(|_| Message::DevTools(devtools::Event::Memory(Event::Due)))
    })
}

/// Settings' Performance's clock: only while it shows.
pub fn page_subscription(app: &App) -> Option<Subscription<Message>> {
    page_look(app).map(|_| iced::time::every(EVERY).map(|_| look_now()))
}

/// [`look_now`], while the page shows.
pub fn page_look(app: &App) -> Option<Message> {
    page_shows(app).then(look_now)
}

/// Asks for the table for Settings' Performance, when it's due.
pub fn look_now() -> Message {
    Message::DevTools(devtools::Event::Memory(Event::Look))
}

/// Settings' Performance shows.
fn page_shows(app: &App) -> bool {
    let settings = app.win.settings.get();
    app.window_shows() && settings.is_some_and(|page| page.section() == Section::Performance)
}

/// Asks for the table for Settings' Performance when it's due; what DevTools
/// has already does.
fn look(app: &mut App, now: Instant) -> Task<Message> {
    if !page_shows(app) {
        return Task::none();
    }
    let made = shows(app)
        .then(|| app.devtools.memory.rows.clone())
        .filter(|rows| !rows.is_empty());
    let Some(settings) = app.win.settings.get_mut() else {
        return Task::none();
    };
    settings.usage.count_moves(now, EVERY);
    if let Some(rows) = made {
        settings.usage.rows = rows;
        return Task::none();
    }
    // Its clock may tick a little early.
    let asked = settings.usage.asked;
    if asked.is_some_and(|asked| now.saturating_duration_since(asked) < EVERY - WAIT) {
        return Task::none();
    }
    settings.usage.asked = Some(now);
    collect(app, false)
}

/// DevTools' table shows.
fn shows(app: &App) -> bool {
    app.devtools.open && app.devtools.tab == Tab::Stores && app.window_shows()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Due => collect(app, true),
        Event::Look => look(app, Instant::now()),
        Event::Read(rows, logged) => {
            if logged {
                for line in lines(&rows) {
                    tracing::debug!("memory: {line}");
                }
            }
            if page_shows(app)
                && let Some(settings) = app.win.settings.get_mut()
            {
                settings.usage.rows = rows.clone();
            }
            if shows(app) {
                app.devtools.memory.rows = rows;
            }
            Task::none()
        }
    }
}

/// After anything DevTools did, its clock's ticks too: asks for the table
/// when the page shows and it's due, and lets go of it once the page
/// doesn't show.
pub fn follow(app: &mut App, now: Instant) -> Task<Message> {
    if !shows(app) {
        app.devtools.memory = Table::default();
        return Task::none();
    }
    let asked = app.devtools.memory.asked;
    if asked.is_some_and(|asked| now.saturating_duration_since(asked) < EVERY) {
        return Task::none();
    }
    app.devtools.memory.asked = Some(now);
    // The log has it as the page opens.
    collect(app, asked.is_none())
}

fn collect(app: &App, logged: bool) -> Task<Message> {
    iced_wgpu::want_gpu_memory();
    let rows = window(app);
    let timelines = app.client.app.timelines_kept();
    let sheet = Sheet::default();
    app.client.weigh(&sheet);
    let made = async move {
        tokio::time::sleep(WAIT).await;
        tokio::task::spawn_blocking(move || {
            let mut rows = rows;
            rows.push(held::messages(&timelines));
            rows.extend(sheet.take());
            rows.extend(held::everywhere());
            whole(rows, iced_wgpu::last_gpu_memory())
        })
        .await
        .unwrap_or_default()
    };
    Task::perform(made, move |rows| {
        Message::DevTools(devtools::Event::Memory(Event::Read(Arc::new(rows), logged)))
    })
}

/// What the window's thread holds, or reads without waiting.
fn window(app: &App) -> Vec<Row> {
    let row = |name: &'static str, (bytes, count): (usize, usize)| {
        Row::new(WINDOW, name, bytes as u64, count)
    };
    let timeline = &app.timeline;
    let laid = (timeline.heights.capacity() + timeline.tops.capacity()) * size_of::<f32>()
        + timeline.looks.capacity() * size_of::<crate::timeline::RowLook>();
    let [background, glass] = app.backdrop.held();
    let mut rows = vec![
        row("Icons", app.win.icons.held()),
        row("Styled names", crate::people::styled_held()),
        row("Emoji of the picker", crate::picker::made_held()),
        row("Server tag badges", backcord_iced_kit::tag_badges::held()),
        row("Background", background),
        row("Glass over the background", glass),
        row("Rows of the timeline", (laid, timeline.looks.len())),
    ];
    if let Ok(mut fonts) = iced::advanced::graphics::text::font_system().write() {
        let fonts = fonts.raw();
        // None in a build whose shaper keeps no runs.
        let shaped = fonts.shaped();
        if shaped.1 > 0 {
            rows.push(row("Shaped text", shaped));
        }
        // Most are the program's own, which the heap doesn't have.
        rows.push(row("Fonts, the program's among them", fonts.held()).part());
    }
    rows.extend(app.win.pictures.held());
    rows.extend(app.client.app.held());
    rows
}

/// The table: the process first, with what of its heap `rows` don't name,
/// then each area, what takes most first, then the graphics card.
fn whole(mut rows: Vec<Row>, gpu: Option<iced_wgpu::GpuMemory>) -> Vec<Row> {
    rows.sort_by_key(|row| {
        let area = AREAS.iter().position(|area| *area == row.area);
        (area, std::cmp::Reverse(row.bytes))
    });
    let mut whole = backcord_core::process_memory::rows(held::named(&rows));
    whole.append(&mut rows);
    if let Some(gpu) = gpu {
        whole.push(Row::sum(GPU, "Held by the renderer", gpu.held));
        whole.push(Row::sum(GPU, "Used of it", gpu.used).part());
        let (mut others, mut left) = (0, 0);
        for (place, (name, count, bytes)) in gpu.named.into_iter().enumerate() {
            if place < LABELS {
                whole.push(Row::new(GPU, name, bytes, count as usize).part());
            } else {
                others += bytes;
                left += count as usize;
            }
        }
        if left > 0 {
            whole.push(Row::new(GPU, "Others", others, left).part());
        }
    }
    whole
}

/// The log's lines, an area each.
fn lines(rows: &[Row]) -> Vec<String> {
    AREAS
        .iter()
        .filter_map(|area| {
            let said: Vec<String> = rows
                .iter()
                .filter(|row| row.area == *area)
                .map(|row| {
                    let bytes = row.bytes.map(backcord_core::call_details::bytes);
                    let count = row.count.map(|count| format!("{count}x"));
                    let parts: Vec<String> = count.into_iter().chain(bytes).collect();
                    format!("{} {}", row.name, parts.join(" "))
                })
                .collect();
            (!said.is_empty()).then(|| format!("{area}: {}", said.join("; ")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::preview;

    #[test]
    fn the_table_is_asked_for_only_while_its_page_shows() {
        let (mut app, _folder) = preview();
        let start = Instant::now();
        let _ = follow(&mut app, start);
        assert!(app.devtools.memory.asked.is_none(), "DevTools closed");
        app.devtools.open = true;
        let _ = follow(&mut app, start);
        assert!(app.devtools.memory.asked.is_none(), "another tab");

        // The test's window has no id of the system's: it counts as shown.
        app.shell.window = Some(iced::window::Id::unique());
        app.devtools.tab = Tab::Stores;
        let _ = follow(&mut app, start);
        assert_eq!(app.devtools.memory.asked, Some(start));
        let _ = follow(&mut app, start + EVERY / 2);
        assert_eq!(app.devtools.memory.asked, Some(start), "not due yet");
        let _ = follow(&mut app, start + EVERY);
        assert_eq!(app.devtools.memory.asked, Some(start + EVERY));

        let rows = Arc::new(vec![Row::new("Chat", "Messages as shown", 5, 1)]);
        let _ = update(&mut app, Event::Read(rows.clone(), false));
        assert_eq!(app.devtools.memory.rows, rows);
        app.devtools.open = false;
        let _ = follow(&mut app, start + EVERY);
        assert!(
            app.devtools.memory.rows.is_empty(),
            "let go of as it closes"
        );
        let _ = update(&mut app, Event::Read(rows, false));
        assert!(app.devtools.memory.rows.is_empty(), "come too late");
    }

    #[test]
    fn settings_performance_has_it_only_while_it_shows() {
        use crate::settings::Event as Change;
        let (mut app, _folder) = preview();
        app.shell.window = Some(iced::window::Id::unique());
        let asked = |app: &App| app.win.settings.get().and_then(|page| page.usage.asked);
        let start = Instant::now();
        let _ = look(&mut app, start);
        let _ = app.update(Message::Settings(Change::Open(Section::Advanced)));
        let _ = look(&mut app, start);
        assert_eq!(asked(&app), None, "another page");
        assert!(page_subscription(&app).is_none(), "no clock");

        let _ = app.update(Message::Settings(Change::Open(Section::Performance)));
        assert!(page_subscription(&app).is_some());
        let _ = look(&mut app, start);
        assert_eq!(asked(&app), Some(start));
        let _ = look(&mut app, start + EVERY / 2);
        assert_eq!(asked(&app), Some(start), "not due yet");
        let _ = look(&mut app, start + EVERY);
        assert_eq!(asked(&app), Some(start + EVERY));
        let rows = Arc::new(vec![Row::new("Chat", "Messages as shown", 5, 1)]);
        let _ = update(&mut app, Event::Read(rows.clone(), false));
        let kept = |app: &App| app.win.settings.get().map(|page| page.usage.rows.clone());
        assert_eq!(kept(&app), Some(rows.clone()));
        assert!(app.devtools.memory.rows.is_empty(), "DevTools is closed");

        app.shell.minimized = true;
        assert!(page_subscription(&app).is_none(), "out of sight");
        app.shell.minimized = false;
        let _ = app.update(Message::Settings(Change::Open(Section::Advanced)));
        let _ = update(&mut app, Event::Read(rows, false));
        assert_eq!(kept(&app), Some(Arc::default()), "let go of as it closes");
    }

    #[test]
    fn it_names_kinds_of_things_and_nobody() {
        let (app, _folder) = preview();
        let mut rows = window(&app);
        rows.push(held::messages(&app.client.app.timelines_kept()));
        rows.extend(held::everywhere());
        let table = whole(rows, None);
        assert!(table.iter().all(|row| AREAS.contains(&row.area)));
        assert!(
            table
                .iter()
                .any(|row| row.name == "Messages as shown" && row.bytes > Some(0))
        );
        // Words of the program's own, none worked out from what's held.
        for row in &table {
            assert!(matches!(row.name, std::borrow::Cow::Borrowed(_)), "{row:?}");
        }
    }

    #[test]
    fn the_largest_come_first_in_each_area_and_the_logs_lines_say_them() {
        let rows = vec![
            Row::new("Chat", "Small", 1_000, 2),
            Row::new("Pictures", "One", 5_000_000, 1),
            Row::new("Chat", "Large", 2_000_000, 3),
            Row {
                bytes: None,
                ..Row::new("Chat", "Counted", 0, 4)
            },
        ];
        let gpu = iced_wgpu::GpuMemory {
            held: 3_000_000,
            used: 2_000_000,
            named: (0..LABELS as u64 + 2)
                .map(|label| (format!("label {label}"), 1, 100 - label))
                .collect(),
        };
        let table = whole(rows, Some(gpu));
        let lines = lines(&table);
        assert!(lines.contains(&"Pictures: One 1x 5.0 MB".to_owned()));
        assert!(
            lines.contains(&"Chat: Large 3x 2.0 MB; Small 2x 1.0 kB; Counted 4x".to_owned()),
            "{lines:?}"
        );
        let gpu = lines.last().expect("the graphics card's");
        assert!(gpu.starts_with("Graphics card: Held by the renderer 3.0 MB; Used of it 2.0 MB"));
        assert!(gpu.ends_with("label 15 1x 85 B; Others 2x 167 B"), "{gpu}");
    }
}
