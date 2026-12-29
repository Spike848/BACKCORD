//! A hunter of flickers: plays what moves frame by frame at 60 and at 144 Hz,
//! on a clock it steps itself ([`motion::hold_time`]), and looks at the pixels
//! the CPU renderer draws. It fails when
//!
//! - a frame is empty between two that aren't, or something was there and
//!   there will be;
//! - the brightness of the window or of a part of it, or the place of what's
//!   on it, jumps and is back within [`BLINK`];
//! - the first frame is neither what showed before nor what comes, the last
//!   is reached with a jump, or what's left isn't the still look.
//!
//! What it plays: the kit's animations with Phoenix animations on, each by
//! itself ([`the_kits_animations_never_flicker`] has the list), then the window
//! going to another channel, to a DM and Friends, Settings opening, changing
//! page and closing, a profile card, and the large camera and the whole call
//! going over the screen and back. Not played: what repeats without end (GIFs,
//! typing dots, a camera's placeholder, flames, snow), whose frames are meant
//! to differ, what follows the hand (dragged rows and tiles, scrolling), an
//! icon's own frames ([`motion::play`]), and what the GPU's shaders or Windows
//! draw.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use backcord_core::application::{Action, DmScreen, Navigation};
use iced::{
    Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        clipboard,
        image::Handle,
        renderer::{Headless as _, Style},
    },
    mouse,
    widget::{Space, column, container, stack},
    window,
};
use iced_runtime::user_interface::{Cache, UserInterface};

use super::{CORNERS_LOCK, calls::in_call, change, preview};
use crate::{
    app::{App, Message},
    call::{Event as Call, Focus, flight::of_window},
    settings::Section,
    widgets::{
        blend::Blend,
        come::{self, Arrivals, How, Under},
        flight::Phase,
        ghost::{self, Leave},
        motion::{self, Kind, Open, Placed},
        rail_motion,
        tile_motion::{self, Leaving, Way},
        turn, unroll,
        veil::Veil,
    },
};

/// How many frames a second it plays at.
const RATES: [u32; 2] = [60, 144];
/// What's back within this blinked.
const BLINK: Duration = Duration::from_millis(50);
/// The side of a square whose pixels are looked at as one.
const CELL: usize = 8;
/// How much two looks may differ and be the same: of the way from black to
/// white, over all the window.
const SAME: f32 = 0.006;
/// The most the window's brightness, one of its parts', and the middle of
/// what's on it may jump and come back: the last in parts of its size.
const WHOLE: f32 = 0.02;
const PART: f32 = 0.05;
const PLACE: f32 = 0.03;
/// How much of all that changes may change in a single frame, and in the last
/// that does.
const STEP: f32 = 0.6;
const LAST: f32 = 0.35;

/// The clock held still but for its steps, and everything that moves on:
/// both as they were once dropped.
struct Clock(Instant);

impl Clock {
    fn new() -> Self {
        let now = Instant::now();
        motion::hold_time(Some(now));
        motion::set_reduce_motion(false);
        motion::set_speed(motion::Speed::Normal);
        moves(true);
        Self(now)
    }

    fn step(&mut self, by: Duration) -> Instant {
        self.0 += by;
        motion::hold_time(Some(self.0));
        self.0
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        moves(false);
        motion::hold_time(None);
    }
}

fn moves(on: bool) {
    come::set_arrivals(on);
    motion::set_menus(on);
    motion::set_phoenix(on);
}

/// How a frame looks: each cell's brightness, from 0 to 1.
#[derive(Clone)]
struct Picture {
    cells: Vec<f32>,
    across: usize,
    /// How bright it is over all.
    mean: f32,
    /// How much is on it: how far its cells are from the mean.
    ink: f32,
    /// The middle of that, in parts of its width and height.
    middle: Option<(f32, f32)>,
}

impl Picture {
    fn new(pixels: &[u8], width: usize) -> Self {
        let height = pixels.len() / 4 / width;
        let (across, down) = (width.div_ceil(CELL), height.div_ceil(CELL));
        let mut cells = vec![0.0; across * down];
        let mut counts = vec![0.0_f32; across * down];
        for (at, pixel) in pixels.chunks_exact(4).enumerate() {
            let cell = (at / width) / CELL * across + (at % width) / CELL;
            let [red, green, blue] = [pixel[0], pixel[1], pixel[2]].map(f32::from);
            cells[cell] += (red * 0.299 + green * 0.587 + blue * 0.114) / 255.0;
            counts[cell] += 1.0;
        }
        for (cell, count) in cells.iter_mut().zip(counts) {
            *cell /= count.max(1.0);
        }
        let all = cells.len() as f32;
        let mean = cells.iter().sum::<f32>() / all;
        let (mut ink, mut x, mut y) = (0.0, 0.0, 0.0);
        for (at, cell) in cells.iter().enumerate() {
            let much = (cell - mean).abs();
            ink += much;
            x += much * (at % across) as f32 / across as f32;
            y += much * (at / across) as f32 / down as f32;
        }
        Self {
            across,
            mean,
            ink: ink / all,
            middle: (ink / all > 0.01).then(|| (x / ink, y / ink)),
            cells,
        }
    }

    /// How far it is from `other`, over all.
    fn from(&self, other: &Self) -> f32 {
        assert_eq!(self.cells.len(), other.cells.len(), "pictures of one size");
        let apart = self.cells.iter().zip(&other.cells);
        apart.map(|(one, other)| (one - other).abs()).sum::<f32>() / self.cells.len() as f32
    }

    /// How bright each of its sixteen parts is.
    fn parts(&self) -> [f32; 16] {
        let down = self.cells.len() / self.across;
        let mut parts = [(0.0, 0.0); 16];
        for (at, cell) in self.cells.iter().enumerate() {
            let (x, y) = (at % self.across, at / self.across);
            let part = &mut parts[y * 4 / down * 4 + x * 4 / self.across];
            *part = (part.0 + cell, part.1 + 1.0);
        }
        parts.map(|(sum, count)| sum / f32::max(count, 1.0))
    }
}

/// What an animation is held to.
#[derive(Clone, Copy)]
struct Rules {
    /// Something crosses the window: its parts brighten and darken as it
    /// goes by.
    crosses: bool,
    /// It goes more than its own size in a frame: no single one is too much.
    leaps: bool,
    /// The least that's on a frame, of what's on the emptier still one.
    least: f32,
    /// At rest it looks as it would with no animation at all.
    plain: bool,
}

const RULES: Rules = Rules {
    crosses: false,
    leaps: false,
    least: 0.5,
    plain: true,
};

/// Where `series` jumps by more than `by` and is back within `most` steps.
fn blinks(series: &[f32], most: usize, by: f32) -> Option<usize> {
    (1..series.len()).find(|&at| {
        let off = series[at] - series[at - 1];
        off.abs() > by
            && series[at + 1..]
                .iter()
                .take(most)
                .any(|after| (series[at] - after) * off.signum() > by)
    })
}

/// What was played: the still look before, the frames, the look they came to
/// rest at, and the one there is without animations.
struct Played {
    before: Picture,
    frames: Vec<Picture>,
    rest: Picture,
    plain: Picture,
}

/// What's wrong with it at `rate` frames a second.
fn judge(name: &str, rate: u32, played: &Played, rules: Rules) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut says = |why: String| wrong.push(format!("{name} at {rate} Hz: {why}"));
    let Played {
        before,
        frames,
        rest,
        plain,
    } = played;
    let all: Vec<&Picture> = std::iter::once(before)
        .chain(frames)
        .chain(std::iter::once(rest))
        .collect();

    let least = before.ink.min(rest.ink) * rules.least;
    if let Some(at) = all.iter().position(|frame| frame.ink < least) {
        let ink = all[at].ink;
        says(format!(
            "frame {at} is empty: {ink:.4} on it, not {least:.4}"
        ));
    }

    let most = (BLINK.as_secs_f32() * rate as f32).ceil() as usize;
    let means: Vec<f32> = all.iter().map(|frame| frame.mean).collect();
    if let Some(at) = blinks(&means, most, WHOLE) {
        says(format!("frame {at} blinks: {:?}", around(&means, at)));
    }
    if !rules.crosses {
        let parts: Vec<[f32; 16]> = all.iter().map(|frame| frame.parts()).collect();
        for part in 0..16 {
            let part_of: Vec<f32> = parts.iter().map(|parts| parts[part]).collect();
            if let Some(at) = blinks(&part_of, most, PART) {
                let seen = around(&part_of, at);
                says(format!("part {part} blinks in frame {at}: {seen:?}"));
            }
        }
    }
    // Something's place is known only while there's something.
    let middles: Option<Vec<(f32, f32)>> = all.iter().map(|frame| frame.middle).collect();
    if let Some(middles) = middles {
        let (x, y): (Vec<f32>, Vec<f32>) = middles.into_iter().unzip();
        for (way, series) in [("across", x), ("down", y)] {
            if let Some(at) = blinks(&series, most, PLACE) {
                let seen = around(&series, at);
                says(format!("it jumps {way} and back in frame {at}: {seen:?}"));
            }
        }
    }

    // How much changes at the most.
    let changes = all.iter().map(|frame| frame.from(before));
    let changes = changes.fold(0.0, f32::max);
    if let Some(first) = frames.first() {
        let off = first.from(before).min(first.from(rest));
        if off > changes * 0.75 + SAME {
            says(format!(
                "the first frame is far from both still looks: {off:.4} of {changes:.4}"
            ));
        }
    }
    let steps: Vec<f32> = all.windows(2).map(|two| two[1].from(two[0])).collect();
    if !rules.leaps {
        // The first may be a cut: what's new is there at once.
        for (at, step) in steps.iter().enumerate().skip(1) {
            if *step > changes * STEP + SAME {
                says(format!("frame {} leaps: {step:.4} of {changes:.4}", at + 1));
            }
        }
        let last = steps.iter().rposition(|step| *step > SAME);
        if let Some(at) = last.filter(|at| *at > 0) {
            let step = steps[at];
            if step > changes * LAST + SAME {
                says(format!(
                    "it ends with a jump in frame {}: {step:.4} of {changes:.4}",
                    at + 1
                ));
            }
        }
    }
    if rules.plain && rest.from(plain) > SAME {
        let off = rest.from(plain);
        says(format!(
            "it rests {off:.4} from its look without animations"
        ));
    }
    wrong
}

/// What's in `series` next to `at`, for a failure's words.
fn around(series: &[f32], at: usize) -> &[f32] {
    &series[at.saturating_sub(2)..(at + 5).min(series.len())]
}

/// A window drawn on the CPU, with nothing of a desktop round it.
struct Screen {
    renderer: iced::Renderer,
    cursor: mouse::Cursor,
}

type Ui<'a, M> = UserInterface<'a, M, Theme, iced::Renderer>;

impl Screen {
    fn new() -> Self {
        super::install_fonts();
        let made = iced::Renderer::new(Font::with_name("Fira Sans"), Pixels(16.0), None);
        Self {
            renderer: iced::futures::executor::block_on(made).expect("a renderer"),
            cursor: mouse::Cursor::Unavailable,
        }
    }

    /// Tells `view` of `events`: what it sends.
    fn tell<M>(&mut self, ui: &mut Ui<'_, M>, events: &[Event]) -> Vec<M> {
        let mut messages = Vec::new();
        let null = &mut clipboard::Null;
        let _ = ui.update(events, self.cursor, &mut self.renderer, null, &mut messages);
        messages
    }

    /// The frame of `view` at `now`, as pixels, and what it sent.
    fn frame<M>(
        &mut self,
        view: Element<'_, M>,
        size: Size,
        cache: &mut Cache,
        now: Instant,
    ) -> (Vec<u8>, Vec<M>) {
        let steady = CORNERS_LOCK.steady();
        let kept = std::mem::take(cache);
        let mut ui = UserInterface::build(view, size, kept, &mut self.renderer);
        let redraw = Event::Window(window::Event::RedrawRequested(now));
        let messages = self.tell(&mut ui, &[redraw]);
        let style = Style {
            text_color: Color::WHITE,
        };
        ui.draw(&mut self.renderer, &Theme::Dark, &style, self.cursor);
        *cache = ui.into_cache();
        let size = Size::new(size.width as u32, size.height as u32);
        let pixels = self.renderer.screenshot(size, 1.0, Color::BLACK);
        drop(steady);
        (pixels, messages)
    }
}

// ---------------------------------------------------------------------------
// The kit's animations

/// The window each of them is alone in.
const STAGE: Size = Size::new(320.0, 240.0);

const DARK: Color = Color::from_rgb(0.12, 0.12, 0.14);
const MID: Color = Color::from_rgb(0.42, 0.42, 0.46);
const LIGHT: Color = Color::from_rgb(0.86, 0.86, 0.9);

/// What the views keep from frame to frame, and whether what moves has been
/// asked to.
struct Kept {
    /// Another for each run: what's remembered of one is no other's.
    key: u64,
    kind: Kind,
    how: How,
    leave: Leave,
    turned: bool,
    /// What closes said it's gone.
    gone: bool,
    began: Instant,
    /// Since when it's turned.
    since: Option<Instant>,
    start: Cell<Option<Instant>>,
    leaves: Cell<Option<Instant>>,
    parts: Arrivals,
    placed: Cell<Placed>,
    leaving: Leaving,
    veil: Option<Veil>,
    pictures: [Handle; 2],
}

impl Kept {
    fn new(case: &Case) -> Self {
        thread_local! {
            static RUNS: Cell<u64> = const { Cell::new(1_000) };
        }
        let key = RUNS.get();
        RUNS.set(key + 1);
        let picture = |color: Color| {
            let [red, green, blue, alpha] = color.into_rgba8();
            Handle::from_rgba(32, 32, [red, green, blue, alpha].repeat(32 * 32))
        };
        Self {
            key,
            kind: case.kind,
            how: case.how,
            leave: case.leave,
            turned: false,
            gone: false,
            began: motion::moment(),
            since: None,
            start: Cell::default(),
            leaves: Cell::default(),
            parts: Arrivals::default(),
            placed: Cell::default(),
            leaving: Leaving::default(),
            veil: None,
            pictures: [picture(MID), picture(LIGHT)],
        }
    }

    /// The colour of what changes it.
    fn color(&self) -> Color {
        if self.turned { LIGHT } else { MID }
    }

    fn since(&self) -> Instant {
        self.since.expect("turned")
    }
}

type View = fn(&Kept) -> Element<'_, u32>;

/// One of the kit's animations.
struct Case {
    name: &'static str,
    kind: Kind,
    how: How,
    leave: Leave,
    rules: Rules,
    /// How long it's looked at, in ms.
    lasts: u64,
    /// The pointer comes onto the middle as it turns, and there's a press.
    pointed: bool,
    /// What's done before it comes to rest, and as it turns.
    first: fn(&mut Kept),
    turn: fn(&mut Kept),
    view: View,
}

fn case(name: &'static str, view: View) -> Case {
    Case {
        name,
        kind: Kind::Popup,
        how: How::Rise(8.0),
        leave: Leave::Fade,
        rules: RULES,
        lasts: 600,
        pointed: false,
        first: |_| {},
        turn: |_| {},
        view,
    }
}

impl Case {
    fn crosses(mut self) -> Self {
        self.rules.crosses = true;
        self.rules.leaps = true;
        self
    }

    /// At rest it stays as it moved to, as under the pointer.
    fn stays(mut self) -> Self {
        self.rules.plain = false;
        self
    }

    fn pointed(mut self) -> Self {
        self.pointed = true;
        self
    }

    fn lasts(mut self, ms: u64) -> Self {
        self.lasts = ms;
        self
    }

    fn turn(mut self, turn: fn(&mut Kept)) -> Self {
        self.turn = turn;
        self
    }

    fn named(&self) -> String {
        format!(
            "{} ({:?}, {:?}, {:?})",
            self.name, self.kind, self.how, self.leave
        )
    }

    fn play(&self, rate: u32) -> Played {
        let mut clock = Clock::new();
        ghost::forget();
        let mut screen = Screen::new();
        let mut cache = Cache::default();
        let mut kept = Kept::new(self);
        (self.first)(&mut kept);
        let frame = |kept: &mut Kept, cache: &mut Cache, screen: &mut Screen, now| {
            let view = ghost::host_over(ghost::host((self.view)(kept), false), false);
            let (pixels, messages) = screen.frame(view, STAGE, cache, now);
            kept.gone |= !messages.is_empty();
            Picture::new(&pixels, STAGE.width as usize)
        };
        for _ in 0..12 {
            let now = clock.step(Duration::from_millis(100));
            frame(&mut kept, &mut cache, &mut screen, now);
        }
        let now = clock.step(Duration::from_millis(100));
        let before = frame(&mut kept, &mut cache, &mut screen, now);
        if self.pointed {
            screen.cursor = mouse::Cursor::Available(Point::new(160.0, 120.0));
            let view = ghost::host_over(ghost::host((self.view)(&kept), false), false);
            let old = std::mem::take(&mut cache);
            let mut ui = UserInterface::build(view, STAGE, old, &mut screen.renderer);
            let left = mouse::Button::Left;
            screen.tell(
                &mut ui,
                &[
                    Event::Mouse(mouse::Event::ButtonPressed(left)),
                    Event::Mouse(mouse::Event::ButtonReleased(left)),
                ],
            );
            cache = ui.into_cache();
        }
        kept.turned = true;
        kept.since = Some(motion::moment());
        (self.turn)(&mut kept);
        let step = Duration::from_secs(1) / rate;
        let frames = (Duration::from_millis(self.lasts).as_secs_f32() * rate as f32) as u32;
        let frames = (0..frames).map(|_| {
            let now = clock.step(step);
            frame(&mut kept, &mut cache, &mut screen, now)
        });
        let frames = frames.collect();
        clock.step(Duration::from_secs(1));
        let now = clock.step(Duration::from_secs(1));
        frame(&mut kept, &mut cache, &mut screen, now);
        let now = clock.step(step);
        let rest = frame(&mut kept, &mut cache, &mut screen, now);
        // Another window, where nothing moves.
        moves(false);
        ghost::forget();
        let plain = frame(&mut kept, &mut Cache::default(), &mut screen, now);
        Played {
            before,
            frames,
            rest,
            plain,
        }
    }
}

/// A box of `color`.
fn bar<'a>(width: f32, height: f32, color: Color) -> Element<'a, u32> {
    container(Space::new().width(width).height(height))
        .style(move |_| container::Style::default().background(color))
        .into()
}

fn card<'a>() -> Element<'a, u32> {
    bar(140.0, 90.0, LIGHT)
}

fn room<'a>(width: f32, height: f32) -> Element<'a, u32> {
    Space::new().width(width).height(height).into()
}

/// `what` in the middle of the window's own ground.
fn page<'a>(what: impl Into<Element<'a, u32>>) -> Element<'a, u32> {
    container(what)
        .center(Length::Fill)
        .style(|_| container::Style::default().background(DARK))
        .into()
}

/// The window with something on it, and `layer` over it if there's one.
fn over(layer: Option<Element<'_, u32>>) -> Element<'_, u32> {
    let words = column![
        bar(200.0, 20.0, MID),
        bar(120.0, 20.0, MID),
        bar(240.0, 20.0, MID)
    ];
    let under = page(words.spacing(40));
    stack![under, layer.unwrap_or_else(|| Space::new().into())].into()
}

fn centred<'a>(what: impl Into<Element<'a, u32>>) -> Element<'a, u32> {
    container(what).center(Length::Fill).into()
}

/// A popup's card over the window it dims.
fn popup<'a>() -> Element<'a, u32> {
    let dimmed = Color {
        a: 0.6,
        ..Color::BLACK
    };
    motion::dim(centred(motion::grow(card())), dimmed)
}

fn popups() -> Vec<Case> {
    let opens = || {
        case("a popup opens (motion, dim, grow)", |kept| {
            let open = || motion::motion(popup(), &kept.start, Open::SHUT, kept.kind);
            over(kept.turned.then(open))
        })
    };
    let closes = || {
        case("a popup closes (leave)", |kept| {
            over(match (kept.turned, kept.gone) {
                (false, _) => {
                    let open = motion::motion(popup(), &kept.start, Open::SHUT, kept.kind);
                    Some(open)
                }
                (true, false) => Some(motion::leave(
                    popup(),
                    &kept.leaves,
                    Open::part(1.0),
                    0,
                    kept.kind,
                )),
                (true, true) => None,
            })
        })
    };
    let shuts = || {
        case("a popup shuts (shuts)", |kept| {
            let shuts = || ghost::shuts(popup(), "flicker", kept.key, kept.kind);
            over((!kept.turned).then(shuts))
        })
    };
    let shuts_over = || {
        case("a popup over all shuts (shuts_over)", |kept| {
            let shuts = || ghost::shuts_over(popup(), "flicker", kept.key, kept.kind);
            over((!kept.turned).then(shuts))
        })
    };
    let kinds = [
        Kind::Popup,
        Kind::Profile,
        Kind::Picture,
        Kind::Picker,
        Kind::Screen,
        Kind::Panel,
        Kind::Menu,
    ];
    let mut cases = Vec::new();
    for kind in kinds {
        for case in [opens(), closes(), shuts(), shuts_over()] {
            cases.push(Case { kind, ..case });
        }
    }
    cases.push(case("a dialog in a page (opens)", |kept| {
        over(kept.turned.then(|| motion::opens(popup(), Kind::Popup)))
    }));
    cases.push(case("a layer fading in (fade, grow_from)", |kept| {
        let grown = || motion::fade(centred(motion::grow_from(card(), 0.0, 0.0)));
        let open = || motion::motion(grown(), &kept.start, Open::SHUT, Kind::Picker);
        over(kept.turned.then(open))
    }));
    cases.push(case("a menu (pop)", |kept| {
        let menu = || centred(motion::pop(card(), kept.key, Some(Point::new(90.0, 75.0))));
        over(kept.turned.then(menu))
    }));
    cases.push(case("a tooltip (tip)", |kept| {
        over(kept.turned.then(|| centred(ghost::tip(card()))))
    }));
    cases
}

fn controls() -> Vec<Case> {
    vec![
        case("a ground (ground)", |kept| {
            page(motion::ground(room(140.0, 90.0), kept.color(), 8.0))
        }),
        case("a button under the pointer (lit)", |_| {
            page(motion::lit(
                room(140.0, 90.0),
                [MID, LIGHT, LIGHT],
                8.0,
                true,
            ))
        })
        .pointed()
        .stays(),
        case("a switch (toggle)", |kept| {
            let track = |ground| motion::Track {
                ground: [ground; 2],
                edge: ground,
                ink: Color::WHITE,
                knob: 40.0,
            };
            let tracks = [track(MID), track(DARK)];
            let switch = room(100.0, 50.0);
            page(motion::toggle(switch, kept.turned, true, tracks, 1))
        })
        .pointed(),
        case("a checkbox (tick)", |kept| {
            let mark = room(40.0, 40.0);
            page(motion::tick(mark, kept.turned, LIGHT, MID))
        })
        .pointed(),
        case("a tab's line (underline)", |kept| {
            page(motion::underline(room(160.0, 16.0), kept.turned, LIGHT))
        }),
        case("the choice chosen (thumb)", |kept| {
            let chosen = if kept.turned { 2 } else { 0 };
            let place = move |all: Size| {
                let one = Size::new(all.width / 3.0, all.height);
                Rectangle::new(Point::new(one.width * chosen as f32, 0.0), one)
            };
            let row = room(240.0, 60.0);
            page(motion::thumb(row, place, chosen, LIGHT, 6.0, 1))
        })
        .crosses(),
        case("a chevron (turning)", |kept| {
            page(turn::turning(kept.turned, &kept.pictures, 32.0, 1))
        }),
        case("a tile under the pointer (swell)", |_| {
            page(come::swell(card(), 1.05))
        })
        .pointed()
        .stays(),
    ]
}

/// Rows that differ from the ones it takes the place of.
fn rows(kept: &Kept) -> Element<'_, u32> {
    let wide = if kept.turned { 110.0 } else { 190.0 };
    let rows = column![
        bar(wide, 24.0, LIGHT),
        bar(300.0 - wide, 24.0, LIGHT),
        bar(wide, 24.0, LIGHT)
    ];
    let rows = container(rows.spacing(16)).width(220.0);
    rows.style(|_| container::Style::default().background(DARK))
        .into()
}

fn pages() -> Vec<Case> {
    vec![
        case("a page in another's place (enter)", |kept| {
            page(motion::enter(rows(kept), u64::from(kept.turned)))
        }),
        case("a dialog's next step (slide)", |kept| {
            page(motion::slide(rows(kept), u32::from(kept.turned)))
        })
        .crosses(),
        case("one under the next (swap)", |kept| {
            page(ghost::swap(rows(kept), u64::from(kept.turned)))
        }),
        case("a notice coming (arrive)", |kept| {
            let notice = || {
                let notice = motion::arrive(card(), kept.since(), None, 200.0);
                container(notice).align_right(Length::Fill).into()
            };
            over(kept.turned.then(notice))
        })
        .crosses(),
        case("a notice going (arrive)", |kept| {
            let close = Kind::Popup.timing().close;
            let there = kept
                .since
                .is_none_or(|since| motion::moment() < since + close);
            let notice = || {
                let notice = motion::arrive(card(), kept.began, kept.since, 200.0);
                container(notice).align_right(Length::Fill).into()
            };
            over(there.then(notice))
        })
        .crosses(),
        case("a stack at the window's foot (follow)", |kept| {
            let first = motion::follow(bar(140.0, 40.0, LIGHT), &kept.placed);
            let mut all = column![first].spacing(8);
            // The next slides in from the window's side, as in `notices.rs`:
            // there at once, it would lie over the one before.
            if kept.turned {
                let next = bar(140.0, 40.0, MID);
                all = all.push(motion::arrive(next, kept.since(), None, 156.0));
            }
            let foot = container(all).align_right(Length::Fill);
            over(Some(foot.align_bottom(Length::Fill).into()))
        })
        .crosses(),
        case("rows more or less (unroll)", |kept| {
            let more = if kept.turned { 120.0 } else { 30.0 };
            let rows = unroll::unroll(bar(200.0, more, MID), kept.turned);
            let all = column![rows, bar(200.0, 30.0, LIGHT)].spacing(8);
            page(container(all).height(200.0))
        })
        .crosses(),
        case("rows folded away (fold)", |kept| {
            let rows = unroll::fold(bar(200.0, 100.0, MID), !kept.turned, 1);
            let all = column![bar(200.0, 30.0, LIGHT), rows, bar(200.0, 30.0, LIGHT)];
            page(container(all).height(200.0))
        })
        .crosses(),
    ]
}

fn comings() -> Vec<Case> {
    let mut cases = Vec::new();
    for how in [
        How::Rise(8.0),
        How::Slide(24.0),
        How::Pop(0.6),
        How::Grow(0.9),
        How::Roll { up: true },
        How::Roll { up: false },
    ] {
        cases.push(Case {
            how,
            ..case("something coming in (enters)", |kept| {
                let comes = || centred(come::enters(card(), Some(&kept.start), kept.how));
                over(kept.turned.then(comes))
            })
        });
        cases.push(Case {
            how,
            ..case("something there for the first time (appear)", |kept| {
                over(kept.turned.then(|| centred(come::appear(card(), kept.how))))
            })
        });
    }
    for leave in [
        Leave::Fade,
        Leave::Sink(6.0),
        Leave::Slide(24.0),
        Leave::Into(Rectangle::new(
            Point::new(20.0, 20.0),
            Size::new(70.0, 45.0),
        )),
    ] {
        // Going into its place it passes over parts of the window, which
        // light up as it does; all else is looked at as for the others.
        let rules = Rules {
            crosses: matches!(leave, Leave::Into(_)),
            ..RULES
        };
        cases.push(Case {
            leave,
            rules,
            ..case("something going (leaves)", |kept| {
                let there = || {
                    let card = ghost::leaves(card(), "flicker", kept.key, 0, kept.leave);
                    centred(card)
                };
                over((!kept.turned).then(there))
            })
        });
    }
    cases.extend([
        case("a card's parts (Arrivals::part)", |kept| {
            let part = |at: u32| {
                let bar = bar(180.0, 30.0, LIGHT);
                kept.parts.part(bar, at, at, How::Rise(8.0))
            };
            let parts = || column![part(0), part(1), part(2), part(3)].spacing(8);
            over(kept.turned.then(|| centred(parts())))
        }),
        case(
            "what a card waited for (Arrivals::fill, bone, melts)",
            |kept| {
                let what: Element<'_, u32> = if kept.turned {
                    kept.parts.part(card(), 5, 5, How::Rise(8.0))
                } else {
                    kept.parts.bone(bar(140.0, 90.0, MID), 1)
                };
                page(kept.parts.melts(what))
            },
        )
        .turn(|kept| kept.parts.fill()),
        case("a card's ground (tint)", |kept| {
            let color = kept.color();
            let inside = come::tint(room(180.0, 120.0), [color; 2], MID, 0.0);
            let ground = container(inside);
            page(ground.style(move |_| container::Style::default().background(color)))
        }),
        case("a picture over what stood for it (reveal)", |kept| {
            page(if kept.turned {
                let under = Under {
                    ground: Some(MID),
                    ..Under::default()
                };
                come::reveal(card(), kept.key, Duration::ZERO, under)
            } else {
                bar(140.0, 90.0, MID)
            })
        }),
        case("one picture into the next (Blend)", |kept| {
            let which = usize::from(kept.turned);
            let size = Size::new(140.0, 90.0);
            let shown = (
                which as u64,
                kept.pictures[which].clone(),
                Rectangle::with_size(size),
            );
            page(Element::new(Blend::new(kept.key, Some(shown), size)))
        }),
        case("a theme's veil falling (Veil::falls)", veiled)
            .turn(|kept| kept.veil = Some(Veil::falls(MID)))
            .stays(),
        Case {
            first: |kept| kept.veil = Some(Veil::falls(MID)),
            ..case("a theme's veil lifting (Veil::lifts)", veiled)
                .turn(|kept| kept.veil = kept.veil.map(Veil::lifts))
                .stays()
        },
    ]);
    cases
}

fn veiled(kept: &Kept) -> Element<'_, u32> {
    crate::widgets::veil::veiled(over(None), kept.veil)
}

/// How far off its place a call's tile starts.
const AWAY: Way = Way {
    shift: Vector::new(-80.0, -40.0),
    scale: 0.6,
};

fn tiles() -> Vec<Case> {
    vec![
        case("a tile to its new place (glide)", |kept| {
            // Until it's turned its way hasn't begun.
            let ahead = Duration::from_secs(3_600);
            let since = kept.since.unwrap_or(kept.began + ahead);
            page(tile_motion::glide(card(), AWAY, since))
        })
        .crosses(),
        case("someone joining (join)", |kept| {
            over(
                kept.turned
                    .then(|| centred(tile_motion::join(card(), kept.since))),
            )
        }),
        case("someone leaving (leaves, left)", |kept| {
            let tile = || tile_motion::leaves(card(), &kept.leaving, "tile".to_owned());
            let there: Element<'_, u32> = if kept.turned {
                Space::new().into()
            } else {
                tile()
            };
            page(stack![tile_motion::left(&kept.leaving), there])
        })
        .turn(|kept| kept.leaving.go("tile", Way::HOME, motion::moment())),
        case("an emoji sent (rise)", |kept| {
            let rises = || {
                let emoji = container(bar(32.0, 32.0, LIGHT)).align_bottom(Length::Fill);
                let lasts = Duration::from_millis(1_000);
                centred(tile_motion::rise(emoji, kept.since(), lasts, 8.0))
            };
            over(kept.turned.then(rises))
        })
        .lasts(1_200),
    ]
}

fn rail() -> Vec<Case> {
    vec![
        case("a server under the pointer (Tile)", |_| {
            let tile = rail_motion::Tile {
                radius: 12.0,
                accent: LIGHT,
                bright: 1.0,
                into: false,
                knocked: None,
                held: false,
                picture: None,
                card: None,
            };
            page(tile.wrap(card()))
        })
        .lasts(1_200)
        .pointed()
        .stays(),
        case("a server to its new place (drift)", |kept| {
            let to = if kept.turned { 130.0 } else { 20.0 };
            let middle = Point::new(24.0, 24.0);
            let row = rail_motion::drift(20.0, to, middle).wrap(bar(48.0, 48.0, LIGHT));
            over(Some(container(row).padding([20.0, 100.0]).into()))
        })
        .lasts(1_200)
        .crosses(),
        case("a server gone from the rail (drift)", |kept| {
            let row = rail_motion::drift(20.0, 20.0, Point::new(24.0, 24.0));
            let row = row.shown(!kept.turned).wrap(bar(48.0, 48.0, LIGHT));
            over(Some(container(row).padding([20.0, 100.0]).into()))
        })
        .lasts(1_200),
        case("a folder's ground (stretch)", |kept| {
            let tall = if kept.turned { 180.0 } else { 60.0 };
            let ground = rail_motion::stretch((10.0, 10.0), (60.0, tall), true, LIGHT, 12.0);
            page(container(ground).width(100.0).height(200.0))
        })
        .lasts(1_200)
        .crosses(),
        case("a badge counting (bounce)", |kept| {
            page(rail_motion::bounce(card(), 1 + u64::from(kept.turned)))
        })
        .lasts(1_200),
    ]
}

#[track_caller]
fn none(wrong: &[String]) {
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Plays `cases` at each rate.
fn hunt(cases: Vec<Case>) -> Vec<String> {
    let mut wrong = Vec::new();
    for case in cases {
        let name = case.named();
        for rate in RATES {
            let played = case.play(rate);
            let found = judge(&name, rate, &played, case.rules);
            println!(
                "{name} at {rate} Hz: {} frames, {found:?}",
                played.frames.len()
            );
            wrong.extend(found);
        }
    }
    wrong
}

#[test]
fn popups_menus_and_tooltips_never_flicker() {
    none(&hunt(popups()));
}

#[test]
fn the_kits_animations_never_flicker() {
    none(&hunt(
        [controls(), pages(), tiles(), rail()]
            .into_iter()
            .flatten()
            .collect(),
    ));
}

#[test]
fn what_comes_and_goes_never_flickers() {
    none(&hunt(comings()));
}

// ---------------------------------------------------------------------------
// The window

/// The app in its window, on a screen that may be larger.
struct Window {
    clock: Clock,
    app: App,
    _folder: tempfile::TempDir,
    screen: Screen,
    cache: Cache,
    /// The window's own size, and the screen's and where the window is on it.
    home: Size,
    desk: Size,
    corner: (usize, usize),
}

impl Window {
    /// `app` with everything that moves on, come to rest.
    fn new((mut app, folder): (App, tempfile::TempDir)) -> Self {
        let clock = Clock::new();
        ghost::forget();
        let _ = app.sync();
        moves(true);
        let home = app.shell.frame;
        let mut window = Self {
            clock,
            app,
            _folder: folder,
            screen: Screen::new(),
            cache: Cache::default(),
            home,
            desk: home,
            corner: (0, 0),
        };
        window.rests();
        window
    }

    fn send(&mut self, message: Message) {
        let _ = self.app.update(message);
        self.follows();
    }

    /// The window does what the app asked of it: it takes the screen, or
    /// leaves it, and says where it is.
    fn follows(&mut self) {
        if let Some((Phase::Taking, _, step)) = of_window(&self.app).map(|flying| flying.at()) {
            let whole = |size: Size| [size.width as i32, size.height as i32];
            let place = crate::ScreenPlace {
                at: [self.corner.0 as i32, self.corner.1 as i32],
                client: whole(self.home),
                screen: whole(self.desk),
            };
            let placed = Call::FlightPlaced(step, Some(place));
            let _ = self.app.update(Message::Call(placed));
        }
        let size = if self.app.call.screen.is_some() {
            self.desk
        } else {
            self.home
        };
        let id = self.app.shell.window.expect("a window");
        if self.app.shell.frame != size {
            let sized = crate::shell::Event::ResizedIn(id, size);
            let _ = self.app.update(Message::Shell(sized));
        }
    }

    /// The next frame, `by` after the last: the screen as it's seen, black
    /// round the window.
    fn frame(&mut self, by: Duration) -> Picture {
        let now = self.clock.step(by);
        let size = self.app.shell.frame;
        let view = self.app.view();
        let (pixels, messages) = self.screen.frame(view, size, &mut self.cache, now);
        for message in messages {
            self.send(message);
        }
        let across = self.desk.width as usize;
        if size == self.desk {
            return Picture::new(&pixels, across);
        }
        let mut all = [0, 0, 0, 255].repeat(across * self.desk.height as usize);
        let line = size.width as usize * 4;
        for (row, pixels) in pixels.chunks_exact(line).enumerate() {
            let at = ((row + self.corner.1) * across + self.corner.0) * 4;
            all[at..at + line].copy_from_slice(pixels);
        }
        Picture::new(&all, across)
    }

    fn rests(&mut self) {
        for _ in 0..12 {
            self.frame(Duration::from_millis(200));
            // The pictures' threads have their turn.
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Plays what `act` begins for `ms`: what's wrong with it.
    fn plays(
        &mut self,
        name: &str,
        rate: u32,
        ms: u64,
        rules: Rules,
        act: impl FnOnce(&mut Self),
    ) -> Vec<String> {
        let step = Duration::from_secs(1) / rate;
        let before = self.frame(step);
        act(self);
        let frames = (Duration::from_millis(ms).as_secs_f32() * rate as f32) as u32;
        let frames: Vec<Picture> = (0..frames).map(|_| self.frame(step)).collect();
        self.rests();
        let rest = self.frame(step);
        moves(false);
        let kept = std::mem::take(&mut self.cache);
        let plain = self.frame(step);
        self.cache = kept;
        moves(true);
        self.rests();
        let played = Played {
            before,
            frames,
            rest,
            plain,
        };
        let found = judge(name, rate, &played, rules);
        println!("{name} at {rate} Hz: {found:?}");
        found
    }
}

/// How long the window's own changes are looked at, in ms.
const SCREENS: u64 = 400;

#[test]
fn going_from_one_place_to_another_never_flickers() {
    let mut wrong = Vec::new();
    for rate in RATES {
        let mut window = Window::new(preview());
        let state = window.app.client.state();
        let open = state.selected.clone();
        let other = state
            .rooms
            .iter()
            .find(|room| !room.voice && !room.direct && Some(&room.id) != open.as_ref())
            .map(|room| room.id.clone())
            .expect("another channel");
        wrong.extend(
            window.plays("another channel", rate, SCREENS, RULES, |window| {
                window.app.client.dispatch(Action::SelectRoom(other));
                let _ = window.app.sync();
            }),
        );
        wrong.extend(window.plays("a DM", rate, SCREENS, RULES, |window| {
            window
                .app
                .client
                .dispatch(Action::Navigate(Navigation::DirectMessages));
            window.send(Message::Side(crate::sidebar::Event::Select("riley".into())));
            let _ = window.app.sync();
        }));
        wrong.extend(window.plays("Friends", rate, SCREENS, RULES, |window| {
            window
                .app
                .client
                .dispatch(Action::OpenDmScreen(DmScreen::Friends));
            let _ = window.app.sync();
        }));
    }
    none(&wrong);
}

#[test]
fn settings_and_a_profile_card_never_flicker() {
    use crate::settings::Event as Settings;
    let mut wrong = Vec::new();
    for rate in RATES {
        let mut window = Window::new(preview());
        for (name, event) in [
            ("Settings opening", Settings::Open(Section::Messages)),
            ("Settings' next page", Settings::Open(Section::Appearance)),
            ("Settings closing", Settings::Close),
        ] {
            wrong.extend(window.plays(name, rate, SCREENS, RULES, |window| {
                window.send(Message::Settings(event));
                let _ = window.app.sync();
            }));
        }
        let members = window.app.client.state().members.iter().flatten();
        let riley = members
            .flat_map(|members| members.iter())
            .find(|member| member.name == "Riley")
            .map(|member| member.id.clone())
            .expect("Riley in the preview");
        wrong.extend(
            window.plays("a profile card", rate, SCREENS, RULES, |window| {
                let _ = window.app.open_card(riley, Point::new(400.0, 200.0));
            }),
        );
    }
    none(&wrong);
}

/// What the user saw: a camera shown over the whole screen, which flickered
/// for a split second as the window took the screen. The window is smaller
/// than the screen here, and in a corner of it, so a frame drawn for the
/// other size or from the other place is seen.
#[test]
fn a_camera_and_a_call_go_over_the_whole_screen_and_back_with_no_flicker() {
    let mut wrong = Vec::new();
    // Going back, only the tile is left on black for a moment.
    let grows = Rules {
        crosses: true,
        least: 0.3,
        ..RULES
    };
    let shrinks = Rules {
        least: 0.03,
        ..grows
    };
    for rate in RATES {
        let (mut app, folder, _) = in_call();
        change(&mut app, |state| {
            let mut bob = state.voice.participants[0].clone();
            bob.id = "preview-bob".into();
            bob.person = "bob".into();
            bob.local = false;
            state.voice.participants.push(bob);
        });
        app.call.focus = Some(Focus::Person("preview-bob".into()));
        let mut window = Window::new((app, folder));
        window.desk = Size::new(window.home.width + 160.0, window.home.height + 120.0);
        window.corner = (96, 64);
        window.rests();
        let whole = [
            ("the large camera", Call::Full as fn(bool) -> Call),
            ("the call", Call::Theatre),
        ];
        for (name, event) in whole {
            for (way, on, rules) in [("over the screen", true, grows), ("back", false, shrinks)] {
                let name = format!("{name} {way}");
                wrong.extend(window.plays(&name, rate, 900, rules, |window| {
                    window.send(Message::Call(event(on)));
                }));
                assert!(of_window(&window.app).is_none(), "{name} came to rest");
                assert_eq!(window.app.call.screen.is_some(), on, "{name}");
            }
        }
    }
    none(&wrong);
}

// ---------------------------------------------------------------------------
// The hunter itself

/// A look with a box of `bright` at `x`.
fn look(x: usize, bright: u8) -> Picture {
    let (width, height) = (160, 80);
    let mut pixels = [30, 30, 30, 255].repeat(width * height);
    for row in 24..56 {
        for column in x..x + 32 {
            let at = (row * width + column) * 4;
            pixels[at..at + 3].fill(bright);
        }
    }
    Picture::new(&pixels, width)
}

fn found(frames: Vec<Picture>) -> Vec<String> {
    let played = Played {
        before: look(16, 200),
        rest: look(96, 200),
        plain: look(96, 200),
        frames,
    };
    let rules = Rules {
        crosses: true,
        ..RULES
    };
    judge("a box", 60, &played, rules)
}

/// It sees what it's for, and nothing in a box that goes evenly from one
/// place to another.
#[test]
fn an_empty_frame_a_blink_and_a_jump_are_caught() {
    let even = || (3..=12).map(|step| look(step * 8, 200)).collect::<Vec<_>>();
    none(&found(even()));
    let with = |at: usize, frame: Picture| {
        let mut frames = even();
        frames[at] = frame;
        found(frames)
    };
    let caught = |wrong: Vec<String>, word: &str| {
        assert!(
            wrong.iter().any(|why| why.contains(word)),
            "{word}: {wrong:#?}"
        );
    };
    caught(with(5, look(0, 30)), "empty");
    caught(with(5, look(64, 90)), "blinks");
    caught(with(5, look(128, 200)), "jumps across");
    caught(with(0, look(56, 255)), "first frame");
    let mut late = even();
    late.truncate(2);
    caught(found(late), "leaps");
    let played = Played {
        before: look(16, 200),
        frames: even(),
        rest: look(96, 200),
        plain: look(96, 90),
    };
    caught(judge("a box", 60, &played, RULES), "without animations");
}
