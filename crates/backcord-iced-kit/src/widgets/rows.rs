//! A virtualized list's rows, kept by key ([`Rows`]).

use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};

use iced::{
    Element, Length, Point, Rectangle, Size, Theme, Transformation, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
};

use super::{
    Renderer,
    motion::{next_frame, redraw},
};

/// The rows of a list built near its viewport, each at its own place in the
/// list's full height (so no spacers), with their widget state kept by key.
/// iced's columns pair state with children by position: when the rows built
/// shift by one, as each new message does, every row got another row's
/// state, and every paragraph was shaped again; iced's keyed column only
/// follows one insertion or removal, not a window that slides.
///
/// A measured list ([`Rows::measured`]) lays each row out at the height its
/// content takes, stacking them down from the first row's place, and
/// reports the rows whose height differs from the one it was given, once
/// drawn, so the app can keep the real heights: a message's Markdown,
/// pictures and reactions are hard to know ahead.
pub struct Rows<'a, M> {
    keys: Vec<u64>,
    children: Vec<Element<'a, M>>,
    tops: Vec<f32>,
    heights: Vec<f32>,
    /// A placed child's left and width ([`Rows::place`]); a row spans the
    /// list.
    spans: Vec<Option<(f32, f32)>>,
    total: f32,
    measured: Option<Measure<M>>,
    /// While rows glide to their places ([`Rows::since`]): when they
    /// started, each one's way ([`Rows::push_gliding`]), and how many of
    /// the last ones pushed are leaving.
    since: Option<Instant>,
    glides: Vec<Glide>,
    leaving: usize,
    /// How long that takes, and whether those that come and leave pop.
    lasts: Duration,
    pops: bool,
    /// Whether it's cut to its box ([`Rows::clipped`]).
    clips: bool,
}

/// How long a list's rows take to glide to their places.
pub const GLIDE: Duration = Duration::from_millis(160);

/// How much is left at `now` of a way started at `since` that `lasts` so
/// long: rows are there in [`GLIDE`], and a longer way is on a soft spring.
pub fn way_left(since: Instant, now: Instant, lasts: Duration) -> f32 {
    1.0 - if lasts > super::motion::lasts(GLIDE) {
        super::come::spring(super::come::along(since, now, lasts))
    } else {
        super::motion::shown(since, now, lasts)
    }
}

/// How much of its size one lacks that pops in, before it does.
const SMALL: f32 = 0.4;

/// Whether a gliding row was in the list before, is new in it, or is gone
/// from it and only drawn on its way out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Passing {
    #[default]
    Stays,
    Comes,
    Leaves,
    /// New in it, and drawn only once there: it comes from another list,
    /// whose way here something else draws.
    Awaited,
    /// Not in it, only drawn over it on the way from a list to another.
    Flies,
}

/// A row's way to its place, as a category folds or opens over it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glide {
    /// How far below its place it starts.
    pub shift: f32,
    /// The part of the list it's cut to, its top and bottom, as the rows
    /// start and once they're there.
    pub within: Option<[(f32, f32); 2]>,
    pub passing: Passing,
}

impl Glide {
    /// All that a row placed at `top`, `height` tall, goes over: its top
    /// and its bottom.
    pub fn reach(&self, top: f32, height: f32) -> (f32, f32) {
        (
            top + self.shift.min(0.0),
            top + height + self.shift.max(0.0),
        )
    }
}

/// How a measured list reports its rows' heights, by key.
pub type Report<M> = fn(Vec<(u64, f32)>) -> M;

/// Heights a measured list found, by key, for the app to take in.
pub type Found = std::rc::Rc<RefCell<Vec<(u64, f32)>>>;

/// How a list measures its rows: see [`Rows::measured`].
struct Measure<M> {
    report: Report<M>,
    found: Found,
    /// The row (by its place among those pushed) at the view's top while
    /// someone reads earlier ones; none while the list follows its end.
    pivot: Option<usize>,
}

/// What a list keeps between builds: its rows' keys, in order, and the
/// heights measured that differ from those given, not yet reported.
#[derive(Default)]
struct RowsState {
    keys: Vec<u64>,
    differ: Vec<(u64, f32)>,
    /// The last frame's time, while rows glide.
    now: Option<Instant>,
}

impl<'a, M> Rows<'a, M> {
    pub fn new(total: f32) -> Self {
        Self {
            keys: Vec::new(),
            children: Vec::new(),
            tops: Vec::new(),
            heights: Vec::new(),
            spans: Vec::new(),
            total,
            measured: None,
            since: None,
            glides: Vec::new(),
            leaving: 0,
            lasts: super::motion::lasts(GLIDE),
            pops: false,
            clips: false,
        }
    }

    /// Rows take the height their content does. The list grows by what
    /// rows above `pivot` (all of them without one) grew, so what's in view
    /// stays put in a scrollable anchored to its end, and their heights go
    /// in `found` for the app to take in when it next updates, at no cost
    /// of a message and a view of their own. Rows from `pivot` on, from
    /// the top of the view of someone reading earlier ones, run on into
    /// the room below them instead, and their heights are reported with
    /// `report` once drawn, so the app can keep what's read in place.
    pub fn measured(mut self, report: Report<M>, found: Found, pivot: Option<usize>) -> Self {
        self.measured = Some(Measure {
            report,
            found,
            pivot,
        });
        self
    }

    pub fn push(&mut self, key: u64, top: f32, height: f32, child: impl Into<Element<'a, M>>) {
        self.keys.push(key);
        self.tops.push(top);
        self.heights.push(height);
        self.spans.push(None);
        self.children.push(child.into());
    }

    /// A row that glides to its place, as `glide` says, once the list has
    /// a start ([`Rows::since`]). One that leaves takes no events, and is
    /// pushed after all that stay.
    pub fn push_gliding(
        &mut self,
        key: u64,
        top: f32,
        height: f32,
        glide: Glide,
        child: impl Into<Element<'a, M>>,
    ) {
        self.glides.resize(self.children.len(), Glide::default());
        self.glides.push(glide);
        self.leaving += usize::from(matches!(glide.passing, Passing::Leaves | Passing::Flies));
        self.push(key, top, height, child);
    }

    /// The gliding rows started at `start`; they're there after [`GLIDE`].
    pub fn since(mut self, start: Instant) -> Self {
        self.since = Some(start);
        self
    }

    /// They're there after `lasts` instead.
    pub fn lasting(mut self, lasts: Duration) -> Self {
        self.lasts = lasts;
        self
    }

    /// Those that come grow into their places, and those that leave shrink
    /// out of them.
    pub fn popping(mut self) -> Self {
        self.pops = true;
        self
    }

    /// Cut to the list's own box, for rows placed partly out of it.
    pub fn clipped(mut self) -> Self {
        self.clips = true;
        self
    }

    /// How a row's drawn with `left` of its way to go: its size, about the
    /// start of its line.
    fn sized(&self, passing: Passing, left: f32) -> f32 {
        match passing {
            Passing::Comes if self.pops => 1.0 - SMALL * left,
            Passing::Leaves if self.pops => 1.0 - SMALL * (1.0 - left),
            _ => 1.0,
        }
    }

    /// How many of its rows are in the list, before those leaving it.
    fn staying(&self) -> usize {
        self.children.len() - self.leaving
    }

    fn glide(&self, index: usize) -> Glide {
        self.glides.get(index).copied().unwrap_or_default()
    }

    /// How much of the way is left at `now`, the last frame's time: none
    /// before the first, for a list looked at outside a window.
    fn left(&self, now: Option<Instant>) -> f32 {
        match (self.since, now) {
            (Some(since), Some(now)) => way_left(since, now, self.lasts),
            _ => 0.0,
        }
    }

    /// A child in its own box, `at` from the list's corner, rather than a
    /// row across it: a picker's tile, beside others in its row or column.
    /// Not for a measured list.
    pub fn place(&mut self, key: u64, at: Rectangle, child: impl Into<Element<'a, M>>) {
        self.push(key, at.y, at.height, child);
        if let Some(span) = self.spans.last_mut() {
            *span = Some((at.x, at.width));
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for Rows<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RowsState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(RowsState {
            keys: self.keys.clone(),
            ..RowsState::default()
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let keys = &mut tree.state.downcast_mut::<RowsState>().keys;
        if *keys == self.keys {
            for (child, state) in self.children.iter().zip(&mut tree.children) {
                state.diff(child);
            }
            return;
        }
        let mut old: HashMap<u64, Tree> = keys.drain(..).zip(tree.children.drain(..)).collect();
        for (key, child) in self.keys.iter().zip(&self.children) {
            tree.children.push(match old.remove(key) {
                Some(mut state) => {
                    state.diff(child);
                    state
                }
                None => Tree::new(child),
            });
        }
        keys.clone_from(&self.keys);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        if let Some(measure) = &self.measured {
            let loose = layout::Limits::new(Size::new(width, 0.0), Size::new(width, f32::INFINITY));
            let pivot = measure.pivot.unwrap_or(usize::MAX);
            let mut differ = Vec::new();
            let mut found = Vec::new();
            let mut grown = 0.0;
            let mut next = self.tops.first().copied().unwrap_or(0.0);
            let nodes = self
                .children
                .iter_mut()
                .zip(&mut tree.children)
                .zip(self.keys.iter().zip(&self.heights))
                .enumerate()
                .map(|(place, ((child, state), (&key, &height)))| {
                    let node = child
                        .as_widget_mut()
                        .layout(state, renderer, &loose)
                        .move_to((0.0, next));
                    // Whole pixels: a row's height in halves would put the
                    // rows after it, and in a list held to its end every
                    // row, between pixels, where pictures and round
                    // corners take the renderer's slow way.
                    let measured = node.size().height.round();
                    if (measured - height).abs() > 0.5 {
                        if place < pivot {
                            grown += measured - height;
                            found.push((key, measured));
                        } else {
                            differ.push((key, measured));
                        }
                    }
                    next += measured;
                    node
                })
                .collect();
            if !found.is_empty() {
                measure.found.borrow_mut().extend(found);
            }
            tree.state.downcast_mut::<RowsState>().differ = differ;
            return layout::Node::with_children(Size::new(width, self.total + grown), nodes);
        }
        let nodes = self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(self.tops.iter().zip(&self.heights).zip(&self.spans))
            .map(|((child, state), ((&top, &height), span))| {
                let (left, wide) = span.unwrap_or((0.0, width));
                let size = Size::new(wide, height);
                child
                    .as_widget_mut()
                    .layout(state, renderer, &layout::Limits::new(size, size))
                    .move_to((left, top))
            })
            .collect();
        layout::Node::with_children(Size::new(width, self.total), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let staying = self.staying();
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((child, state), layout) in self.children[..staying]
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                child
                    .as_widget_mut()
                    .operate(state, layout, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        // The heights measured at the last layout, once it's drawn.
        if let Some(measure) = &self.measured
            && let iced::Event::Window(iced::window::Event::RedrawRequested(_)) = event
        {
            let differ = std::mem::take(&mut tree.state.downcast_mut::<RowsState>().differ);
            if !differ.is_empty() {
                shell.publish((measure.report)(differ));
            }
        }
        // Rows gliding ask for frames until they're there, and no more.
        if let Some(since) = self.since
            && let Some(now) = redraw(event)
        {
            tree.state.downcast_mut::<RowsState>().now = Some(now);
            if now.saturating_duration_since(since) < self.lasts {
                next_frame(shell, event);
            }
        }
        // The last drawn first, as iced's stack does: a row's hover bar
        // floats over the row before it, and takes the pointer first.
        let staying = self.staying();
        for ((child, state), layout) in self.children[..staying]
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .rev()
        {
            child.as_widget_mut().update(
                state, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.children[..self.staying()]
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child
                    .as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let left = self.left(tree.state.downcast_ref::<RowsState>().now);
        if left > 0.0 {
            use iced::advanced::Renderer as _;
            let list = layout.bounds();
            let places: Vec<Layout<'_>> = layout.children().collect();
            // One row where it is on its way, seen through `seen`.
            let row = |renderer: &mut Renderer, index: usize, seen: &Rectangle| {
                let shift = Vector::new(0.0, (self.glide(index).shift * left).round());
                if !(places[index].bounds() + shift).intersects(seen) {
                    return;
                }
                let bounds = places[index].bounds();
                let size = self.sized(self.glide(index).passing, left);
                let start = Point::new(bounds.x + bounds.height / 2.0, bounds.center_y());
                let sized = Transformation::translate(
                    shift.x + start.x * (1.0 - size),
                    shift.y + start.y * (1.0 - size),
                ) * Transformation::scale(size);
                renderer.with_transformation(sized, |renderer| {
                    self.children[index].as_widget().draw(
                        &tree.children[index],
                        renderer,
                        theme,
                        style,
                        places[index],
                        cursor - shift,
                        &(*seen - shift),
                    );
                });
            };
            let mut index = 0;
            while index < places.len() {
                let glide = self.glide(index);
                if glide.passing == Passing::Awaited {
                    index += 1;
                    continue;
                }
                if glide.passing == Passing::Flies {
                    renderer.with_layer(*viewport, |renderer| row(renderer, index, viewport));
                    index += 1;
                    continue;
                }
                let Some([start, end]) = glide.within else {
                    row(renderer, index, viewport);
                    index += 1;
                    continue;
                };
                // Rows cut to the same part share its layer.
                let first = index;
                while index < places.len()
                    && self.glide(index).within == glide.within
                    && self.glide(index).passing == glide.passing
                {
                    index += 1;
                }
                let between = |start: f32, end: f32| (end + (start - end) * left).round();
                let top = between(start.0, end.0);
                let part = Rectangle {
                    x: list.x,
                    y: list.y + top,
                    width: list.width,
                    height: (between(start.1, end.1) - top).max(0.0),
                };
                let Some(part) = part.intersection(viewport) else {
                    continue;
                };
                let alpha = match glide.passing {
                    Passing::Stays | Passing::Awaited | Passing::Flies => 1.0,
                    Passing::Comes => 1.0 - left,
                    Passing::Leaves => left,
                };
                renderer.with_layer(part, |renderer| {
                    crate::renderer::faded(alpha, || {
                        for index in first..index {
                            row(renderer, index, &part);
                        }
                    });
                });
            }
            return;
        }
        let rows = |renderer: &mut Renderer, viewport: &Rectangle| {
            for ((child, state), layout) in self.children[..self.staying()]
                .iter()
                .zip(&tree.children)
                .zip(layout.children())
            {
                if layout.bounds().intersects(viewport) {
                    child
                        .as_widget()
                        .draw(state, renderer, theme, style, layout, cursor, viewport);
                }
            }
        };
        if !self.clips {
            rows(renderer, viewport);
        } else if let Some(within) = layout.bounds().intersection(viewport) {
            use iced::advanced::Renderer as _;
            renderer.with_layer(within, |renderer| rows(renderer, &within));
        }
    }

    // A tooltip inside shows (iced asks each widget for its children's overlays).
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        let staying = self.staying();
        iced::advanced::overlay::from_children(
            &mut self.children[..staying],
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: 'a> From<Rows<'a, M>> for Element<'a, M> {
    fn from(rows: Rows<'a, M>) -> Self {
        Element::new(rows)
    }
}
