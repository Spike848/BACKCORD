//! Parts of a window that move by themselves (a fire, a glow, the typing
//! dots, a clock's words): what they draw is theirs alone, so a redraw only
//! they asked for updates and draws no widget. Each paints its shapes anew,
//! which take the last ones' places in what the renderer holds of the
//! window (`iced_wgpu::swap`), and that is presented again.
//!
//! A widget keeps a [`Key`], asks for its next frame through [`asks`] and
//! draws through [`draw`], with how to paint itself later. The client has
//! [`begins`] and [`frame`] called as its windows are drawn (backcord-iced's
//! `swaps.rs`, whose rules for a whole redraw hold here too).
//!
//! What changes with something read elsewhere (who speaks) is [`told`], and
//! reads it as it's painted: whether it's one is [`drawn_alone`]'s to say.
//!
//! Only the GPU's renderer does so. On the CPU, or where nothing calls
//! those two, a part asks for whole redraws as any widget does.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    panic::Location,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{
    advanced::Shell,
    window::{self, RedrawRequest},
};
use iced_runtime::pictures::{self, Phase};
use iced_wgpu::swap::{self, Shape};

use super::Renderer;

/// Tells a widget's part from every other, kept in its state.
#[derive(Debug, Default)]
pub struct Key(Rc<u8>);

impl Key {
    fn id(&self) -> usize {
        Rc::as_ptr(&self.0) as usize
    }
}

/// A part at one moment.
pub struct Painted {
    /// As many as before, of the same kinds in the same order, or the
    /// window is drawn whole: what doesn't show now is drawn transparent.
    pub shapes: Vec<Shape>,
    /// When it next changes; none when only a whole redraw can tell.
    pub due: Option<Instant>,
}

/// Paints a part at the time of a redraw. It reads nothing of its widget's
/// that changes without an event or a message.
pub type Paint = Rc<dyn Fn(Instant) -> Painted>;

struct Part {
    key: usize,
    /// How the renderer knows it.
    number: u64,
    /// Whose it is, for what it costs ([`cost`]).
    who: &'static str,
    shapes: Arc<[Shape]>,
    paint: Paint,
}

impl Part {
    /// Painted again at `at`: when it's next due, and its shapes if they
    /// changed; none if the window must be drawn whole.
    fn again(&mut self, at: Instant) -> Option<(Instant, Option<New>)> {
        let painted = cost::timed(self.who, || (self.paint)(at));
        #[cfg(any(test, feature = "test-fixtures"))]
        rehearsal::painted();
        let due = painted.due?;
        if painted.shapes == *self.shapes {
            return Some((due, None));
        }
        if !swap::alike(&self.shapes, &painted.shapes) {
            return None;
        }
        self.shapes = painted.shapes.into();
        Some((due, Some((self.number, self.shapes.clone()))))
    }
}

/// A part's new shapes, by how the renderer knows it.
type New = (u64, Arc<[Shape]>);

#[derive(Default)]
struct Window {
    /// The parts that asked for a frame of their own, and when.
    asked: HashMap<usize, Instant>,
    /// Those with no time of their own, painted again at every such redraw
    /// ([`told`]).
    told: HashSet<usize>,
    /// Some that asked move, and don't only tick ([`moves`]).
    moves: bool,
    /// Those of both drawn since.
    drawn: Vec<Part>,
}

impl Window {
    /// What the parts due by `now`, or `early` after it, changed to, and
    /// when the next is due; none if the window must be drawn whole.
    fn frame(&mut self, now: Instant, early: Duration) -> Option<(Vec<New>, Option<Instant>)> {
        let mut new = Vec::new();
        let mut next: Option<Instant> = None;
        for (key, due) in &mut self.asked {
            let mut drawn = self.drawn.iter_mut().filter(|part| part.key == *key);
            let mut part = Some(drawn.next()?);
            if *due <= now + early {
                let at = now.max(*due);
                let mut after: Option<Instant> = None;
                while let Some(shown) = part {
                    let (its, changed) = shown.again(at)?;
                    after = Some(after.map_or(its, |other| other.min(its)));
                    new.extend(changed);
                    part = drawn.next();
                }
                *due = after?;
            }
            next = Some(next.map_or(*due, |other| other.min(*due)));
        }
        for key in &self.told {
            // One that drew nothing, as out of view, shows nothing to change.
            for shown in self.drawn.iter_mut().filter(|part| part.key == *key) {
                let (_, changed) = shown.again(now)?;
                new.extend(changed);
            }
        }
        Some((new, next))
    }
}

thread_local! {
    /// One for each thread, as the windows are drawn on one.
    static WINDOWS: RefCell<HashMap<window::Id, Window>> = RefCell::default();
}

/// A window begins a `phase`.
pub fn begins(id: window::Id, phase: Phase) {
    WINDOWS.with_borrow_mut(|windows| match phase {
        Phase::Update => {
            let window = windows.entry(id).or_default();
            window.asked.clear();
            window.told.clear();
            window.moves = false;
        }
        Phase::Draw => windows.entry(id).or_default().drawn.clear(),
        Phase::Closed => {
            windows.remove(&id);
        }
    });
}

/// A redraw at `now` that only parts and pictures asked for: gives the
/// renderer the new shapes of the parts due by then, or `early` after it.
/// Whether any changed, and when the next is due; none if the window must
/// be drawn whole.
pub fn frame(id: window::Id, now: Instant, early: Duration) -> Option<(bool, Option<Instant>)> {
    let (new, next) = WINDOWS.with_borrow_mut(|windows| match windows.get_mut(&id) {
        Some(window) => window.frame(now, early),
        None => Some((Vec::new(), None)),
    })?;
    let changed = !new.is_empty();
    #[cfg(any(test, feature = "test-fixtures"))]
    rehearsal::given(&new);
    if changed {
        swap::next_parts(new);
    }
    Some((changed, next))
}

/// Whether a part that asks now for its next frame is painted alone: the
/// window hears of a redraw, and the GPU draws it.
pub fn alone() -> bool {
    gpu() && matches!(pictures::window(), Some((_, Phase::Update)))
}

/// Whether the GPU draws, or a test has parts painted as if it did.
fn gpu() -> bool {
    #[cfg(any(test, feature = "test-fixtures"))]
    if rehearsal::on() {
        return true;
    }
    crate::renderer::gpu()
}

/// The window being drawn, if the part of `key` asked in it to be painted
/// alone.
fn drawing(key: &Key) -> Option<window::Id> {
    let (id, Phase::Draw) = pictures::window()? else {
        return None;
    };
    WINDOWS
        .with_borrow(|windows| {
            windows.get(&id).is_some_and(|window| {
                window.asked.contains_key(&key.id()) || window.told.contains(&key.id())
            })
        })
        .then_some(id)
}

/// Whether what's drawn now as `key` is painted again alone from then on:
/// what it reads need have only that done as it changes. Else it's drawn
/// with the whole window.
pub fn drawn_alone(key: &Key) -> bool {
    drawing(key).is_some()
}

/// As the window hears of a redraw at `now`, has the part of `key`, in
/// view, painted again when `request` says; through `shell`, with the whole
/// window, where it can't be alone.
pub fn asks<M>(key: &Key, shell: &mut Shell<'_, M>, now: Instant, request: RedrawRequest) {
    if ticks(key, shell, now, request)
        && let Some((id, _)) = pictures::window()
    {
        WINDOWS.with_borrow_mut(|windows| windows.entry(id).or_default().moves = true);
    }
}

/// [`asks`], for a part that shows all it reads each time it's painted, as a
/// clock's words do: it doesn't have the window drawn whole now and then.
/// Whether it's painted alone.
pub fn ticks<M>(key: &Key, shell: &mut Shell<'_, M>, now: Instant, request: RedrawRequest) -> bool {
    let Some(due) = due(now, request) else {
        return false;
    };
    if !alone() {
        shell.request_redraw_at(if due <= now {
            RedrawRequest::NextFrame
        } else {
            request
        });
        return false;
    }
    pictures::at(due);
    if let Some((id, _)) = pictures::window() {
        WINDOWS.with_borrow_mut(|windows| {
            windows.entry(id).or_default().asked.insert(key.id(), due);
        });
    }
    true
}

/// As the window hears of a redraw, has the part of `key`, in view, painted
/// again whenever the window is redrawn for its parts and pictures alone. It
/// asks for no redraw: what it reads has the window redrawn as it changes
/// (`iced_runtime::pictures::ask`).
pub fn told(key: &Key) {
    if alone()
        && let Some((id, _)) = pictures::window()
    {
        WINDOWS.with_borrow_mut(|windows| {
            windows.entry(id).or_default().told.insert(key.id());
        });
    }
}

/// Whether a part of the window moves, and doesn't only tick: such a window
/// is drawn whole now and then.
pub fn moves(id: window::Id) -> bool {
    WINDOWS.with_borrow(|windows| windows.get(&id).is_some_and(|window| window.moves))
}

/// When `request`, made at `now`, is due.
pub fn due(now: Instant, request: RedrawRequest) -> Option<Instant> {
    match request {
        RedrawRequest::NextFrame => Some(now),
        RedrawRequest::At(at) => Some(at),
        RedrawRequest::Wait => None,
    }
}

/// Draws `shapes`, what the part of `key` is now, within the layer and
/// the transformation `renderer` is at; `paint` gives how to paint it
/// later, if it asked for a frame of its own.
#[track_caller]
pub fn draw(key: &Key, renderer: &mut Renderer, shapes: Vec<Shape>, paint: impl FnOnce() -> Paint) {
    draw_as(Location::caller().file(), key, renderer, shapes, paint);
}

/// [`draw`], for the part of `who`: what a file with more than one kind, or
/// that draws for others, calls it in what it costs.
pub fn draw_as(
    who: &'static str,
    key: &Key,
    renderer: &mut Renderer,
    shapes: Vec<Shape>,
    paint: impl FnOnce() -> Paint,
) {
    let Some(id) = drawing(key) else {
        swap::draw(renderer, &shapes);
        return;
    };
    let shapes: Arc<[Shape]> = shapes.into();
    let part = Part {
        key: key.id(),
        number: swap::draw_part(renderer, &shapes),
        who,
        shapes,
        paint: paint(),
    };
    WINDOWS.with_borrow_mut(|windows| {
        windows.entry(id).or_default().drawn.push(part);
    });
}

pub mod cost;
#[cfg(any(test, feature = "test-fixtures"))]
pub mod rehearsal;

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use iced::{Color, Rectangle, Size, advanced::renderer::Quad};

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn quads(count: usize, wide: f32) -> Vec<Shape> {
        let quad = Quad {
            bounds: Rectangle::with_size(Size::new(wide, 2.0)),
            ..Quad::default()
        };
        vec![Shape::Quad(quad, Color::WHITE.into()); count]
    }

    /// What a test's part paints next, and at which times it was asked.
    #[derive(Clone)]
    struct Told {
        count: Rc<Cell<usize>>,
        wide: Rc<Cell<f32>>,
        after: Rc<Cell<Option<Duration>>>,
        asked: Rc<RefCell<Vec<Instant>>>,
    }

    /// A window that drew the part `key`, due at `due`, again each 50 ms.
    fn draws(window: &mut Window, key: usize, due: Instant) -> Told {
        let told = Told {
            count: Rc::new(Cell::new(2)),
            wide: Rc::new(Cell::new(1.0)),
            after: Rc::new(Cell::new(Some(MS * 50))),
            asked: Rc::default(),
        };
        let own = told.clone();
        window.asked.insert(key, due);
        window.drawn.push(Part {
            key,
            number: key as u64,
            who: "a test's",
            shapes: quads(2, 1.0).into(),
            paint: Rc::new(move |now| {
                own.asked.borrow_mut().push(now);
                Painted {
                    shapes: quads(own.count.get(), own.wide.get()),
                    due: own.after.get().map(|after| now + after),
                }
            }),
        });
        told
    }

    #[test]
    fn only_what_is_due_is_painted_and_only_what_changed_is_given() {
        let start = Instant::now();
        let given = |number: u64, wide| -> New { (number, quads(2, wide).into()) };
        let mut window = Window::default();
        let one = draws(&mut window, 1, start);
        let other = draws(&mut window, 2, start + MS * 30);
        // Painted, it's as it was: nothing to present.
        let (new, next) = window.frame(start, MS * 3).expect("alone");
        assert!(new.is_empty() && other.asked.borrow().is_empty());
        assert_eq!(next, Some(start + MS * 30), "the earliest");
        // A little early, it goes with this frame, at its own time.
        other.wide.set(4.0);
        let (new, next) = window.frame(start + MS * 28, MS * 3).expect("alone");
        assert_eq!(new, [given(2, 4.0)]);
        assert_eq!(*other.asked.borrow(), [start + MS * 30]);
        assert_eq!(next, Some(start + MS * 50));
        one.wide.set(5.0);
        let (new, _) = window.frame(start + MS * 60, MS * 3).expect("alone");
        assert_eq!(new, [given(1, 5.0)]);
    }

    #[test]
    fn a_part_that_is_told_asks_for_no_redraw_and_shows_what_changed() {
        let start = Instant::now();
        let mut window = Window::default();
        let told = draws(&mut window, 1, start);
        window.asked.clear();
        window.told.insert(1);
        let (new, next) = window.frame(start, MS * 3).expect("alone");
        assert!(new.is_empty(), "nothing to present");
        assert_eq!(next, None, "nothing wakes the window for it");
        told.wide.set(4.0);
        let (new, next) = window.frame(start + MS * 9, MS * 3).expect("alone");
        assert_eq!((new.len(), next), (1, None));
        told.after.set(None);
        assert!(window.frame(start + MS * 10, MS * 3).is_none(), "whole");
    }

    /// One told while it's in view that then draws nothing has the window's
    /// other parts and pictures go on as they did.
    #[test]
    fn a_part_told_that_drew_nothing_holds_no_other_back() {
        let start = Instant::now();
        let mut window = Window::default();
        let moves = draws(&mut window, 1, start);
        window.told.insert(2);
        moves.wide.set(4.0);
        let (new, _) = window.frame(start, Duration::ZERO).expect("alone");
        assert_eq!(new.len(), 1);
    }

    #[test]
    fn what_new_shapes_alone_cant_follow_is_drawn_whole() {
        let start = Instant::now();
        let whole = |set: &dyn Fn(&mut Window, &Told)| {
            let mut window = Window::default();
            let told = draws(&mut window, 1, start);
            told.wide.set(3.0);
            set(&mut window, &told);
            window.frame(start, Duration::ZERO).is_none()
        };
        assert!(!whole(&|_, _| {}), "a plain part isn't");
        assert!(whole(&|_, told| told.count.set(3)), "one more quad");
        assert!(whole(&|_, told| told.after.set(None)), "it stopped");
        assert!(
            whole(&|window, _| {
                window.asked.insert(7, start);
            }),
            "one that asked and wasn't drawn as a part"
        );
    }

    #[test]
    fn a_window_drawn_whole_or_closed_forgets_its_parts() {
        let id = window::Id::unique();
        let now = Instant::now();
        let count = || {
            WINDOWS.with_borrow(|windows| {
                windows
                    .get(&id)
                    .map(|window| (window.asked.len(), window.drawn.len()))
            })
        };
        begins(id, Phase::Draw);
        WINDOWS.with_borrow_mut(|windows| {
            draws(windows.get_mut(&id).expect("begun"), 1, now);
        });
        assert_eq!(count(), Some((1, 1)));
        begins(id, Phase::Update);
        assert_eq!(count(), Some((0, 1)));
        begins(id, Phase::Draw);
        assert_eq!(count(), Some((0, 0)));
        assert_eq!(frame(id, now, MS), Some((false, None)));
        begins(id, Phase::Closed);
        assert_eq!(count(), None);
    }
}
