//! The large tile, the call or a video popped out going over the whole screen
//! and back, in one move from its place (the kit's `flight`): when each part
//! of it starts, what the window is asked meanwhile, and that nothing asks
//! for a video at another size until it's over.
//!
//! [`super::Call::full`], [`super::Call::theatre`] and
//! [`super::popout::Popout::full`] say what's meant; what shows follows them
//! ([`follow`], after every update). Without animations, or with Reduce
//! motion, it's all done at once.

use std::{
    cell::Cell,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use backcord_iced_kit::{
    tile,
    widgets::{
        come::arrivals,
        flight::{self, Fit, Flight, Look, Path, Phase},
        motion::moment,
    },
};
use iced::{Color, Element, Point, Rectangle, Size, Task, Vector, window};

use super::{Event, stage};
use crate::{
    app::{App, Message},
    desktop::{ScreenPlace, desktop},
    video::Held,
};

/// The longest a part of it waits for the window or for a frame: past it,
/// it goes on as if it had come.
const LATE: Duration = Duration::from_millis(900);

/// What goes over the whole screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// The large tile.
    Tile,
    /// The call's tiles.
    Call,
    /// A video popped out, in its own window.
    Out,
}

/// One on its way.
#[derive(Debug)]
pub struct Flying {
    pub flight: Flight,
    /// Which part of which flight it is: a message about another is late.
    step: u32,
    what: What,
    window: window::Id,
    /// The window takes the screen for it, or leaves it after.
    switches: bool,
    /// Before it begins: the window's place was told, and the window was
    /// drawn as it was.
    placed: bool,
    drawn: bool,
    /// When it was asked for, for the log.
    asked: Instant,
    /// Videos stay made at the size they are for as long as it's kept,
    /// however it ends.
    _sizes: Held,
}

/// Where something went over the screen from.
#[derive(Clone, Copy, Debug)]
struct Home {
    path: Path,
    /// The stage it was on, in the window: its place and the tiles' room.
    stage: Option<(Point, Size)>,
    switched: bool,
}

/// The window's own flights.
#[derive(Debug, Default)]
pub struct Flights {
    now: Option<Flying>,
    /// What's over the whole screen, as last settled.
    over: Option<What>,
    tile: Option<Home>,
    call: Option<Home>,
    /// Where the stage was last drawn under the title bar, and the room its
    /// tiles had.
    pub stage_at: Cell<Rectangle>,
    pub stage_room: Cell<Size>,
}

fn next_step() -> u32 {
    static STEP: AtomicU32 = AtomicU32::new(0);
    STEP.fetch_add(1, Ordering::Relaxed)
}

impl Flying {
    fn new(flight: Flight, what: What, window: window::Id, switches: bool, sizes: Held) -> Self {
        Self {
            flight,
            step: next_step(),
            what,
            window,
            switches,
            placed: false,
            drawn: false,
            asked: Instant::now(),
            _sizes: sizes,
        }
    }

    fn enters(&self) -> bool {
        matches!(self.flight.phase(), Phase::Taking | Phase::Growing)
    }

    /// Another part of it begins, and ends late at the latest.
    fn stepped(&mut self) -> Task<Message> {
        self.step = next_step();
        late(self.step)
    }

    fn go(&mut self, phase: Phase) -> Task<Message> {
        self.flight.go(phase);
        self.stepped()
    }

    fn turn(&mut self, grows: bool) -> Task<Message> {
        self.flight.turn(grows, moment());
        self.stepped()
    }

    /// What it showed is gone: over black, the window goes back.
    fn lose(&mut self) -> Task<Message> {
        self.flight.path.home = Rectangle::default();
        self.flight.turn(false, moment());
        self.stepped()
    }

    fn done(&self) -> Message {
        Message::Call(Event::Flight(self.step))
    }
}

fn late(step: u32) -> Task<Message> {
    crate::after(LATE, Message::Call(Event::Flight(step)))
}

/// What's meant to be over the whole screen.
fn meant(app: &App) -> Option<What> {
    app.shell.window?;
    if stage::full_meant(app) {
        Some(What::Tile)
    } else {
        stage::theatre_meant(app).then_some(What::Call)
    }
}

/// Whether `what` is drawn over the window while it flies; none while it
/// doesn't, when what's meant is what shows.
pub fn shows(app: &App, what: What) -> Option<bool> {
    let flying = app.call.flights.now.as_ref()?;
    (flying.what == what).then(|| flying.flight.up())
}

/// Whether videos stay asked for as they are: something flies, or is about
/// to.
pub fn holds(app: &App) -> bool {
    let flights = &app.call.flights;
    flights.now.is_some()
        || app
            .call
            .popouts
            .iter()
            .any(|popout| popout.flight.is_some())
        || arrivals() && app.shell.window.is_some() && meant(app) != flights.over
}

/// Whether the window's size is the screen's for the call, or on its way
/// there or back: never one to keep.
pub fn switching(app: &App) -> bool {
    app.call.screen.is_some_and(|(_, already)| !already)
        || app
            .call
            .flights
            .now
            .as_ref()
            .is_some_and(|flying| flying.switches && flying.flight.up())
}

/// After every update: what's meant to be over the screen goes there or
/// comes back, from wherever it is.
pub fn follow(app: &mut App) -> Task<Message> {
    let outs = follow_popouts(app);
    let main = follow_window(app);
    Task::batch([outs, main])
}

fn follow_window(app: &mut App) -> Task<Message> {
    let id = match app.shell.window {
        Some(id) if arrivals() => id,
        _ => return at_once(app),
    };
    if let Some(flying) = &app.call.flights.now {
        if flying.window == id {
            return steer(app);
        }
        // That window is gone, and what it covered with it.
        app.call.flights.now = None;
        app.call.flights.over = None;
        release(app);
    }
    let (was, meant) = (app.call.flights.over, meant(app));
    match (was, meant) {
        _ if was == meant => Task::none(),
        (Some(What::Tile), Some(What::Call)) => leave(app, What::Tile, id),
        (_, Some(what)) => enter(app, what, id),
        (Some(what), None) => leave(app, what, id),
        (None, None) => Task::none(),
    }
}

/// Without a move: the window alone changes.
fn at_once(app: &mut App) -> Task<Message> {
    let flew = app.call.flights.now.take().is_some();
    app.call.flights.over = meant(app);
    if flew {
        release(app);
    }
    let window = app.shell.window;
    let wanted = window.filter(|_| meant(app).is_some());
    match (app.call.screen, wanted) {
        (Some((made, _)), Some(id)) if made == id => Task::none(),
        (None, None) => Task::none(),
        (_, Some(id)) => cover(app, id, false),
        (Some((made, _)), None) if window == Some(made) => uncover(app, false),
        (Some(_), None) => {
            app.call.screen = None;
            app.call.screen_maximized = false;
            Task::none()
        }
    }
}

/// The window takes the screen; one the desktop made full screen before
/// stays so.
fn cover(app: &mut App, id: window::Id, softly: bool) -> Task<Message> {
    let already = app.shell.full_screen;
    app.call.screen = Some((id, already));
    // Over the taskbar: kept on top while it has the keys (see
    // `App::shell_event`), so the taskbar can't draw into it.
    let on_top = window::Level::AlwaysOnTop;
    app.call.screen_maximized = !already && app.shell.maximized;
    if already {
        return window::set_level(id, on_top);
    }
    let full = take_screen(id, on_top, softly);
    // A maximized window without the desktop's title bar keeps to the room
    // the taskbar leaves: where the desktop doesn't see to it, it's restored
    // first.
    if app.call.screen_maximized && !desktop().covers_screens() {
        window::maximize(id, false).chain(full)
    } else {
        full
    }
}

/// The window [`cover`] put over the screen goes back as it was.
fn uncover(app: &mut App, softly: bool) -> Task<Message> {
    let Some((id, already)) = app.call.screen.take() else {
        return Task::none();
    };
    let maximized = std::mem::take(&mut app.call.screen_maximized);
    let level = window::Level::Normal;
    if already {
        return window::set_level(id, level);
    }
    let windowed = leave_screen(id, level, softly);
    if maximized && !desktop().covers_screens() {
        windowed.chain(window::maximize(id, true))
    } else {
        windowed
    }
}

/// At `level` first: put on top after, the window would be over the still
/// picture that covers its change.
fn take_screen(id: window::Id, level: window::Level, softly: bool) -> Task<Message> {
    window::set_level(id, level)
        .chain(window::run(id, move |window| desktop().cover_screen(window, softly)).discard())
        .chain(window::set_mode(id, window::Mode::Fullscreen))
}

/// Off the top only once the still picture is there: before it, the taskbar
/// would come over what the window shows.
fn leave_screen(id: window::Id, level: window::Level, softly: bool) -> Task<Message> {
    window::run(id, move |window| desktop().leave_screen(window, softly))
        .discard()
        .chain(window::set_level(id, level))
        .chain(window::set_mode(id, window::Mode::Windowed))
        .chain(window::run(id, |window| desktop().uncover_screen(window)).discard())
}

/// Nothing flies: videos are asked for at the size they show at now.
fn release(app: &mut App) {
    desktop().lift_curtain();
    stage::place_videos(app);
}

/// What flies follows what's meant now: it turns back from where it is.
fn steer(app: &mut App) -> Task<Message> {
    let (full, theatre) = (stage::full_meant(app), stage::theatre_meant(app));
    let voice = app.client.state().voice.active();
    let tile = voice && stage::large_shown(app);
    let call = voice && stage::theatre_room(app);
    let Some(flying) = &mut app.call.flights.now else {
        return Task::none();
    };
    let (wanted, there) = match flying.what {
        What::Tile => (full, tile),
        What::Call | What::Out => (theatre, call),
    };
    match flying.flight.phase() {
        Phase::Taking if !wanted => {
            // Nothing changed yet.
            app.call.flights.now = None;
            release(app);
            Task::none()
        }
        Phase::Growing | Phase::Shrinking
            if !there && flying.flight.path.home != Rectangle::default() =>
        {
            flying.lose()
        }
        Phase::Growing if !wanted => flying.turn(false),
        Phase::Shrinking if wanted && there => flying.turn(true),
        _ => Task::none(),
    }
}

/// How `what` fits the room it has on its way.
fn fit(app: &App, what: What) -> Fit {
    if what == What::Call {
        return Fit::Within;
    }
    stage::large_key(app).map_or(Fit::Cover, |key| shape(app, &key))
}

/// The shape of `key`'s picture, as it shows: whole. Zoomed by the wheel, or
/// with none yet, it fills its room.
fn shape(app: &App, key: &str) -> Fit {
    let stream = key.starts_with("stream:");
    let camera = !stream && key != stage::OWN_SCREEN;
    match app.video.frame(key) {
        Some((_, (width, height))) if width > 0 && height > 0 && !app.video.zoomed(key) => {
            let own = width as f32 / height as f32;
            Fit::Shape(crate::sound_extras::crop(&app.layout.prefs, stream, camera).unwrap_or(own))
        }
        _ => Fit::Cover,
    }
}

/// The middle of a window of `size`: what has no place in it grows from there.
fn middle(size: Size) -> Rectangle {
    Rectangle::new(
        Point::new(size.width * 0.025, size.height * 0.025),
        Size::new(size.width * 0.95, size.height * 0.95),
    )
}

fn radius(what: What) -> f32 {
    if what == What::Tile {
        backcord_iced_kit::renderer::corner(tile::RADIUS, tile::RADIUS * 2.0)
    } else {
        0.0
    }
}

/// Has the flight of `what`, not begun yet, start from where that's drawn
/// now, gliding to another place perhaps, and keeps that for the way back.
fn keep_home(app: &mut App, what: What) {
    let below_bar = Vector::new(0.0, crate::window_bar::bar_height(app));
    let stage = stage::theatre_room(app).then(|| app.call.flights.stage_at.get() + below_bar);
    let home = match (what, stage) {
        (What::Tile, Some(stage)) => stage::large_place(app)
            .map(|place| place + (stage.position() - Point::ORIGIN))
            .map(|place| place - Vector::new(0.0, app.call.scrolled)),
        (What::Tile, None) => {
            stage::corner_place(app).map(|_| crate::call::corner::placed(app) + below_bar)
        }
        (_, stage) => stage,
    }
    .filter(|home| home.width >= 1.0 && home.height >= 1.0);
    let room = app.call.flights.stage_room.get();
    let flights = &mut app.call.flights;
    let Some(flying) = &mut flights.now else {
        return;
    };
    let path = &mut flying.flight.path;
    path.home = home.unwrap_or(middle(path.window));
    let kept = Some(Home {
        path: *path,
        stage: stage.map(|stage| (stage.position(), room)),
        switched: flying.switches,
    });
    if what == What::Tile {
        flights.tile = kept;
    } else {
        flights.call = kept;
    }
}

/// Asks where window `id`, of size `frame`, is on its screen, while it's drawn
/// as it is: the answer's there by the time it was. Where the desktop doesn't
/// tell, it's taken to be in the middle of its monitor.
fn ask_place(id: window::Id, step: u32, frame: Size) -> Task<Message> {
    let told = move |place| Message::Call(Event::FlightPlaced(step, place));
    window::run(id, |window| desktop().screen_place(window)).then(move |place| {
        if place.is_some() {
            return Task::done(told(place));
        }
        window::monitor_size(id)
            .map(move |screen| told(screen.map(|screen| centred(frame, screen))))
    })
}

/// A window of `frame` in the middle of `screen`, in the same units.
fn centred(frame: Size, screen: Size) -> ScreenPlace {
    let whole = |size: Size| [size.width.round() as i32, size.height.round() as i32];
    let (client, screen) = (whole(frame), whole(screen));
    ScreenPlace {
        at: [(screen[0] - client[0]) / 2, (screen[1] - client[1]) / 2],
        client,
        screen,
    }
}

/// `what` leaves its place for the whole screen.
fn enter(app: &mut App, what: What, id: window::Id) -> Task<Message> {
    let frame = app.shell.frame;
    let switches = app.call.flights.over.is_none() && !app.shell.full_screen;
    let path = Path {
        home: middle(frame),
        window: frame,
        // Told as its place is, where the window's to change.
        screen: (!switches).then_some(frame),
        offset: Vector::ZERO,
        fit: fit(app, what),
        radius: radius(what),
    };
    // From here the window shows as it was, and its places are those.
    let flying = Flying::new(Flight::new(path), what, id, switches, app.video.hold());
    let step = flying.step;
    app.call.flights.now = Some(flying);
    keep_home(app, what);
    if switches {
        return Task::batch([ask_place(id, step, frame), late(step)]);
    }
    if app.call.flights.over.is_some() {
        return late(step);
    }
    // The desktop had the window full screen: it only goes on top.
    Task::batch([cover(app, id, false), late(step)])
}

/// `what` leaves the whole screen for its place.
fn leave(app: &mut App, what: What, id: window::Id) -> Task<Message> {
    let back = meant(app).is_none();
    let switches = back && app.call.screen.is_some_and(|(_, already)| !already);
    let flights = &app.call.flights;
    let own = if what == What::Tile {
        flights.tile
    } else {
        flights.call
    };
    // Over the call full screen, the tile goes back to the window the call
    // came from when both leave.
    let from = [own, flights.call]
        .into_iter()
        .flatten()
        .find(|home| home.switched == switches);
    if switches && from.is_none() {
        return at_once(app);
    }
    let frame = app.shell.frame;
    let mut path = from.map_or(
        Path {
            home: middle(frame),
            window: frame,
            screen: Some(frame),
            offset: Vector::ZERO,
            fit: Fit::Cover,
            radius: 0.0,
        },
        |home| home.path,
    );
    path.fit = fit(app, what);
    path.radius = radius(what);
    if let Some((corner, room)) = from.and_then(|home| home.stage) {
        let place = if what == What::Tile {
            // People came or went since: its place among those there now.
            stage::large_back(app, room)
        } else {
            Some(Rectangle::with_size(room))
        };
        path.home = place.map_or(middle(path.window), |place| {
            place + (corner - Point::ORIGIN)
        });
    }
    let voice = app.client.state().voice.active();
    let there = voice
        && match what {
            What::Tile => stage::large_shown(app),
            What::Call | What::Out => stage::theatre_room(app),
        };
    let mut flying = Flying::new(
        Flight::leaving(path, moment()),
        what,
        id,
        switches,
        app.video.hold(),
    );
    let mut lost = Task::none();
    if !there {
        lost = flying.lose();
    }
    let step = flying.step;
    app.call.flights.now = Some(flying);
    let next = if there { late(step) } else { lost };
    if back && !switches {
        return Task::batch([uncover(app, false), next]);
    }
    next
}

/// The one `step` is a part of.
fn flying(app: &mut App, step: u32) -> Option<&mut Flying> {
    app.call
        .flights
        .now
        .iter_mut()
        .chain(
            app.call
                .popouts
                .iter_mut()
                .filter_map(|popout| popout.flight.as_mut()),
        )
        .find(|flying| flying.step == step)
}

/// The part `step` of a flight is over, or late: the next begins.
pub fn done(app: &mut App, step: u32) -> Task<Message> {
    let Some(flying) = flying(app, step) else {
        return Task::none();
    };
    let (what, id, switches) = (flying.what, flying.window, flying.switches);
    match flying.flight.phase() {
        // Its window's place isn't told yet: it begins once it is, or late.
        Phase::Taking if switches && !flying.placed && !flying.drawn => {
            flying.drawn = true;
            Task::none()
        }
        Phase::Taking => begin(app, step),
        Phase::Shrinking if switches => {
            let late = flying.go(Phase::Back);
            let back = if what == What::Out {
                give_back(app, id, true)
            } else {
                uncover(app, true)
            };
            Task::batch([back, late])
        }
        Phase::Shrinking => flying.go(Phase::Lifting),
        Phase::Back => {
            let late = flying.go(Phase::Lifting);
            if desktop().lift_curtain() {
                flying.flight.uncovered();
            }
            late
        }
        phase @ (Phase::Growing | Phase::Lifting) => settle(app, what, id, phase == Phase::Growing),
    }
}

/// It's over the whole screen (`grown`), or in its place: nothing moves.
fn settle(app: &mut App, what: What, id: window::Id, grown: bool) -> Task<Message> {
    let mut left = Task::none();
    if what == What::Out {
        if let Some(popout) = app.call.popouts.iter_mut().find(|popout| popout.id == id) {
            popout.flight = None;
            popout.over = grown;
        }
    } else {
        let below = what == What::Tile && stage::theatre_meant(app);
        app.call.flights.now = None;
        app.call.flights.over = if grown {
            Some(what)
        } else {
            below.then_some(What::Call)
        };
        // The call under it left meanwhile, with nothing to go back to.
        if app.call.flights.over.is_none() {
            left = uncover(app, false);
        }
    }
    release(app);
    left
}

/// Where the window is on its screen: it's gone from once the window was drawn
/// as it was too.
pub fn placed(app: &mut App, step: u32, place: Option<ScreenPlace>) -> Task<Message> {
    let Some(flying) = flying(app, step) else {
        return Task::none();
    };
    if flying.flight.phase() != Phase::Taking {
        return Task::none();
    }
    let path = &mut flying.flight.path;
    path.screen = place.map(|place| {
        let unit = path.window.width / place.client[0].max(1) as f32;
        path.offset = Vector::new(place.at[0] as f32 * unit, place.at[1] as f32 * unit);
        Size::new(place.screen[0] as f32 * unit, place.screen[1] as f32 * unit)
    });
    flying.placed = true;
    if flying.drawn {
        begin(app, step)
    } else {
        Task::none()
    }
}

/// The window was drawn as it was: it takes the screen, and what flies grows,
/// in the next frame where the window's size stays, else once it has.
fn begin(app: &mut App, step: u32) -> Task<Message> {
    let Some(flying) = flying(app, step) else {
        return Task::none();
    };
    let what = flying.what;
    if what != What::Out {
        keep_home(app, what);
    }
    let Some(flying) = self::flying(app, step) else {
        return Task::none();
    };
    let (path, id, switches) = (flying.flight.path, flying.window, flying.switches);
    let late = flying.go(Phase::Growing);
    if !switches {
        return late;
    }
    let taken = if what == What::Out {
        let popout = app.call.popouts.iter_mut().find(|popout| popout.id == id);
        popout.map_or_else(Task::none, |popout| {
            popout.path = Some(path);
            popout.before = Some(path.window);
            popout.taken = true;
            take_screen(id, popout.level(), true)
        })
    } else {
        cover(app, id, true)
    };
    Task::batch([taken, late])
}

/// It begins to move, a frame of the window at its new size shown.
pub fn there(app: &App, step: u32) -> Task<Message> {
    desktop().lift_curtain();
    let mut all = app.call.flights.now.iter().chain(
        app.call
            .popouts
            .iter()
            .filter_map(|popout| popout.flight.as_ref()),
    );
    if let Some(flying) = all.find(|flying| flying.step == step) {
        let waited = flying.asked.elapsed().as_millis();
        tracing::debug!(waited, "a tile begins to move to the whole screen");
    }
    Task::none()
}

/// The popped out window `id` leaves the screen, on top still if it was.
fn give_back(app: &mut App, id: window::Id, softly: bool) -> Task<Message> {
    let Some(popout) = app.call.popouts.iter_mut().find(|popout| popout.id == id) else {
        return Task::none();
    };
    popout.taken = false;
    leave_screen(id, popout.level(), softly)
}

/// The videos popped out go over their screens, and back.
fn follow_popouts(app: &mut App) -> Task<Message> {
    let mut tasks = Vec::new();
    let mut dropped = false;
    for at in 0..app.call.popouts.len() {
        let fit = shape(app, &app.call.popouts[at].key);
        let popout = &mut app.call.popouts[at];
        let (id, full) = (popout.id, popout.full);
        if !arrivals() {
            dropped |= popout.flight.take().is_some();
            popout.over = full;
            if popout.taken != full {
                popout.taken = full;
                tasks.push(if full {
                    popout.before = Some(popout.size);
                    take_screen(id, popout.level(), false)
                } else {
                    give_back(app, id, false)
                });
            }
            continue;
        }
        let size = popout.size;
        match &mut popout.flight {
            Some(flying) if flying.enters() && !full => {
                if flying.flight.phase() == Phase::Taking {
                    popout.flight = None;
                    dropped = true;
                } else {
                    tasks.push(flying.turn(false));
                }
            }
            Some(flying) if flying.flight.phase() == Phase::Shrinking && full => {
                tasks.push(flying.turn(true));
            }
            Some(_) => {}
            None if full == popout.over => {}
            None => {
                let whole = Path {
                    home: Rectangle::with_size(size),
                    window: size,
                    // Told as its place is, on its way there.
                    screen: (!full).then_some(size),
                    offset: Vector::ZERO,
                    fit,
                    radius: 0.0,
                };
                let flight = if full {
                    Flight::new(whole)
                } else {
                    let path = popout.path.map_or(whole, |path| Path { fit, ..path });
                    Flight::leaving(path, moment())
                };
                let flying = Flying::new(flight, What::Out, id, true, app.video.hold());
                tasks.push(late(flying.step));
                if full {
                    tasks.push(ask_place(id, flying.step, size));
                }
                popout.flight = Some(flying);
            }
        }
    }
    if dropped {
        release(app);
    }
    Task::batch(tasks)
}

/// The whole window, kept as a flight begins and back from black as it ends.
pub fn whole<'a>(
    flying: Option<&'a Flying>,
    window: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    flight::takes(window, flying.map(|flying| (&flying.flight, flying.done())))
}

/// The window's own flight.
pub fn of_window(app: &App) -> Option<&Flying> {
    app.call.flights.now.as_ref()
}

/// The window under the call's layers, as it was while one flies over it.
pub fn under<'a>(app: &'a App, window: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    flight::under(window, of_window(app).map(|flying| &flying.flight))
}

/// `screen`, laid out over a window of `room`, on its way while `flying`.
pub fn flies<'a>(
    flying: Option<&'a Flying>,
    screen: impl Into<Element<'a, Message>>,
    look: Look,
) -> Element<'a, Message> {
    let flight = flying.map(|flying| {
        let there = Message::Call(Event::FlightThere(flying.step));
        (&flying.flight, there, flying.done())
    });
    flight::flies(screen, flight, look)
}

/// `what` over the whole window, as [`flies`].
pub fn over<'a>(
    app: &'a App,
    what: What,
    screen: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let call = what == What::Call;
    let look = Look {
        room: app.window,
        fill: if call { app.theme.stage } else { Color::BLACK },
        behind: app.theme.stage,
        fades: call,
        bare: false,
    };
    let flying = of_window(app).filter(|flying| flying.what == what);
    flies(flying, screen, look)
}

/// The call's controls over `what`, once it's nearly there.
pub fn controls<'a>(
    app: &'a App,
    what: What,
    controls: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let flying = of_window(app).filter(|flying| flying.what == what);
    flight::controls(controls, flying.map(|flying| &flying.flight))
}

#[cfg(test)]
impl Flying {
    /// Which part it's at, and its way, for the tests.
    pub fn at(&self) -> (Phase, Path, u32) {
        (self.flight.phase(), self.flight.path, self.step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On top first, then the still picture over it, then the screen: put
    /// on top last, the window would be over that picture as it changes.
    #[test]
    fn the_window_goes_on_top_before_the_still_picture_covers_it() {
        use iced::futures::StreamExt;
        use iced_runtime::{Action, window::Action as Asked};
        let task = take_screen(window::Id::unique(), window::Level::AlwaysOnTop, true);
        let mut actions = iced_runtime::task::into_stream(task).expect("a task");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime");
        let mut asked = Vec::new();
        runtime.block_on(async {
            while let Some(action) = actions.next().await {
                match action {
                    Action::Window(Asked::SetLevel(..)) => asked.push("level"),
                    Action::Window(Asked::Run(..)) => asked.push("picture"),
                    Action::Window(Asked::SetMode(..)) => asked.push("screen"),
                    _ => {}
                }
            }
        });
        assert_eq!(asked, ["level", "picture", "screen"]);
    }

    /// Going back, the picture is there before the window is off the top:
    /// the taskbar would show over it for a moment.
    #[test]
    fn the_still_picture_covers_the_window_before_it_leaves_the_top() {
        use iced::futures::StreamExt;
        use iced_runtime::{Action, window::Action as Asked};
        let task = leave_screen(window::Id::unique(), window::Level::Normal, true);
        let mut actions = iced_runtime::task::into_stream(task).expect("a task");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime");
        let mut asked = Vec::new();
        runtime.block_on(async {
            while let Some(action) = actions.next().await {
                match action {
                    Action::Window(Asked::SetLevel(..)) => asked.push("level"),
                    Action::Window(Asked::Run(..)) => asked.push("desktop"),
                    Action::Window(Asked::SetMode(..)) => asked.push("screen"),
                    _ => {}
                }
            }
        });
        assert_eq!(asked, ["desktop", "level", "screen", "desktop"]);
    }

    /// A window as large as its monitor has it already, one that isn't is in
    /// its middle.
    #[test]
    fn an_untold_place_is_the_monitors_middle() {
        let screen = Size::new(1120.0, 760.0);
        let whole = centred(screen, screen);
        assert_eq!((whole.at, whole.client), ([0, 0], whole.screen));
        let inside = centred(Size::new(920.0, 660.0), screen);
        assert_eq!(inside.at, [100, 50]);
    }
}
