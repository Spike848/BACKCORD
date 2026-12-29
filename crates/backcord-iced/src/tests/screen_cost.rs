//! What each main screen has the graphics card draw, measured rather than
//! checked: layers, boxes, pictures and texts, how many times over they fill
//! the window, how much of that solid boxes hide, the pictures uploaded, what
//! a frame of its animations does, and how much of the window a scrolled frame
//! changes. No GPU and no window, and counts alone but for the scroll's pace,
//! so it comes out the same on any machine.
//!
//! Run with `cargo test -p backcord-iced --lib screen_cost -- --ignored
//! --nocapture`; docs/measurements says how to read it. What the card itself is
//! given is in the `perf:` line (`iced_wgpu::tally`).

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

use backcord_core::application::{Action, DmScreen, Navigation};
use iced::{
    Background, Event, Point, Rectangle, Size,
    advanced::{
        clipboard,
        graphics::{Image, text::Text},
        image::{Handle, Id},
        renderer::Quad,
    },
    mouse,
};
use iced_runtime::{
    pictures::{self, Phase},
    user_interface::{Cache, UserInterface},
};

use super::{
    calls::in_call,
    change,
    frame_cost::busy,
    frame_guard::{FRAMES, Guard, STEP, Ui, animates, gifs, moving},
};
use crate::{
    app::{App, Message},
    settings::Section,
    widgets::parts::rehearsal::take_work,
};

/// The side of the squares the window is compared by, in its own units.
const CELL: f32 = 8.0;

/// The frames a screen has to settle in, and those watched as it scrolls.
const SETTLE: usize = 40;
const SCROLLED: usize = 14;

/// One square of the window.
#[derive(Clone, Copy, Default)]
struct Cell {
    /// What shows in it, and in which order.
    shows: u64,
    /// How many times over it's filled, and by what no solid box hides.
    filled: f32,
    seen: f32,
}

/// What a whole frame draws.
struct Seen {
    layers: usize,
    boxes: usize,
    pictures: usize,
    texts: usize,
    /// The bytes of its pictures, each once.
    bytes: usize,
    across: usize,
    cells: Vec<Cell>,
}

fn hash(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// Whether `quad` hides what's under it, but at its corners.
fn hides(quad: &Quad, background: &Background) -> bool {
    matches!(background, Background::Color(color) if color.a >= 1.0) && quad.bounds.width > 0.0
}

impl Seen {
    fn new(window: Size) -> Self {
        let cells = |long: f32| (long / CELL).ceil() as usize;
        Self {
            layers: 0,
            boxes: 0,
            pictures: 0,
            texts: 0,
            bytes: 0,
            across: cells(window.width),
            cells: vec![Cell::default(); cells(window.width) * cells(window.height)],
        }
    }

    /// Something that `shows` fills `bounds` of the window, hiding what's
    /// `under` it. Whether any of it is in the window.
    fn fills(&mut self, bounds: Option<Rectangle>, shows: u64, under: bool) -> bool {
        let Some(bounds) = bounds.filter(|at| at.width > 0.0 && at.height > 0.0) else {
            return false;
        };
        let down = self.cells.len() / self.across;
        let to = |end: f32, most: usize| ((end / CELL).ceil() as usize).min(most);
        for y in (bounds.y / CELL) as usize..to(bounds.y + bounds.height, down) {
            for x in (bounds.x / CELL) as usize..to(bounds.x + bounds.width, self.across) {
                let at = Point::new(x as f32 * CELL, y as f32 * CELL);
                let square = Rectangle::new(at, Size::new(CELL, CELL));
                let Some(part) = square.intersection(&bounds) else {
                    continue;
                };
                let part = part.area() / square.area();
                let cell = &mut self.cells[y * self.across + x];
                if under && part >= 0.999 {
                    cell.seen = 0.0;
                    // Nothing under it shows, whatever it was.
                    cell.shows = 0;
                }
                cell.shows = hash((cell.shows, shows));
                cell.filled += part;
                cell.seen += part;
            }
        }
        true
    }

    /// The frame `layers` make in a window of this size.
    fn of(layers: &[iced_tiny_skia::Layer], window: Size) -> Self {
        let mut seen = Self::new(window);
        let mut sizes: HashMap<Id, usize> = HashMap::new();
        for layer in layers {
            let Some(shown) = layer.bounds.intersection(&Rectangle::with_size(window)) else {
                continue;
            };
            let before = (seen.boxes, seen.pictures, seen.texts);
            for (quad, background) in &layer.quads {
                let shows = hash(format!("{quad:?}{background:?}"));
                let bounds = quad.bounds.intersection(&shown);
                let drawn = seen.fills(bounds, shows, hides(quad, background));
                seen.boxes += usize::from(drawn);
            }
            for image in &layer.images {
                let bounds = image.bounds().intersection(&shown);
                let shows = match image {
                    Image::Raster { image, bounds, .. } => {
                        let id = image.handle.id();
                        if let Handle::Rgba { width, height, .. } = &image.handle {
                            sizes.insert(id, (width * height * 4) as usize);
                        }
                        hash((id, format!("{bounds:?}{}", image.opacity)))
                    }
                    Image::Vector { svg, bounds, .. } => {
                        hash((svg.handle.id(), format!("{bounds:?}")))
                    }
                };
                seen.pictures += usize::from(seen.fills(bounds, shows, false));
            }
            for item in &layer.text {
                let moved = item.transformation();
                for text in item.as_slice() {
                    let bounds = text.visible_bounds().map(|bounds| bounds * moved);
                    let shows = match text {
                        Text::Paragraph {
                            paragraph, color, ..
                        } => {
                            let words = paragraph
                                .upgrade()
                                .map(|words| std::ptr::from_ref(words.buffer()).addr());
                            hash((words, format!("{bounds:?}{color:?}")))
                        }
                        _ => hash(format!("{bounds:?}")),
                    };
                    let bounds = bounds.and_then(|bounds| bounds.intersection(&shown));
                    seen.texts += usize::from(seen.fills(bounds, shows, false));
                }
            }
            seen.layers += usize::from(before != (seen.boxes, seen.pictures, seen.texts));
        }
        seen.bytes = sizes.values().sum();
        seen
    }

    /// How many times over the window is filled, and by what's hidden.
    fn filled(&self) -> (f32, f32) {
        let all: f32 = self.cells.iter().map(|cell| cell.filled).sum();
        let seen: f32 = self.cells.iter().map(|cell| cell.seen).sum();
        let window = self.cells.len() as f32;
        (all / window, (all - seen) / window)
    }

    /// The share of the window that shows something else than `last` did, and
    /// how many times over the window drawing only there fills it.
    fn changed(&self, last: &Self) -> (f32, f32) {
        let new = self.cells.iter().zip(&last.cells);
        let new = new.filter(|(cell, last)| cell.shows != last.shows);
        let (count, filled) = new.fold((0, 0.0), |(count, filled), (cell, last)| {
            (count + 1, filled + cell.seen.max(last.seen))
        });
        let window = self.cells.len() as f32;
        (count as f32 / window, filled / window)
    }
}

/// What a screen comes to.
struct Screen {
    name: &'static str,
    seen: Seen,
    /// The most a frame of its animations alone does: parts painted, their
    /// shapes, and pictures' new frames.
    moving: [usize; 3],
    /// How much of the window a scrolled frame changes, and what drawing only
    /// that would fill: on average, over those that moved.
    scrolled: Option<(f32, f32)>,
}

impl Guard {
    fn seen(&mut self, window: Size) -> Seen {
        let iced::Renderer::Secondary(drawn) = &mut self.renderer else {
            panic!("the tests draw on the CPU");
        };
        Seen::of(drawn.layers(), window)
    }

    /// The window hears of `event`; what its widgets send for it.
    fn hears(&mut self, ui: &mut Ui<'_>, event: Event) -> Vec<Message> {
        let mut messages = Vec::new();
        let (cursor, renderer) = (self.cursor, &mut self.renderer);
        let _ = pictures::during(self.kit.id(), Phase::Update, || {
            ui.update(
                &[event],
                cursor,
                renderer,
                &mut clipboard::Null,
                &mut messages,
            )
        });
        messages
    }

    /// A few notches of the wheel over the middle of the window.
    fn scrolls(&mut self, app: &mut App, lines: f32) -> Option<(f32, f32)> {
        let window: Size = app.shell.frame;
        let middle = Point::new(window.width * 0.55, window.height * 0.5);
        self.cursor = mouse::Cursor::Available(middle);
        let mut cache = Cache::default();
        let mut last: Option<Seen> = None;
        let mut changes = Vec::new();
        for frame in 0..SETTLE + SCROLLED {
            let mut ui = UserInterface::build(app.view(), window, cache, &mut self.renderer);
            let mut messages = Vec::new();
            if frame == 0 {
                messages = self.hears(
                    &mut ui,
                    Event::Mouse(mouse::Event::CursorMoved { position: middle }),
                );
            } else if frame == SETTLE {
                let delta = mouse::ScrollDelta::Lines { x: 0.0, y: lines };
                messages = self.hears(&mut ui, Event::Mouse(mouse::Event::WheelScrolled { delta }));
            }
            messages.extend(self.whole(&mut ui, Instant::now()).messages);
            let seen = self.seen(window);
            if frame >= SETTLE
                && let Some(last) = &last
            {
                changes.push(seen.changed(last));
            }
            last = Some(seen);
            cache = ui.into_cache();
            for message in messages {
                let _ = app.update(message);
            }
            // A smooth scroll goes by the clock.
            std::thread::sleep(Duration::from_millis(10));
        }
        self.cursor = mouse::Cursor::Unavailable;
        // Not those where only a picture moved on.
        changes.retain(|(share, _)| *share > 0.05);
        let count = changes.len() as f32;
        let sum = |of: fn(&(f32, f32)) -> f32| changes.iter().map(of).sum::<f32>() / count;
        (count > 0.0).then(|| (sum(|change| change.0), sum(|change| change.1)))
    }

    fn measures(&mut self, app: &mut App, name: &'static str) -> Screen {
        let window: Size = app.shell.frame;
        let (seen, moving) = self
            .rested(app, |guard, ui, now| {
                guard.whole(ui, now);
                let seen = guard.seen(window);
                let mut most = [0; 3];
                for step in 1..=FRAMES {
                    let _ = (take_work(), guard.pictures.given());
                    let _ = pictures::frame(guard.kit.id(), now + STEP * step);
                    let (work, given) = (take_work(), guard.pictures.given());
                    for (most, now) in most.iter_mut().zip([work.painted, work.shapes, given]) {
                        *most = now.max(*most);
                    }
                }
                (seen, most)
            })
            .unwrap_or_else(|why| panic!("{name} never rests: {why}"));
        // A chat is at its end, a page at its start.
        let scrolled = self.scrolls(app, 4.0).or_else(|| self.scrolls(app, -4.0));
        Screen {
            name,
            seen,
            moving,
            scrolled,
        }
    }
}

#[test]
#[ignore = "measures what each screen draws; run it by name with --ignored --nocapture"]
fn screen_cost() {
    let mut guard = Guard::new();
    let mut screens = Vec::new();

    let (mut app, _folder) = moving();
    gifs(&mut app);
    screens.push(guard.measures(&mut app, "A channel with GIFs"));
    let _ = app.update(Message::OpenPicker(
        crate::picker::Target::Composer,
        crate::picker::Tab::Emoji,
    ));
    screens.push(guard.measures(&mut app, "The emoji picker"));

    let (mut app, _folder) = moving();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    let _ = app.sync();
    gifs(&mut app);
    screens.push(guard.measures(&mut app, "A DM"));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let _ = app.sync();
    screens.push(guard.measures(&mut app, "Friends"));

    let (mut app, _folder) = moving();
    for (section, name) in [
        (Section::Messages, "Settings' Chat"),
        (Section::Appearance, "Settings' Themes"),
        (Section::Voice, "Settings' Voice"),
        (Section::Performance, "Settings' Performance"),
        (Section::Extras, "Settings' Plugins"),
    ] {
        let _ = app.update(Message::Settings(crate::settings::Event::Open(section)));
        let _ = app.sync();
        screens.push(guard.measures(&mut app, name));
    }

    let (mut app, _folder, _) = in_call();
    animates(&mut app);
    change(&mut app, |state| {
        for at in 0..8 {
            let mut other = state.voice.participants[0].clone();
            other.id = format!("preview-{at}");
            other.person = format!("person-{at}");
            other.local = false;
            other.connected = true;
            state.voice.participants.push(other);
        }
    });
    screens.push(guard.measures(&mut app, "A call of nine"));

    let (mut app, _folder) = busy();
    animates(&mut app);
    screens.push(guard.measures(&mut app, "A busy account's channel"));

    // The most pixels first: they're what the card's time goes by.
    screens.sort_by(|a, b| b.seen.filled().0.total_cmp(&a.seen.filled().0));
    println!(
        "{:<26} {:>6} {:>6} {:>8} {:>6} {:>7} {:>7} {:>8} {:>18} {:>17}",
        "screen",
        "layers",
        "boxes",
        "pictures",
        "texts",
        "filled",
        "hidden",
        "MB",
        "moving p/s/f",
        "scroll share/fill"
    );
    for screen in &screens {
        let (seen, (filled, hidden)) = (&screen.seen, screen.seen.filled());
        let [painted, shapes, given] = screen.moving;
        let scrolled = screen.scrolled.map_or_else(
            || "-".to_owned(),
            |(share, fill)| format!("{:.0}% {fill:.2}", share * 100.0),
        );
        println!(
            "{:<26} {:>6} {:>6} {:>8} {:>6} {filled:>7.2} {hidden:>7.2} {:>8.2} {:>18} \
             {scrolled:>17}",
            screen.name,
            seen.layers,
            seen.boxes,
            seen.pictures,
            seen.texts,
            seen.bytes as f32 / 1_048_576.0,
            format!("{painted}/{shapes}/{given}"),
        );
        assert!(seen.boxes > 0 && filled >= 1.0, "{} draws", screen.name);
    }
}

/// The measure itself, on a frame it can be told of beforehand.
#[test]
fn the_measure_counts_pixels_what_hides_them_and_what_changed() {
    use iced::{Color, advanced::graphics::Layer as _};
    let window = Size::new(80.0, 80.0);
    let quad = |x: f32, width: f32| Quad {
        bounds: Rectangle::new(Point::new(x, 0.0), Size::new(width, 80.0)),
        ..Quad::default()
    };
    let layer = |quads: Vec<(Quad, Background)>| {
        let mut layer = iced_tiny_skia::Layer::with_bounds(Rectangle::with_size(window));
        layer.quads = quads;
        layer
    };
    let solid: Background = Color::BLACK.into();
    let clear: Background = Color::BLACK.scale_alpha(0.5).into();
    let first = [layer(vec![
        (quad(0.0, 80.0), solid),
        (quad(0.0, 40.0), solid),
    ])];
    let seen = Seen::of(&first, window);
    assert_eq!((seen.layers, seen.boxes), (1, 2));
    assert_eq!(seen.filled(), (1.5, 0.5));
    assert_eq!(seen.changed(&Seen::of(&first, window)), (0.0, 0.0));
    // Another in the last quarter, see-through, and one out of the window.
    let more = [
        layer(vec![(quad(0.0, 80.0), solid), (quad(0.0, 40.0), solid)]),
        layer(vec![(quad(60.0, 20.0), clear), (quad(90.0, 20.0), solid)]),
    ];
    let next = Seen::of(&more, window);
    assert_eq!((next.layers, next.boxes), (2, 3));
    let (share, filled) = next.changed(&seen);
    // Squares of eight: the one at 56 is half in it.
    assert!((share - 0.3).abs() < 0.001, "{share}");
    assert!((filled - 0.55).abs() < 0.001, "{filled}");
}
