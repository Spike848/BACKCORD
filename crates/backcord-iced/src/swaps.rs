//! A window's new pictures without the rest of it: when only moving
//! pictures (avatars, emoji, decorations, GIFs), a call's video, Animated
//! Background or a widget's own moving part (a fire, a glow, the typing
//! dots, a clock's words: `widgets::parts`) ask for a redraw, no widget is asked anything.
//! What each window drew is noted here as it's drawn, and each picture's new
//! frame takes its last one's place in what the renderer holds of the window
//! (`iced_wgpu::swap`), which is presented again.
//!
//! Only the GPU's renderer does so: tiny-skia goes on repainting what
//! changed, through whole redraws.
//!
//! A frame is whole, as ever, whenever anything else asked for it, a message
//! or an event came since the last, or a picture that changed was drawn in
//! any way but as itself: until its first frame, through Upscale's passes,
//! at another size, or beside something that reads how far it's got. And at
//! least once each [`WHOLE`] while anything moves; words that only tick (a
//! clock's, the title bar's readout's) don't ask for that.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    advanced::image::{Handle, Id},
    window,
};
use iced_runtime::pictures::{self, Frame, Painter, Phase};

use crate::widgets::parts::{self, cost};

/// The longest a window goes without being drawn whole while its pictures
/// move.
const WHOLE: Duration = Duration::from_secs(1);

/// How long before its time a picture's next frame may show, to go with
/// what the window is presented for anyway: less than half a 60 Hz screen's
/// frame. Each presented by itself costs the thread and the card the same,
/// however small it is.
const EARLY: Duration = Duration::from_millis(6);
/// And no more than one part in this many of the time its last one showed.
const SHARE: u32 = 4;

/// What moves here, as Settings' Performance lists it among what else does.
pub const PICTURES: &str = "Avatars, emoji and GIFs";
pub const VIDEOS: &str = "Cameras, streams and videos";
pub const BACKGROUND: &str = "Animated Background";

/// What moves, however many times a window draws it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Name {
    /// A moving picture, by whose players play it and which.
    Player(usize, crate::animated::PlayKey),
    /// A video, by its source's key.
    Video(String),
    /// Animated Background's shader, which a window draws once.
    Background,
    /// A picture of the person's own that plays forth and back, by which.
    Own(usize),
}

impl Name {
    /// What it's among, in what each thing that moves costs.
    fn who(&self) -> &'static str {
        match self {
            Self::Player(..) | Self::Own(_) => PICTURES,
            Self::Video(_) => VIDEOS,
            Self::Background => BACKGROUND,
        }
    }

    /// Moves it on through `does`, whose time it costs
    /// (`widgets::parts::cost`).
    fn costs<T>(&self, does: impl FnOnce() -> T) -> T {
        if !cost::counts() {
            return does();
        }
        let started = Instant::now();
        let done = does();
        cost::add(self.who(), 0, started.elapsed());
        done
    }

    /// How the renderer's recordings know it.
    fn number(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

/// What a moving thing says of its next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// It's at the frame due now; the next is due then.
    Next(Option<Instant>),
    /// Only a whole redraw shows it right.
    Whole,
}

/// Where a moving thing's frames come from.
pub trait Source {
    /// A redraw at `now`, for one that asked for it.
    fn step(&self, now: Instant) -> Step;
    /// Whether its next frame is there, to be shown a little before its
    /// time.
    fn ready(&self) -> bool {
        false
    }
    /// The frame it shows; none when only a whole redraw can tell.
    fn shown(&self) -> Option<Handle>;
    /// Its new frame, this one, went in the window it was drawn in.
    fn taken(&self, _frame: &Handle) {}
}

/// Moves what a shader draws on to a time, and says whether it did.
type Stepper = dyn Fn(Instant) -> (Step, bool);

/// How a window drew something that moves.
enum Drawn {
    /// As a picture of its own: the frame, and its size.
    Alone {
        source: Rc<dyn Source>,
        id: Id,
        size: (u32, u32),
    },
    /// By a shader that reads how far it's got each time the window is
    /// presented: this moves it on to a time, and says whether it did. A
    /// video's is also asked as its frames come, by themselves.
    Shader(Rc<Stepper>),
    /// In a way a new frame alone can't follow.
    Otherwise,
}

/// A new frame: whose, the one it takes the place of, and itself.
type New = (Name, Id, Handle);

/// When something that asked for a frame has its next.
#[derive(Clone, Copy, Debug, Default)]
struct Asked {
    due: Option<Instant>,
    /// Since when it shows the frame it does; none until one came by itself.
    since: Option<Instant>,
}

/// What one window drew last.
#[derive(Default)]
struct Window {
    /// When it was last drawn whole.
    whole: Option<Instant>,
    /// What asked for its pictures alone to be drawn again.
    asked: HashMap<Name, Asked>,
    drawn: HashMap<Name, Drawn>,
    /// How many times it was drawn whole.
    times: u64,
    /// A shader moved on since it was presented.
    moved: bool,
}

fn size_of(handle: &Handle) -> Option<(u32, u32)> {
    match handle {
        Handle::Rgba { width, height, .. } => Some((*width, *height)),
        _ => None,
    }
}

impl Window {
    fn begins(&mut self, phase: Phase, now: Instant) {
        match phase {
            Phase::Update => self.asked.clear(),
            Phase::Draw => {
                self.drawn.clear();
                self.whole = Some(now);
                self.times += 1;
                self.moved = false;
            }
            Phase::Closed => {}
        }
    }

    fn drew(&mut self, name: Name, handle: &Handle, source: impl FnOnce() -> Rc<dyn Source>) {
        let id = handle.id();
        let Some(size) = size_of(handle) else {
            return self.drew_otherwise(name);
        };
        match self.drawn.get(&name) {
            Some(Drawn::Alone { id: same, .. }) if *same == id => return,
            Some(_) => return self.drew_otherwise(name),
            None => {}
        }
        // Two that move apart from one frame (a picture at two new sizes)
        // can't be told apart by it.
        let mut shared = false;
        for other in self.drawn.values_mut() {
            if matches!(other, Drawn::Alone { id: same, .. } if *same == id) {
                *other = Drawn::Otherwise;
                shared = true;
            }
        }
        let drawn = if shared {
            Drawn::Otherwise
        } else {
            Drawn::Alone {
                source: source(),
                id,
                size,
            }
        };
        self.drawn.insert(name, drawn);
    }

    fn drew_otherwise(&mut self, name: Name) {
        self.drawn.insert(name, Drawn::Otherwise);
    }

    /// Whether `step` alone moves `name` on: not where it's drawn twice.
    fn drew_video(&mut self, name: Name, step: Rc<Stepper>) -> bool {
        let alone = !self.drawn.contains_key(&name);
        let drawn = if alone {
            Drawn::Shader(step)
        } else {
            Drawn::Otherwise
        };
        self.drawn.insert(name, drawn);
        alone
    }

    /// Whether it was never drawn whole, or, while anything in it `moves`,
    /// not for [`WHOLE`].
    fn stale(&self, now: Instant, moves: bool) -> bool {
        self.whole
            .is_none_or(|whole| moves && now.saturating_duration_since(whole) >= WHOLE)
    }

    /// A redraw at `now` that only pictures asked for: what takes the place
    /// of what, by whose, and when the next is due. None if the window must
    /// be drawn whole.
    fn frame(&mut self, now: Instant) -> Option<(Vec<New>, Option<Instant>)> {
        if self.stale(now, !self.asked.is_empty()) {
            return None;
        }
        for (name, asked) in &mut self.asked {
            let step = match self.drawn.get(name) {
                Some(Drawn::Alone { source, .. }) => name.costs(|| source.step(now)),
                Some(Drawn::Shader(step)) => {
                    let (step, moved) = name.costs(|| step(now));
                    cost::add(name.who(), u32::from(moved), Duration::ZERO);
                    self.moved |= moved;
                    step
                }
                Some(Drawn::Otherwise) | None => return None,
            };
            let Step::Next(due) = step else {
                return None;
            };
            asked.due = due;
        }
        for (name, drawn) in &self.drawn {
            let (Name::Video(_), Drawn::Shader(step)) = (name, drawn) else {
                continue;
            };
            if self.asked.contains_key(name) {
                continue;
            }
            let (Step::Next(due), moved) = name.costs(|| step(now)) else {
                return None;
            };
            cost::add(name.who(), u32::from(moved), Duration::ZERO);
            self.moved |= moved;
            // From then on it asks by itself.
            if due.is_some() {
                self.asked.insert(name.clone(), Asked { due, since: None });
            }
        }
        Some((self.news(now)?, self.due()))
    }

    /// Whether a shader is drawn anew by `then` in any case.
    fn shader_follows(&self, then: Instant) -> bool {
        self.asked.iter().any(|(name, asked)| {
            asked.due.is_some_and(|due| due <= then)
                && matches!(self.drawn.get(name), Some(Drawn::Shader(_)))
        })
    }

    /// When the next of what asked is due.
    fn due(&self) -> Option<Instant> {
        self.asked.values().filter_map(|asked| asked.due).min()
    }

    /// The window is presented at `now` with `new` in it: the pictures due
    /// so soon after that nobody can tell ([`EARLY`]) go with it, rather than
    /// have it presented again for each. None if it must be drawn whole.
    fn early(&mut self, now: Instant, new: &mut Vec<New>) -> Option<()> {
        let mut moved = false;
        for (name, asked) in &mut self.asked {
            let Some(Drawn::Alone { source, .. }) = self.drawn.get(name) else {
                continue;
            };
            let Asked {
                due: Some(due),
                since: Some(since),
            } = *asked
            else {
                continue;
            };
            let before = due.saturating_duration_since(now);
            if before.is_zero()
                || before > EARLY
                || due.saturating_duration_since(since) < before * SHARE
                || !source.ready()
            {
                continue;
            }
            // As if it were its time: those after it keep theirs.
            let Step::Next(next) = source.step(due) else {
                return None;
            };
            asked.due = next;
            moved = true;
        }
        if moved {
            new.extend(self.news(now)?);
        }
        Some(())
    }

    /// The pictures that show another frame at `now` than the one in the
    /// window. None if one of them can't take its place.
    fn news(&mut self, now: Instant) -> Option<Vec<New>> {
        let mut new = Vec::new();
        for (name, drawn) in &self.drawn {
            let Drawn::Alone { source, id, size } = drawn else {
                continue;
            };
            let shown = source.shown()?;
            if shown.id() == *id {
                continue;
            }
            if size_of(&shown) != Some(*size) {
                return None;
            }
            new.push((name.clone(), *id, shown));
        }
        for (name, _, handle) in &new {
            cost::add(name.who(), 1, Duration::ZERO);
            if let Some(Drawn::Alone { source, id, .. }) = self.drawn.get_mut(name) {
                *id = handle.id();
                source.taken(handle);
            }
            if let Some(asked) = self.asked.get_mut(name) {
                asked.since = Some(now);
            }
        }
        Some(new)
    }
}

thread_local! {
    /// One for each thread, as the windows are drawn on one.
    static WINDOWS: RefCell<HashMap<window::Id, Window>> = RefCell::default();
}

/// Has iced ask here as only pictures change.
pub fn install() {
    pictures::install(Painter {
        begins,
        frame: counted,
    });
}

/// [`frame`], with why the window is drawn whole instead told to the
/// performance readout.
fn counted(id: window::Id, now: Instant) -> Frame {
    let again = WINDOWS.with_borrow(|windows| {
        windows
            .get(&id)
            .is_some_and(|window| window.stale(now, !window.asked.is_empty() || parts::moves(id)))
    });
    let frame = frame(id, now);
    if frame == Frame::Whole {
        crate::perf::fell_back(id, again);
    }
    frame
}

fn begins(id: window::Id, phase: Phase) {
    let now = Instant::now();
    parts::begins(id, phase);
    if phase == Phase::Draw {
        iced_wgpu::swap::begins(now);
    }
    WINDOWS.with_borrow_mut(|windows| {
        if phase == Phase::Closed {
            windows.remove(&id);
        } else {
            windows.entry(id).or_default().begins(phase, now);
        }
    });
}

/// Whether the GPU draws, or a test has pictures shown as if it did.
fn gpu() -> bool {
    #[cfg(test)]
    if rehearsal::on() {
        return true;
    }
    crate::renderer::gpu()
}

/// Whether what a window drew takes new pictures alone.
fn presents() -> bool {
    #[cfg(test)]
    if rehearsal::on() {
        return true;
    }
    crate::renderer::gpu() && iced_wgpu::swap::presents()
}

fn frame(id: window::Id, now: Instant) -> Frame {
    if !presents() {
        return Frame::Whole;
    }
    let started = Instant::now();
    let new = WINDOWS.with_borrow_mut(|windows| {
        let window = windows.get_mut(&id)?;
        if window.stale(now, parts::moves(id)) {
            return None;
        }
        let (new, next) = window.frame(now)?;
        let changed = !new.is_empty() || std::mem::take(&mut window.moved);
        Some((new, next, changed))
    });
    let Some((mut new, mut next, changed)) = new else {
        return Frame::Whole;
    };
    // A part due within half a frame of the screen goes with this one.
    let period = crate::video::screen_period();
    let Some((painted, due)) = parts::frame(id, now, period / 2) else {
        return Frame::Whole;
    };
    let changed = changed || painted;
    // Where the screen's next frame is drawn too, each shows in the nearest.
    let follows = due.is_some_and(|due| due <= now + period);
    if changed && !follows {
        let after = WINDOWS.with_borrow_mut(|windows| {
            let window = windows.get_mut(&id)?;
            if !window.shader_follows(now + period) {
                window.early(now, &mut new)?;
            }
            Some(window.due())
        });
        let Some(after) = after else {
            return Frame::Whole;
        };
        next = after;
    }
    let next = next_of(next, due, (!changed).then(|| now + period));
    #[cfg(test)]
    rehearsal::given(new.len());
    iced_wgpu::swap::next(
        new.into_iter()
            .map(|(name, id, handle)| {
                iced_wgpu::swap::became(name.number(), &handle);
                (id, handle)
            })
            .collect(),
    );
    if changed {
        crate::perf::swapped(started.elapsed());
    }
    Frame::Pictures { changed, next }
}

/// The earlier of when the pictures and the parts are due. With nothing new
/// to present, which is what waits for the screen, a part that goes with its
/// every frame waits until the `soonest` one, not asking again and again.
fn next_of(
    pictures: Option<Instant>,
    parts: Option<Instant>,
    soonest: Option<Instant>,
) -> Option<Instant> {
    let parts = parts.map(|due| soonest.map_or(due, |soonest| due.max(soonest)));
    [pictures, parts].into_iter().flatten().min()
}

/// `name`, in view as its window hears of a redraw, shows its next frame at
/// `due`: noted, for its picture alone to be drawn again then. Given back
/// where the window must be asked for a redraw, as ever.
pub fn asks(name: impl FnOnce() -> Name, due: Instant) -> Option<Instant> {
    if !gpu() {
        return Some(due);
    }
    let Some((id, Phase::Update)) = pictures::window() else {
        return Some(due);
    };
    pictures::at(due);
    WINDOWS.with_borrow_mut(|windows| {
        let asked = Asked {
            due: Some(due),
            since: None,
        };
        let window = windows.entry(id).or_default();
        window.asked.insert(name(), asked);
    });
    None
}

/// The window being drawn, and which of its whole frames this is.
pub fn drawing() -> Option<(window::Id, u64)> {
    let (id, Phase::Draw) = pictures::window()? else {
        return None;
    };
    WINDOWS.with_borrow(|windows| Some((id, windows.get(&id)?.times)))
}

/// `name` was drawn as a picture of its own, its frame `handle`.
pub fn drew(name: Name, handle: &Handle, source: impl FnOnce() -> Rc<dyn Source>) {
    if !gpu() {
        return;
    }
    let Some((id, _)) = drawing() else {
        return;
    };
    iced_wgpu::swap::drew(name.number(), handle, Instant::now());
    WINDOWS.with_borrow_mut(|windows| {
        if let Some(window) = windows.get_mut(&id) {
            window.drew(name, handle, source);
        }
    });
}

/// `name` was drawn by a shader, which reads how far it's got as the window
/// is presented: `step` moves it on to a time, for one that asked for it, and
/// says whether it did.
pub fn drew_shader(name: Name, step: impl Fn(Instant) -> (Step, bool) + 'static) {
    if !gpu() {
        return;
    }
    let Some((id, _)) = drawing() else {
        return;
    };
    WINDOWS.with_borrow_mut(|windows| {
        if let Some(window) = windows.get_mut(&id) {
            window.drawn.insert(name, Drawn::Shader(Rc::new(step)));
        }
    });
}

/// The video `name` was drawn by a shader (Upscale's, AI Smoothness's) that
/// reads its frame as the window is presented: `step` puts the newest there,
/// asked at each redraw for pictures alone, whoever asked for it. Whether it's
/// so; not where the window draws it twice, or with no runtime.
pub fn drew_video(name: Name, step: impl Fn(Instant) -> (Step, bool) + 'static) -> bool {
    if !gpu() {
        return false;
    }
    let Some((id, _)) = drawing() else {
        return false;
    };
    WINDOWS.with_borrow_mut(|windows| {
        windows
            .get_mut(&id)
            .is_some_and(|window| window.drew_video(name, Rc::new(step)))
    })
}

/// Whether the window being drawn drew `name` in a way that a new frame of it
/// alone can't follow.
pub fn otherwise(name: &Name) -> bool {
    drawing().is_some_and(|(id, _)| {
        WINDOWS.with_borrow(|windows| {
            windows
                .get(&id)
                .is_some_and(|window| matches!(window.drawn.get(name), Some(Drawn::Otherwise)))
        })
    })
}

/// `name` was drawn, or something of it read, in a way that a new frame of
/// it alone can't follow.
pub fn drew_otherwise(name: Name) {
    let Some((id, _)) = drawing() else {
        return;
    };
    WINDOWS.with_borrow_mut(|windows| {
        if let Some(window) = windows.get_mut(&id) {
            window.drew_otherwise(name);
        }
    });
}

/// This thread's windows as the GPU would show them, for tests: their
/// pictures ask for frames of their own and take each other's places, with
/// no GPU. With one of the kit's `parts::rehearsal::Rehearsal`, which does so
/// for the parts, a whole window is as it is on the GPU.
#[cfg(test)]
pub(crate) mod rehearsal {
    use std::cell::Cell;

    use super::{Drawn, WINDOWS, window};

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        /// New frames of pictures given since they were last counted.
        static GIVEN: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn on() -> bool {
        ON.get()
    }

    pub(super) fn given(pictures: usize) {
        if on() {
            GIVEN.set(GIVEN.get() + pictures);
        }
    }

    /// On until dropped.
    pub(crate) struct Shown(());

    impl Shown {
        /// After the kit's, whose painter this one takes the place of.
        pub(crate) fn begin() -> Self {
            ON.set(true);
            super::install();
            Self(())
        }

        /// How many new frames of pictures were given since this was last
        /// asked.
        pub(crate) fn given(&self) -> usize {
            GIVEN.take()
        }

        /// What asked in the window `id` for frames of its own and wasn't
        /// drawn so that they can take its place.
        pub(crate) fn stuck(&self, id: window::Id) -> Vec<String> {
            WINDOWS.with_borrow(|windows| {
                let Some(window) = windows.get(&id) else {
                    return Vec::new();
                };
                let stuck = window.asked.keys().filter(|name| {
                    matches!(window.drawn.get(*name), Some(Drawn::Otherwise) | None)
                });
                stuck.map(|name| format!("{name:?}")).collect()
            })
        }
    }

    impl Drop for Shown {
        fn drop(&mut self) {
            ON.set(false);
        }
    }
}

/// For tests: a redraw for pictures alone at `now` of a window that drew
/// `name` as its frame `handle` and was asked for its next. Whether it has a
/// new frame; none if the window must be drawn whole.
#[cfg(test)]
pub(crate) fn rehearsed(
    name: Name,
    handle: &Handle,
    source: Rc<dyn Source>,
    now: Instant,
) -> Option<bool> {
    let mut window = Window::default();
    window.begins(Phase::Draw, now);
    window.asked.insert(name.clone(), Asked::default());
    window.drew(name, handle, || source);
    window.frame(now).map(|(new, _)| !new.is_empty())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// Something that moves, as told.
    struct Told {
        shown: RefCell<Option<Handle>>,
        step: Cell<Step>,
        ready: Cell<bool>,
        taken: Cell<u32>,
    }

    impl Source for Told {
        fn step(&self, _now: Instant) -> Step {
            self.step.get()
        }

        fn shown(&self) -> Option<Handle> {
            self.shown.borrow().clone()
        }

        fn ready(&self) -> bool {
            self.ready.get()
        }

        fn taken(&self, _frame: &Handle) {
            self.taken.set(self.taken.get() + 1);
        }
    }

    fn picture(side: u32) -> Handle {
        Handle::from_rgba(side, side, vec![0; (side * side * 4) as usize])
    }

    fn name(which: usize) -> Name {
        Name::Player(0, (which, 1, 1))
    }

    /// A window that drew `which`, showing `handle`, and was asked for its
    /// next frame.
    fn draws(window: &mut Window, which: usize, handle: &Handle) -> Rc<Told> {
        let told = Rc::new(Told {
            shown: RefCell::new(Some(handle.clone())),
            step: Cell::new(Step::Next(None)),
            ready: Cell::new(true),
            taken: Cell::new(0),
        });
        window.asked.insert(name(which), Asked::default());
        let source = told.clone();
        window.drew(name(which), handle, move || source);
        told
    }

    fn window(now: Instant) -> Window {
        let mut window = Window::default();
        window.begins(Phase::Update, now);
        window.begins(Phase::Draw, now);
        window
    }

    #[test]
    fn a_new_frame_takes_the_last_ones_place() {
        let start = Instant::now();
        let mut window = window(start);
        let (old, new, newer) = (picture(1), picture(1), picture(1));
        let told = draws(&mut window, 1, &old);
        let still = draws(&mut window, 2, &picture(1));
        still.step.set(Step::Next(Some(start + MS * 90)));
        // Not ready yet: nothing to present, and it's asked again.
        told.step.set(Step::Next(Some(start + MS * 30)));
        let (none, next) = window.frame(start + MS * 20).expect("nothing changed");
        assert!(none.is_empty() && told.taken.get() == 0);
        assert_eq!(next, Some(start + MS * 30), "the earliest");
        // Each new frame in the last one's place, not the first's.
        for (was, shown) in [(&old, &new), (&new, &newer)] {
            *told.shown.borrow_mut() = Some(shown.clone());
            let (swaps, _) = window.frame(start + MS * 40).expect("its picture alone");
            assert_eq!(swaps, [(name(1), was.id(), shown.clone())]);
        }
        assert_eq!((told.taken.get(), still.taken.get()), (2, 0));
    }

    /// A picture whose frame changes each `every`, first at `due`.
    struct Plays {
        due: Cell<Instant>,
        every: Duration,
        ready: Cell<bool>,
        shown: RefCell<Handle>,
    }

    impl Source for Plays {
        fn step(&self, now: Instant) -> Step {
            if self.due.get() <= now {
                self.due.set(self.due.get() + self.every);
                self.shown.replace(picture(1));
            }
            Step::Next(Some(self.due.get()))
        }

        fn shown(&self) -> Option<Handle> {
            Some(self.shown.borrow().clone())
        }

        fn ready(&self) -> bool {
            self.ready.get()
        }
    }

    fn plays(window: &mut Window, which: usize, due: Instant, every: Duration) -> Rc<Plays> {
        let plays = Rc::new(Plays {
            due: Cell::new(due),
            every,
            ready: Cell::new(true),
            shown: RefCell::new(picture(1)),
        });
        let asked = Asked {
            due: Some(due),
            since: None,
        };
        window.asked.insert(name(which), asked);
        let source = plays.clone();
        let shown = plays.shown.borrow().clone();
        window.drew(name(which), &shown, move || source);
        plays
    }

    /// Two pictures of other paces: those that nearly meet are presented
    /// once, none of them late, none much early, and each as often as ever.
    #[test]
    fn pictures_due_almost_together_are_presented_once() {
        let start = Instant::now();
        let run = |early: bool| {
            let mut window = window(start);
            let (forty, thirds) = (MS * 40, Duration::from_micros(33_333));
            plays(&mut window, 1, start + MS * 7, forty);
            plays(&mut window, 2, start + MS * 12, thirds);
            let (mut now, mut presents, mut frames) = (start + MS * 7, 0, [0_u32; 2]);
            while now < start + MS * 950 {
                let (mut new, _) = window.frame(now).expect("alone");
                if early {
                    let dues: Vec<_> = window.asked.values().map(|asked| asked.due).collect();
                    window.early(now, &mut new).expect("alone");
                    for (was, asked) in dues.iter().zip(window.asked.values()) {
                        assert!(*was == asked.due || *was <= Some(now + EARLY));
                    }
                }
                assert!(!new.is_empty(), "nothing is asked for in vain");
                presents += 1;
                for (name, ..) in &new {
                    frames[usize::from(*name == self::name(2))] += 1;
                }
                let next = window.due().expect("they go on");
                assert!(next > now, "none is late");
                now = next;
            }
            (presents, frames)
        };
        let (apart, shown) = run(false);
        let (together, as_many) = run(true);
        assert!(shown[0].abs_diff(as_many[0]) <= 1 && shown[1].abs_diff(as_many[1]) <= 1);
        assert!(together * 6 < apart * 5, "{together} of {apart}");
    }

    /// A frame isn't shown before its time when it isn't there yet, when the
    /// one before it would hardly show, or when it's far off.
    #[test]
    fn a_picture_shows_early_only_where_nobody_can_tell() {
        let start = Instant::now();
        let goes = |every: Duration, before: Duration, ready: bool| {
            let mut window = window(start);
            plays(&mut window, 1, start, every).ready.set(ready);
            let now = start + every - before;
            window.frame(start).expect("alone");
            let mut new = Vec::new();
            window.early(now, &mut new).expect("alone");
            let due = window.due().expect("it goes on");
            assert_eq!(due, start + every * (1 + new.len() as u32), "its own pace");
            !new.is_empty()
        };
        assert!(goes(MS * 40, MS * 5, true));
        assert!(!goes(MS * 40, MS * 5, false), "still being decoded");
        assert!(!goes(MS * 40, MS * 7, true), "too early");
        assert!(!goes(MS * 10, MS * 5, true), "half its time");
        assert!(goes(MS * 10, MS * 2, true));
    }

    /// A shader is moved on and presented again with no new picture, only
    /// when it's what asked; standing still, the window is drawn whole.
    #[test]
    fn a_shader_moves_on_without_the_rest_of_the_window() {
        let start = Instant::now();
        let mut window = window(start);
        let at = Rc::new(Cell::new(start));
        let (told, due) = (at.clone(), start + MS * 40);
        let step = move |now| {
            told.set(now);
            if now < start + MS * 10 {
                (Step::Next(Some(start + MS * 10)), false)
            } else if now < due {
                (Step::Next(Some(due)), true)
            } else {
                (Step::Whole, false)
            }
        };
        window
            .drawn
            .insert(Name::Background, Drawn::Shader(Rc::new(step)));
        let (none, next) = window.frame(start + MS).expect("not asked");
        assert!(none.is_empty() && next.is_none() && !window.moved);
        assert_eq!(at.get(), start);
        window.asked.insert(Name::Background, Asked::default());
        let (_, next) = window.frame(start + MS).expect("too soon");
        assert!(!window.moved && next == Some(start + MS * 10));
        let (none, next) = window.frame(start + MS * 20).expect("alone");
        assert!(none.is_empty() && window.moved);
        assert_eq!((at.get(), next), (start + MS * 20, Some(due)));
        assert!(window.frame(due).is_none());
        window.begins(Phase::Draw, due);
        assert!(!window.moved && window.drawn.is_empty());
    }

    /// An upscaled video's frames go in its shader as they come, though it
    /// asks for no redraw; one smoothed goes on by itself from then on.
    #[test]
    fn a_video_a_shader_draws_takes_its_frames_with_no_whole_frame() {
        let start = Instant::now();
        let name = || Name::Video("stream:1".into());
        let told = Rc::new(Cell::new((Step::Next(None), false)));
        let step = || -> Rc<Stepper> {
            let told = told.clone();
            Rc::new(move |_| told.get())
        };
        let mut window = window(start);
        assert!(window.drew_video(name(), step()));
        let (none, next) = window.frame(start + MS).expect("alone");
        assert!(none.is_empty() && next.is_none() && !window.moved);
        told.set((Step::Next(None), true));
        window.frame(start + MS * 2).expect("a frame came: alone");
        assert!(std::mem::take(&mut window.moved), "presented again");
        // A clip's picture beside it doesn't have it drawn whole either.
        draws(&mut window, 1, &picture(1));
        assert!(window.frame(start + MS * 3).is_some());

        let due = start + MS * 4;
        told.set((Step::Next(Some(due)), true));
        let (_, next) = window.frame(due).expect("alone");
        assert_eq!(next, Some(due), "smoothed: at every frame of the screen");
        assert!(window.asked.contains_key(&name()));
        told.set((Step::Whole, false));
        assert!(window.frame(start + MS * 5).is_none(), "of another size");

        window.begins(Phase::Update, start);
        window.begins(Phase::Draw, start);
        assert!(window.drew_video(name(), step()));
        assert!(!window.drew_video(name(), step()), "drawn twice");
        assert!(matches!(window.drawn.get(&name()), Some(Drawn::Otherwise)));
    }

    /// Nothing presented, nothing waits for the screen: a part due at once
    /// must wait by itself, or the thread would spin.
    #[test]
    fn with_nothing_new_a_part_waits_for_the_screens_next_frame() {
        let now = Instant::now();
        let (soon, later) = (now + MS * 6, now + MS * 40);
        assert_eq!(next_of(Some(later), Some(now), None), Some(now));
        assert_eq!(next_of(Some(later), Some(now), Some(soon)), Some(soon));
        assert_eq!(next_of(None, Some(later), Some(soon)), Some(later));
        assert_eq!(next_of(Some(later), None, Some(soon)), Some(later));
    }

    #[test]
    fn what_a_new_frame_alone_cant_follow_is_drawn_whole() {
        let start = Instant::now();
        let soon = start + MS * 20;
        let whole = |set: &dyn Fn(&mut Window, &Told)| {
            let mut window = window(start);
            let told = draws(&mut window, 1, &picture(1));
            *told.shown.borrow_mut() = Some(picture(1));
            set(&mut window, &told);
            window.frame(soon).is_none()
        };
        assert!(!whole(&|_, _| {}), "a plain picture isn't");
        assert!(whole(&|window, _| window.drew_otherwise(name(1))));
        assert!(whole(&|_, told| told.step.set(Step::Whole)));
        assert!(whole(&|_, told| *told.shown.borrow_mut() = None));
        assert!(
            whole(&|_, told| *told.shown.borrow_mut() = Some(picture(2))),
            "a frame of another size isn't placed as this one"
        );
        assert!(
            whole(&|window, _| {
                window.asked.insert(name(3), Asked::default());
            }),
            "one that asked and drew itself some way of its own"
        );
        assert!(
            whole(&|window, _| {
                window.drew(name(1), &picture(1), || unreachable!("known already"));
            }),
            "drawn with two frames at once"
        );
    }

    /// A picture shown at two new sizes keeps its old frame in both until
    /// each has its own: the first to come would show in both.
    #[test]
    fn two_that_share_a_frame_are_drawn_whole() {
        let start = Instant::now();
        let mut window = window(start);
        let shared = picture(1);
        let one = draws(&mut window, 1, &shared);
        draws(&mut window, 2, &shared);
        *one.shown.borrow_mut() = Some(picture(1));
        assert!(window.frame(start + MS * 20).is_none());
    }

    #[test]
    fn a_window_is_drawn_whole_each_second_at_least() {
        let start = Instant::now();
        assert!(Window::default().frame(start).is_none(), "never drawn");
        let mut window = window(start);
        draws(&mut window, 1, &picture(1));
        assert!(window.frame(start + WHOLE - MS).is_some());
        assert!(window.frame(start + WHOLE).is_none());
        window.begins(Phase::Draw, start + WHOLE);
        assert!(window.drawn.is_empty(), "what it no longer draws goes");
    }

    /// Only what moves has the window drawn whole now and then.
    #[test]
    fn a_window_where_words_only_tick_is_not_drawn_whole_for_them() {
        let start = Instant::now();
        let mut window = window(start);
        let later = start + WHOLE * 10;
        let (none, next) = window.frame(later).expect("alone");
        assert!(none.is_empty() && next.is_none());
        assert!(!window.stale(later, false) && window.stale(later, true));
        assert!(Window::default().stale(start, false), "never drawn");
    }

    /// Outside iced's runtime, or on the CPU, everything asks the window.
    #[test]
    fn without_the_runtime_a_picture_asks_for_a_redraw() {
        let due = Instant::now();
        assert_eq!(asks(|| name(1), due), Some(due));
        assert_eq!(drawing(), None);
    }

    /// A thread is woken for the events a listener wants, not for each
    /// frame and move of the pointer (`vendor/iced_futures`).
    #[test]
    fn a_listener_is_woken_only_for_what_it_wants() {
        use std::{
            sync::{
                Arc,
                atomic::{AtomicU32, Ordering},
            },
            task::{Context, Poll, Wake},
        };

        use iced::{keyboard, mouse};
        use iced_runtime::futures::{
            futures::{FutureExt as _, StreamExt as _, channel::mpsc},
            subscription::{self, Event, Tracker},
        };

        #[derive(Default)]
        struct Woken(AtomicU32);
        impl Wake for Woken {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        let listener = iced::event::listen_with(|event, _, _| {
            matches!(event, iced::Event::Mouse(mouse::Event::CursorLeft)).then_some(7)
        });
        let mut tracker = Tracker::new();
        let (sender, mut messages) = mpsc::unbounded::<i32>();
        let recipes = subscription::into_recipes(listener.map(|said| said + 1));
        let mut running = tracker.update(recipes.into_iter(), sender);
        assert_eq!(running.len(), 1);

        let woken = Arc::new(Woken::default());
        let waker = std::task::Waker::from(woken.clone());
        let mut cx = Context::from_waker(&waker);
        assert!(running[0].poll_unpin(&mut cx).is_pending());

        let mut say = |event: iced::Event| {
            tracker.broadcast(Event::Interaction {
                window: window::Id::unique(),
                event,
                status: iced::event::Status::Ignored,
            });
        };
        for _ in 0..200 {
            say(iced::Event::Window(window::Event::RedrawRequested(
                Instant::now(),
            )));
            say(iced::Event::Mouse(mouse::Event::CursorMoved {
                position: iced::Point::ORIGIN,
            }));
            say(iced::Event::Keyboard(keyboard::Event::ModifiersChanged(
                keyboard::Modifiers::empty(),
            )));
        }
        assert_eq!(woken.0.load(Ordering::Relaxed), 0);

        say(iced::Event::Mouse(mouse::Event::CursorLeft));
        assert_eq!(woken.0.load(Ordering::Relaxed), 1);
        assert!(running[0].poll_unpin(&mut cx).is_pending());
        assert_eq!(messages.poll_next_unpin(&mut cx), Poll::Ready(Some(8)));
        assert!(messages.poll_next_unpin(&mut cx).is_pending());
    }
}
