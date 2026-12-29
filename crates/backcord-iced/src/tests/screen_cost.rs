//! What each main screen has the graphics card draw, measured rather than
//! checked: layers, boxes, pictures and texts, how many times over they fill
//! the window, how much of that solid boxes hide, how much is left for the card
//! to fill without what the renderer leaves out, the pictures uploaded, what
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
    Background, Event, Point, Rectangle, Size, Transformation,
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
use iced_wgpu::covered::{Shown, shown};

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
    /// How much of the window the card fills, as many times over as it does:
    /// `filled` but where the renderer leaves out what's hidden.
    drawn: f32,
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

/// Where a layer is drawn, and each of its boxes' number among the solid
/// ones the graphics card gets.
struct Cut {
    shown: Shown,
    solids: Vec<Option<usize>>,
}

impl Cut {
    /// The places its box `quad` is drawn in.
    fn places(&self, quad: usize) -> &[Rectangle<u32>] {
        let solid = self.solids[quad];
        let mut grounds = self.shown.grounds.iter();
        match grounds.find(|ground| Some(ground.solid) == solid) {
            Some(ground) => &ground.places,
            None => &self.shown.places,
        }
    }
}

/// Where the renderer on the graphics card draws each of `layers`.
fn cuts(layers: &[iced_tiny_skia::Layer], window: Size) -> Vec<Cut> {
    use iced::advanced::graphics::Layer as _;
    let (drawn, solids): (Vec<_>, Vec<_>) = layers
        .iter()
        .map(|layer| {
            let mut drawn = iced_wgpu::Layer::with_bounds(layer.bounds);
            let mut solids = Vec::new();
            for (quad, background) in &layer.quads {
                let [before, _] = drawn.quads.get_mut().place();
                drawn.draw_quad(*quad, *background, Transformation::IDENTITY);
                let [after, _] = drawn.quads.get_mut().place();
                solids.push((after > before).then_some(before));
            }
            (drawn, solids)
        })
        .unzip();
    let size = Size::new(window.width as u32, window.height as u32);
    let shown = shown(drawn.iter(), size, 1.0);
    let cuts = shown.into_iter().zip(solids);
    cuts.map(|(shown, solids)| Cut { shown, solids }).collect()
}

/// How much of `bounds` is in `places`.
fn within(bounds: Option<Rectangle>, places: &[Rectangle<u32>]) -> f32 {
    let Some(bounds) = bounds else { return 0.0 };
    let seen = places
        .iter()
        .filter_map(|place| Rectangle::<f32>::from(*place).intersection(&bounds));
    seen.map(|seen| seen.area()).sum()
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
            drawn: 0.0,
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
        for (layer, cut) in layers.iter().zip(cuts(layers, window)) {
            let Some(shown) = layer.bounds.intersection(&Rectangle::with_size(window)) else {
                continue;
            };
            let places = &cut.shown.places;
            let before = (seen.boxes, seen.pictures, seen.texts);
            for (at, (quad, background)) in layer.quads.iter().enumerate() {
                let shows = hash(format!("{quad:?}{background:?}"));
                let bounds = quad.bounds.intersection(&shown);
                seen.drawn += within(bounds, cut.places(at));
                let drawn = seen.fills(bounds, shows, hides(quad, background));
                seen.boxes += usize::from(drawn);
            }
            for image in &layer.images {
                let bounds = image.bounds().intersection(&shown);
                seen.drawn += within(bounds, places);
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
                    seen.drawn += within(bounds, places);
                    seen.texts += usize::from(seen.fills(bounds, shows, false));
                }
            }
            seen.layers += usize::from(before != (seen.boxes, seen.pictures, seen.texts));
        }
        seen.bytes = sizes.values().sum();
        seen.drawn /= window.width * window.height;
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

    /// What the screen comes to, or why it couldn't be measured.
    fn measures(&mut self, app: &mut App, name: &'static str) -> Result<Screen, String> {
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
            .map_err(|why| format!("{name} never rests: {why}"))?;
        // A chat is at its end, a page at its start.
        let scrolled = self.scrolls(app, 4.0).or_else(|| self.scrolls(app, -4.0));
        Ok(Screen {
            name,
            seen,
            moving,
            scrolled,
        })
    }
}

#[test]
#[ignore = "measures what each screen draws; run it by name with --ignored --nocapture"]
fn screen_cost() {
    let mut guard = Guard::new();
    let mut measured = Vec::new();

    let (mut app, _folder) = moving();
    gifs(&mut app);
    measured.push(guard.measures(&mut app, "A channel with GIFs"));
    let _ = app.update(Message::OpenPicker(
        crate::picker::Target::Composer,
        crate::picker::Tab::Emoji,
    ));
    measured.push(guard.measures(&mut app, "The emoji picker"));

    let (mut app, _folder) = moving();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    let _ = app.sync();
    gifs(&mut app);
    measured.push(guard.measures(&mut app, "A DM"));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let _ = app.sync();
    measured.push(guard.measures(&mut app, "Friends"));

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
        measured.push(guard.measures(&mut app, name));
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
    measured.push(guard.measures(&mut app, "A call of nine"));

    let (mut app, _folder) = busy();
    animates(&mut app);
    measured.push(guard.measures(&mut app, "A busy account's channel"));

    // One that can't be measured leaves the others their lines.
    let (mut screens, mut wrong) = (Vec::new(), Vec::new());
    for screen in measured {
        match screen {
            Ok(screen) => screens.push(screen),
            Err(why) => wrong.push(why),
        }
    }
    // The most pixels first: they're what the card's time goes by.
    screens.sort_by(|a, b| b.seen.filled().0.total_cmp(&a.seen.filled().0));
    println!(
        "{:<26} {:>6} {:>6} {:>8} {:>6} {:>7} {:>7} {:>7} {:>8} {:>18} {:>17}",
        "screen",
        "layers",
        "boxes",
        "pictures",
        "texts",
        "filled",
        "hidden",
        "drawn",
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
            "{:<26} {:>6} {:>6} {:>8} {:>6} {filled:>7.2} {hidden:>7.2} {:>7.2} {:>8.2} \
             {:>18} {scrolled:>17}",
            screen.name,
            seen.layers,
            seen.boxes,
            seen.pictures,
            seen.texts,
            seen.drawn,
            seen.bytes as f32 / 1_048_576.0,
            format!("{painted}/{shapes}/{given}"),
        );
        // Less than the window once over is no fault: where nothing is drawn
        // it shows the colour it's cleared to (`App::window_style`).
        if seen.boxes == 0 || filled <= 0.0 {
            wrong.push(format!("{} draws nothing", screen.name));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What shows at every `step`th pixel of the window, across and down, as the
/// things drawn there that nothing hides: all the `layers`, or with `cuts`
/// only where the graphics card draws them.
fn pixels(
    layers: &[iced_tiny_skia::Layer],
    cuts: Option<&[Cut]>,
    window: Size,
    step: usize,
) -> Vec<u64> {
    let (across, down) = (window.width as usize, window.height as usize);
    let mut all = vec![0_u64; across.div_ceil(step) * down.div_ceil(step)];
    let mut number = 0_u64;
    // What fills up to `reach` leaves of what was there where `hides`.
    let mut draw = |reach: Rectangle,
                    places: Option<&[Rectangle<u32>]>,
                    hides: &dyn Fn(Rectangle) -> bool| {
        number += 1;
        let from = |edge: f32| (edge.max(0.0) as usize).next_multiple_of(step);
        let to = |edge: f32, most: usize| (edge.ceil().max(0.0) as usize).min(most);
        for y in (from(reach.y)..to(reach.y + reach.height, down)).step_by(step) {
            for x in (from(reach.x)..to(reach.x + reach.width, across)).step_by(step) {
                let drawn = places.is_none_or(|places| {
                    places.iter().any(|place| {
                        (place.x..place.x + place.width).contains(&(x as u32))
                            && (place.y..place.y + place.height).contains(&(y as u32))
                    })
                });
                if drawn {
                    let at = Rectangle::new(Point::new(x as f32, y as f32), Size::new(1.0, 1.0));
                    let pixel = &mut all[y / step * across.div_ceil(step) + x / step];
                    let under = if hides(at) { 0 } else { *pixel };
                    *pixel = (under ^ number)
                        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        .rotate_left(23);
                }
            }
        }
    };
    for (index, layer) in layers.iter().enumerate() {
        let cut = cuts.map(|cuts| &cuts[index]);
        let places = cut.map(|cut| cut.shown.places.as_slice());
        // Whole pixels, as the card cuts it.
        let edges = layer.bounds.intersection(&Rectangle::with_size(window));
        let Some(edges) = edges.and_then(Rectangle::snap).map(Rectangle::<f32>::from) else {
            continue;
        };
        let nothing = |_: Rectangle| false;
        for (at, (quad, background)) in layer.quads.iter().enumerate() {
            let places = cut.map(|cut| cut.places(at));
            let around = quad.shadow.blur_radius
                + quad.shadow.offset.x.abs().max(quad.shadow.offset.y.abs())
                + 1.0;
            let reach = quad.bounds.expand(around).intersection(&edges);
            let solid =
                hides(quad, background) && (quad.border.width <= 0.0 || quad.border.color.a >= 1.0);
            draw(reach.unwrap_or_default(), places, &|pixel| {
                solid && in_arcs(pixel, quad)
            });
        }
        let images = layer.images.iter().map(|image| Some(image.bounds()));
        let texts = layer.text.iter().flat_map(|item| {
            let moved = item.transformation();
            let texts = item.as_slice().iter();
            texts.map(move |text| text.visible_bounds().map(|bounds| bounds * moved))
        });
        for bounds in images.chain(texts) {
            let reach = bounds.and_then(|bounds| bounds.expand(2.0).intersection(&edges));
            draw(reach.unwrap_or_default(), places, &nothing);
        }
    }
    all
}

/// Whether all of `pixel` is in `quad`, whose edges are on whole pixels if it
/// snaps, and within the arcs of its corners.
fn in_arcs(pixel: Rectangle, quad: &Quad) -> bool {
    let edge = |at: f32| if quad.snap { at.round() } else { at };
    let bounds = quad.bounds;
    let (left, top) = (edge(bounds.x), edge(bounds.y));
    let (right, bottom) = (
        edge(bounds.x + bounds.width),
        edge(bounds.y + bounds.height),
    );
    let [top_left, top_right, bottom_right, bottom_left] = <[f32; 4]>::from(quad.border.radius);
    let middle = Point::new(pixel.x + 0.5, pixel.y + 0.5);
    // Half a pixel within the arc, the shader's edge is all there.
    let past = |radius: f32, x: f32, y: f32| {
        let radius = radius.min(bounds.width.min(bounds.height) / 2.0);
        let (x, y) = (radius - x, radius - y);
        x <= 0.0 || y <= 0.0 || x.hypot(y) <= radius - 0.499
    };
    let (from_left, from_top) = (middle.x - left, middle.y - top);
    let (from_right, from_bottom) = (right - middle.x, bottom - middle.y);
    [from_left, from_top, from_right, from_bottom]
        .into_iter()
        .all(|far| far >= 0.499)
        && past(top_left, from_left, from_top)
        && past(top_right, from_right, from_top)
        && past(bottom_right, from_right, from_bottom)
        && past(bottom_left, from_left, from_bottom)
}

impl Guard {
    /// The pixels that show other than they should, where the last frame's
    /// layers are drawn only where the card draws them; and how many times
    /// over that and all of them fill the window.
    fn left_out(&mut self, window: Size, step: usize) -> (usize, f32, f32) {
        let iced::Renderer::Secondary(drawn) = &mut self.renderer else {
            panic!("the tests draw on the CPU");
        };
        let layers = drawn.layers();
        let cuts = cuts(layers, window);
        let whole = pixels(layers, None, window, step);
        let cut = pixels(layers, Some(&cuts), window, step);
        let other = whole.iter().zip(&cut).filter(|(whole, cut)| whole != cut);
        let seen = Seen::of(layers, window);
        (other.count(), seen.drawn, seen.filled().0)
    }
}

/// Settings' card hides most of the window: the graphics card fills far less
/// than all that's there, and every pixel shows what it did, on each page.
#[test]
fn what_settings_hide_is_left_out_and_every_pixel_stays() {
    let (mut app, _folder) = moving();
    let mut guard = Guard::new();
    let window: Size = app.shell.frame;
    for section in [
        Section::Messages,
        Section::Appearance,
        Section::Voice,
        Section::Performance,
        Section::Extras,
    ] {
        let _ = app.update(Message::Settings(crate::settings::Event::Open(section)));
        let _ = app.sync();
        let (other, drawn, filled) = guard
            .rested(&mut app, |guard, ui, now| {
                guard.whole(ui, now);
                guard.left_out(window, 1)
            })
            .unwrap_or_else(|why| panic!("{section:?}: {why}"));
        assert_eq!(other, 0, "{section:?}'s pixels");
        assert!(drawn + 2.0 < filled, "{section:?}: {drawn} of {filled}");
    }
}

/// As Settings come in and go, each frame has all that shows of the window
/// behind, the first of them too.
#[test]
fn settings_open_and_close_with_the_window_whole_behind() {
    let (mut app, _folder) = moving();
    let mut guard = Guard::new();
    let window: Size = app.shell.frame;
    let mut cache = Cache::default();
    let mut frames = |app: &mut App| -> Vec<f32> {
        let mut left_out = Vec::new();
        for frame in 0..24 {
            let last = std::mem::take(&mut cache);
            let mut ui = UserInterface::build(app.view(), window, last, &mut guard.renderer);
            let messages = guard.whole(&mut ui, Instant::now()).messages;
            let (other, drawn, filled) = guard.left_out(window, 3);
            assert_eq!(other, 0, "frame {frame}");
            left_out.push(filled - drawn);
            cache = ui.into_cache();
            for message in messages {
                let _ = app.update(message);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        left_out
    };
    frames(&mut app);
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        Section::Messages,
    )));
    let opening = frames(&mut app);
    assert!(opening[23] > 2.0, "open, the card hides it: {opening:?}");
    let _ = app.update(Message::Settings(crate::settings::Event::Close));
    let closing = frames(&mut app);
    assert!(closing[23] < 1.0, "gone, nothing does: {closing:?}");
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
