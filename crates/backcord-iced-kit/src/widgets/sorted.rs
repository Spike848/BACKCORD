//! Tiles in rows that dragging puts in another order ([`Sorted`]): a
//! board's games, a wishlist's items. The one held lifts and follows the
//! pointer, the others slide aside to open its gap, on the server rail's
//! springs, and let go it springs into it. Only their owner changes the
//! order: this says where one was let go.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use iced::{
    Border, Color, Element, Length, Point, Rectangle, Shadow, Size, Theme, Transformation, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    keyboard, window,
};

use super::{
    Renderer,
    motion::redraw,
    rail_motion::{Clock, FADE, GROW, PLACE, Spring, about, lively},
};

/// How far a pressed tile goes before it's picked up rather than clicked.
const PICKED_UP: f32 = 6.0;
/// How large the one held is.
const HELD: f32 = 1.07;
/// How near an end of its scrolling list the held one scrolls it, and how
/// fast, a second.
const EDGE: f32 = 40.0;
const EDGE_SPEED: f32 = 480.0;
/// How long one let go waits in its gap for the new order.
const SETTLES: Duration = Duration::from_millis(1500);

/// Where tiles go: how many to a row, from one to the next across and
/// down, a tile's size, and the room over the first row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slots {
    pub columns: usize,
    pub step: Size,
    pub tile: Size,
    pub top: f32,
}

impl Slots {
    pub fn at(self, index: usize) -> Point {
        Point::new(
            (index % self.columns) as f32 * self.step.width,
            self.top + (index / self.columns) as f32 * self.step.height,
        )
    }

    /// The place nearest a tile whose corner is at `corner`, among the
    /// first `count`: under their last row, that row's.
    fn nearest(self, corner: Point, count: usize) -> usize {
        let across = (corner.x / self.step.width).round().max(0.0) as usize;
        let down = ((corner.y - self.top) / self.step.height).round().max(0.0) as usize;
        let down = down.min(count.div_ceil(self.columns).max(1) - 1);
        (down * self.columns + across.min(self.columns - 1)).min(count.saturating_sub(1))
    }
}

/// Where the tile at `index` goes while the one at `from` is over `to`.
fn aside(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

/// Puts what's at `from` in `list` at `to`, as [`Sorted`] says one moved.
pub fn moved<T>(list: &mut Vec<T>, from: usize, to: usize) {
    if from < list.len() {
        let item = list.remove(from);
        list.insert(to.min(list.len()), item);
    }
}

/// See the module.
pub struct Sorted<'a, M> {
    slots: Slots,
    size: Size,
    keys: Vec<u64>,
    places: Vec<usize>,
    tiles: Vec<Element<'a, M>>,
    movable: usize,
    grip: Option<f32>,
    on_move: Option<Box<dyn Fn(usize, usize) -> M + 'a>>,
    on_lift: Option<Box<dyn Fn(Option<usize>) -> M + 'a>>,
    on_edge: Option<Box<dyn Fn(f32) -> M + 'a>>,
}

impl<'a, M> Sorted<'a, M> {
    /// Room for `count` tiles.
    pub fn new(slots: Slots, count: usize) -> Self {
        let columns = slots.columns.max(1);
        let slots = Slots { columns, ..slots };
        let across = count.min(columns).max(1) as f32;
        let down = count.div_ceil(columns).max(1) as f32;
        let gap = Size::new(
            slots.step.width - slots.tile.width,
            slots.step.height - slots.tile.height,
        );
        Self {
            slots,
            size: Size::new(
                across * slots.step.width - gap.width,
                slots.top + down * slots.step.height - gap.height,
            ),
            keys: Vec::new(),
            places: Vec::new(),
            tiles: Vec::new(),
            movable: 0,
            grip: None,
            on_move: None,
            on_lift: None,
            on_edge: None,
        }
    }

    /// The tile at `place`, known by `key` wherever it goes. A long list
    /// needs only those near its view.
    pub fn push(&mut self, key: u64, place: usize, tile: impl Into<Element<'a, M>>) {
        self.keys.push(key);
        self.places.push(place);
        self.tiles.push(tile.into());
    }

    /// The first `count` tiles drag, and one let go in another's place says
    /// so: from where, and to where once it's taken out.
    pub fn on_move(mut self, count: usize, on_move: impl Fn(usize, usize) -> M + 'a) -> Self {
        self.movable = count;
        self.on_move = Some(Box::new(on_move));
        self
    }

    /// A tile drags only by its first `width` pixels, as one that holds a
    /// field does, where dragging selects its words.
    pub fn grip(mut self, width: f32) -> Self {
        self.grip = Some(width);
        self
    }

    /// Says which tile was picked up, and none once it's let go: a list that
    /// builds only what's near its view must build that one too.
    pub fn on_lift(mut self, on_lift: impl Fn(Option<usize>) -> M + 'a) -> Self {
        self.on_lift = Some(Box::new(on_lift));
        self
    }

    /// In a list that scrolls across: says, each frame one is held near an
    /// end with more past it, how far to scroll.
    pub fn on_edge(mut self, on_edge: impl Fn(f32) -> M + 'a) -> Self {
        self.on_edge = Some(Box::new(on_edge));
        self
    }
}

/// Which way a list seen through `view`, of all of `list`, scrolls across
/// for the pointer at `x`: 0 away from its ends, or with nothing past them.
fn edge(x: f32, view: Rectangle, list: Rectangle) -> f32 {
    let right = view.x + view.width;
    if x < view.x + EDGE && view.x > list.x + 0.5 {
        -1.0
    } else if x > right - EDGE && right < list.x + list.width - 0.5 {
        1.0
    } else {
        0.0
    }
}

/// A tile on its way: where it is, its size, and how far it's lifted.
#[derive(Clone, Copy, Debug)]
struct Way {
    x: Spring,
    y: Spring,
    size: Spring,
    lift: Spring,
}

impl Way {
    fn at(place: Point) -> Self {
        Self {
            x: Spring::at(place.x),
            y: Spring::at(place.y),
            size: Spring::at(1.0),
            lift: Spring::at(0.0),
        }
    }
}

/// The tile pressed: its key and place, where on it, and once it's picked
/// up the place it's over.
#[derive(Clone, Copy, Debug)]
struct Held {
    key: u64,
    from: usize,
    grab: Vector,
    pressed: Point,
    over: Option<usize>,
}

#[derive(Debug, Default)]
struct State {
    keys: Vec<u64>,
    places: Vec<usize>,
    slots: Option<Slots>,
    ways: HashMap<u64, Way>,
    held: Option<Held>,
    pointer: Option<Point>,
    /// One let go, by key, from where to where, until the order says so.
    settling: Option<(u64, usize, usize, Instant)>,
    /// A drag ended with the button still down: the tiles don't hear the
    /// pointer until it's up, so letting go isn't a click.
    spent: bool,
    /// A drag ended as the tiles changed, which its owner isn't told yet.
    lost: bool,
    /// The last frame the held one was near an end of its list.
    edged: Option<Instant>,
    clock: Clock,
}

impl State {
    /// The tiles shown changed.
    fn take(&mut self, keys: &[u64], places: &[usize], slots: Slots) {
        let place = |key: u64| {
            let at = keys.iter().position(|known| *known == key)?;
            places.get(at).copied()
        };
        if self
            .settling
            .is_some_and(|(key, from, ..)| place(key) != Some(from))
        {
            self.settling = None;
        }
        // Its list changed under it: it springs back.
        if self
            .held
            .is_some_and(|held| place(held.key) != Some(held.from))
        {
            self.spent = self.lifted().is_some();
            self.lost |= self.spent;
            self.held = None;
        }
        let resized = self.slots.replace(slots) != Some(slots);
        if resized {
            self.ways.clear();
        }
        self.ways.retain(|key, _| keys.contains(key));
        for (key, place) in keys.iter().zip(places) {
            self.ways
                .entry(*key)
                .or_insert_with(|| Way::at(slots.at(*place)));
        }
        self.keys = keys.to_vec();
        self.places = places.to_vec();
    }

    fn lifted(&self) -> Option<(Held, usize)> {
        self.held.and_then(|held| Some((held, held.over?)))
    }

    /// The frame at `now`; whether anything still moves.
    fn step(&mut self, slots: Slots, now: Instant) -> bool {
        let since = self.clock.tick(now);
        if self
            .settling
            .is_some_and(|(.., at)| now.saturating_duration_since(at) > SETTLES)
        {
            self.settling = None;
        }
        let lifted = self.lifted();
        let gap = lifted
            .map(|(held, over)| (held.from, over))
            .or(self.settling.map(|(_, from, to, _)| (from, to)));
        let mut moving = self.settling.is_some();
        for (key, place) in self.keys.iter().zip(&self.places) {
            let Some(way) = self.ways.get_mut(key) else {
                continue;
            };
            let carried = lifted.filter(|(held, _)| held.key == *key);
            if let (Some((held, _)), Some(pointer)) = (carried, self.pointer) {
                let to = pointer - held.grab;
                way.x = Spring::at(to.x);
                way.y = Spring::at(to.y);
            } else {
                let to = slots.at(gap.map_or(*place, |(from, to)| aside(*place, from, to)));
                moving |= PLACE.go(&mut way.x, to.x, since);
                moving |= PLACE.go(&mut way.y, to.y, since);
            }
            let (size, lift) = if carried.is_some() {
                (if lively() { HELD } else { 1.0 }, 1.0)
            } else {
                (1.0, 0.0)
            };
            moving |= GROW.go(&mut way.size, size, since);
            moving |= FADE.go(&mut way.lift, lift, since);
        }
        moving
    }

    /// How far from its place a tile is drawn.
    fn off(&self, slots: Slots, index: usize) -> Vector {
        let (Some(key), Some(place)) = (self.keys.get(index), self.places.get(index)) else {
            return Vector::ZERO;
        };
        self.ways.get(key).map_or(Vector::ZERO, |way| {
            Point::new(way.x.value, way.y.value) - slots.at(*place)
        })
    }
}

impl<M: Clone> Sorted<'_, M> {
    /// The pointer as the tile at `index` sees it, drawn away from its
    /// place: none while one is carried.
    fn cursor(&self, state: &State, index: usize, cursor: mouse::Cursor) -> mouse::Cursor {
        if state.spent || state.lifted().is_some() {
            return mouse::Cursor::Unavailable;
        }
        cursor - state.off(self.slots, index)
    }

    /// The tiles in the order they're drawn, the one lifted last.
    fn order(&self, state: &State) -> Vec<usize> {
        let up = |index: &usize| {
            self.keys
                .get(*index)
                .and_then(|key| state.ways.get(key))
                .is_some_and(|way| way.lift.value > 0.004)
        };
        let mut order: Vec<usize> = (0..self.tiles.len()).collect();
        order.sort_by_key(up);
        order
    }

    fn end(&self, shell: &mut Shell<'_, M>) {
        if let Some(on_lift) = &self.on_lift {
            shell.publish(on_lift(None));
        }
        shell.request_redraw();
    }
}

impl<M: Clone> Widget<M, Theme, Renderer> for Sorted<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let mut state = State::default();
        state.take(&self.keys, &self.places, self.slots);
        tree::State::new(state)
    }

    fn children(&self) -> Vec<Tree> {
        self.tiles.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let mut old: HashMap<u64, Tree> = state
            .keys
            .iter()
            .copied()
            .zip(tree.children.drain(..))
            .collect();
        for (key, tile) in self.keys.iter().zip(&self.tiles) {
            tree.children.push(match old.remove(key) {
                Some(mut known) => {
                    known.diff(tile);
                    known
                }
                None => Tree::new(tile),
            });
        }
        state.take(&self.keys, &self.places, self.slots);
    }

    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, self.slots.tile);
        let nodes = self
            .tiles
            .iter_mut()
            .zip(&mut tree.children)
            .zip(&self.places)
            .map(|((tile, tree), place)| {
                tile.as_widget_mut()
                    .layout(tree, renderer, &limits)
                    .move_to(self.slots.at(*place))
            })
            .collect();
        layout::Node::with_children(self.size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for ((tile, tree), layout) in self
            .tiles
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            tile.as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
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
        let state = tree.state.downcast_mut::<State>();
        if std::mem::take(&mut state.lost) {
            self.end(shell);
        }
        let corner = layout.position();
        let pointer = cursor
            .land()
            .position()
            .map(|at| Point::new(at.x - corner.x, at.y - corner.y));
        if matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) {
            state.held = None;
            state.spent = false;
            if self.on_move.is_some()
                && cursor.is_over(layout.bounds())
                && let Some(at) = pointer
            {
                let grip = Size::new(
                    self.grip.unwrap_or(self.slots.tile.width),
                    self.slots.tile.height,
                );
                state.held = self.keys.iter().zip(&self.places).find_map(|(key, place)| {
                    let way = state.ways.get(key)?;
                    let from = Point::new(way.x.value, way.y.value);
                    (*place < self.movable && Rectangle::new(from, grip).contains(at)).then_some(
                        Held {
                            key: *key,
                            from: *place,
                            grab: at - from,
                            pressed: at,
                            over: None,
                        },
                    )
                });
            }
        }
        let now = redraw(event);
        let moves = matches!(event, iced::Event::Mouse(mouse::Event::CursorMoved { .. }));
        if (moves || now.is_some())
            && let (Some(held), Some(at)) = (&mut state.held, pointer)
        {
            state.pointer = Some(at);
            let by = at - held.pressed;
            if held.over.is_some() || by.x.hypot(by.y) > PICKED_UP {
                if held.over.is_none() {
                    state.settling = None;
                    if let Some(on_lift) = &self.on_lift {
                        shell.publish(on_lift(Some(held.from)));
                    }
                }
                held.over = Some(self.slots.nearest(at - held.grab, self.movable));
                if moves {
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
        }
        // Its child hears the button go up, but away from it: no click.
        let carried = state.lifted();
        for (index, layout) in layout.children().enumerate() {
            let state = tree.state.downcast_ref::<State>();
            let cursor = self.cursor(state, index, cursor);
            let viewport = *viewport - state.off(self.slots, index);
            if let (Some(tile), Some(tree)) =
                (self.tiles.get_mut(index), tree.children.get_mut(index))
            {
                tile.as_widget_mut().update(
                    tree, event, layout, cursor, renderer, clipboard, shell, &viewport,
                );
            }
        }
        let state = tree.state.downcast_mut::<State>();
        match event {
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.held = None;
                state.spent = false;
                if let Some((held, over)) = carried {
                    if over != held.from
                        && let Some(on_move) = &self.on_move
                    {
                        state.settling = Some((held.key, held.from, over, super::motion::moment()));
                        shell.publish(on_move(held.from, over));
                    }
                    self.end(shell);
                    shell.capture_event();
                }
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) if carried.is_some() => {
                state.held = None;
                state.spent = true;
                super::press::take_escape();
                self.end(shell);
                shell.capture_event();
            }
            iced::Event::Window(window::Event::Unfocused) => {
                state.held = None;
                if carried.is_some() {
                    state.spent = true;
                    self.end(shell);
                }
            }
            _ => {}
        }
        if let Some(now) = now {
            let way = match (&self.on_edge, state.lifted(), state.pointer) {
                (Some(_), Some(_), Some(at)) => edge(at.x + corner.x, *viewport, layout.bounds()),
                _ => 0.0,
            };
            let last = state.edged.take();
            if way != 0.0
                && let Some(on_edge) = &self.on_edge
            {
                state.edged = Some(now);
                let since = last.map_or(0.0, |last| {
                    now.saturating_duration_since(last).as_secs_f32().min(0.05)
                });
                if since > 0.0 {
                    shell.publish(on_edge(way * EDGE_SPEED * since));
                }
                shell.request_redraw();
            }
            let moving = state.step(self.slots, now);
            state.clock.settle(moving, shell, event);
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
        let state = tree.state.downcast_ref::<State>();
        if state.lifted().is_some() {
            return mouse::Interaction::Grabbing;
        }
        self.tiles
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
            .map(|(index, ((tile, tree), layout))| {
                let cursor = self.cursor(state, index, cursor);
                let viewport = *viewport - state.off(self.slots, index);
                tile.as_widget()
                    .mouse_interaction(tree, layout, cursor, &viewport, renderer)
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
        let state = tree.state.downcast_ref::<State>();
        let layouts: Vec<Layout<'_>> = layout.children().collect();
        for index in self.order(state) {
            let (Some(tile), Some(tree), Some(layout), Some(way)) = (
                self.tiles.get(index),
                tree.children.get(index),
                layouts.get(index),
                self.keys.get(index).and_then(|key| state.ways.get(key)),
            ) else {
                continue;
            };
            let off = state.off(self.slots, index);
            let seen = *viewport - off;
            let cursor = self.cursor(state, index, cursor);
            let draw = |renderer: &mut Renderer| {
                tile.as_widget()
                    .draw(tree, renderer, theme, style, *layout, cursor, &seen);
            };
            let (size, lift) = (way.size.value, way.lift.value.clamp(0.0, 1.0));
            let still = off.x.abs() < 0.05 && off.y.abs() < 0.05 && (size - 1.0).abs() < 0.0005;
            if still && lift < 0.004 {
                draw(renderer);
                continue;
            }
            let bounds = layout.bounds();
            let to = Transformation::translate(off.x, off.y) * about(bounds.center(), size);
            if lift < 0.004 {
                renderer.with_transformation(to, draw);
                continue;
            }
            renderer.with_layer(*viewport, |renderer| {
                renderer.with_transformation(to, |renderer| {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds,
                            border: Border::default().rounded(8.0),
                            shadow: Shadow {
                                color: Color::from_rgba(0.0, 0.0, 0.0, 0.5 * lift),
                                offset: Vector::new(0.0, 6.0 * lift),
                                blur_radius: 18.0,
                            },
                            ..renderer::Quad::default()
                        },
                        Color::TRANSPARENT,
                    );
                    draw(renderer);
                });
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        if tree.state.downcast_ref::<State>().lifted().is_some() {
            return None;
        }
        overlay::from_children(
            &mut self.tiles,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: Clone + 'a> From<Sorted<'a, M>> for Element<'a, M> {
    fn from(sorted: Sorted<'a, M>) -> Self {
        Element::new(sorted)
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::button;
    use iced_test::Simulator;

    use super::*;
    use crate::widgets::motion::set_phoenix;

    #[derive(Clone, Debug, PartialEq)]
    enum Said {
        Click(usize),
        Lift(Option<usize>),
        Move(usize, usize),
    }

    const SLOTS: Slots = Slots {
        columns: 3,
        step: Size::new(50.0, 50.0),
        tile: Size::new(40.0, 40.0),
        top: 0.0,
    };

    fn tiles<'a>() -> Element<'a, Said> {
        let mut sorted = Sorted::new(SLOTS, 6)
            .on_move(5, Said::Move)
            .on_lift(Said::Lift);
        for place in 0..6 {
            let face = iced::widget::Space::new().width(40).height(40);
            let tile = button(face).padding(0).on_press(Said::Click(place));
            sorted.push(place as u64, place, tile);
        }
        sorted.into()
    }

    /// Pressed at `from` and let go at `to`: what it says.
    fn drag(from: Point, to: Point) -> Vec<Said> {
        let mut ui =
            Simulator::with_size(iced::Settings::default(), Size::new(200.0, 200.0), tiles());
        ui.point_at(from);
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        ui.point_at(to);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::CursorMoved { position: to }),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ]);
        ui.into_messages().collect()
    }

    #[test]
    fn a_tile_dragged_moves_and_one_pressed_clicks() {
        let first = Point::new(20.0, 20.0);
        assert_eq!(drag(first, Point::new(22.0, 20.0)), [Said::Click(0)]);
        assert_eq!(
            drag(first, Point::new(70.0, 72.0)),
            [Said::Lift(Some(0)), Said::Move(0, 4), Said::Lift(None)]
        );
        assert_eq!(
            drag(first, Point::new(28.0, 22.0)),
            [Said::Lift(Some(0)), Said::Lift(None)],
            "back in its place"
        );
        // The last tile isn't one that drags, nor a place for one.
        let last = Point::new(120.0, 70.0);
        assert!(drag(last, first).is_empty());
        assert_eq!(drag(first, last)[1], Said::Move(0, 4));
    }

    /// With a grip, a tile drags by that part alone.
    #[test]
    fn a_tile_with_a_grip_drags_only_by_it() {
        let drag = |from: Point| {
            let mut sorted = Sorted::new(SLOTS, 3).on_move(3, Said::Move).grip(10.0);
            for place in 0..3 {
                let face = iced::widget::Space::new().width(40).height(40);
                sorted.push(place as u64, place, face);
            }
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                Size::new(200.0, 200.0),
                Element::from(sorted),
            );
            ui.point_at(from);
            ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
                mouse::Button::Left,
            ))]);
            let to = from + Vector::new(50.0, 0.0);
            ui.point_at(to);
            ui.simulate([
                iced::Event::Mouse(mouse::Event::CursorMoved { position: to }),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
            ui.into_messages().collect::<Vec<Said>>()
        };
        assert_eq!(drag(Point::new(5.0, 20.0)), [Said::Move(0, 1)]);
        assert!(drag(Point::new(25.0, 20.0)).is_empty());
    }

    /// Let go far under the last row, a tile goes there in the column it's
    /// over; in one row however long, past any number of tiles.
    #[test]
    fn one_let_go_under_the_tiles_keeps_its_column() {
        let at = |slots: Slots, x: f32, y: f32| slots.nearest(Point::new(x, y), 6);
        assert_eq!(at(SLOTS, 50.0, 400.0), 4);
        assert_eq!(at(SLOTS, 500.0, 400.0), 5);
        let row = Slots {
            columns: usize::MAX,
            ..SLOTS
        };
        assert_eq!(at(row, 50.0, 400.0), 1);
        assert_eq!(at(row, 5000.0, -40.0), 5);
        assert_eq!(row.at(11), Point::new(550.0, 0.0));
        assert_eq!(row.nearest(Point::ORIGIN, 0), 0);
    }

    /// The tiles change with one held: gone itself, or with its place
    /// another's, the drag ends and letting go moves nothing; one after it
    /// gone, it goes on.
    #[test]
    fn a_tile_gone_mid_drag_ends_it_only_when_places_change() {
        let held = || {
            let mut state = State::default();
            state.take(&[10, 11, 12], &[0, 1, 2], SLOTS);
            state.held = Some(Held {
                key: 11,
                from: 1,
                grab: Vector::ZERO,
                pressed: Point::ORIGIN,
                over: Some(2),
            });
            state
        };
        let mut state = held();
        state.take(&[10, 11], &[0, 1], SLOTS);
        assert!(state.lifted().is_some() && !state.lost);
        // One before it removed, itself removed, and all of them sent.
        for (keys, places) in [
            (&[11, 12][..], &[0, 1][..]),
            (&[10, 12][..], &[0, 1][..]),
            (&[][..], &[][..]),
        ] {
            let mut state = held();
            state.take(keys, places, SLOTS);
            assert!(state.lifted().is_none(), "{keys:?}");
            assert!(state.lost && state.spent, "{keys:?}");
        }
    }

    /// Held near an end of a list with more past it, it scrolls that way.
    #[test]
    fn one_held_at_an_end_scrolls_a_list_with_more_past_it() {
        let list = Rectangle::new(Point::new(10.0, 0.0), Size::new(500.0, 40.0));
        let view = |x: f32| Rectangle::new(Point::new(x, 0.0), Size::new(200.0, 40.0));
        assert!(edge(200.0, view(10.0), list) > 0.0);
        assert_eq!(edge(15.0, view(10.0), list), 0.0, "nothing before it");
        assert_eq!(edge(110.0, view(10.0), list), 0.0, "away from its ends");
        assert!(edge(115.0, view(100.0), list) < 0.0);
        assert_eq!(edge(505.0, view(310.0), list), 0.0, "at its end");
        assert_eq!(edge(15.0, list, list), 0.0, "all of it in view");
    }

    #[test]
    fn the_others_open_a_gap_and_the_order_that_comes_moves_nothing() {
        assert_eq!([0, 1, 2, 3].map(|at| aside(at, 0, 2)), [2, 0, 1, 3]);
        assert_eq!([0, 1, 2, 3].map(|at| aside(at, 3, 1)), [0, 2, 3, 1]);
        let mut list = vec!['a', 'b', 'c', 'd'];
        moved(&mut list, 0, 2);
        assert_eq!(list, ['b', 'c', 'a', 'd']);
        set_phoenix(true);
        let now = Instant::now();
        let mut state = State::default();
        state.take(&[10, 11, 12], &[0, 1, 2], SLOTS);
        state.settling = Some((10, 0, 2, now));
        for frame in 0..80 {
            state.step(SLOTS, now + Duration::from_millis(16 * frame));
        }
        let at = |state: &State, key: u64| state.ways[&key].x.value;
        assert_eq!([10, 11, 12].map(|key| at(&state, key)), [100.0, 0.0, 50.0]);
        state.take(&[11, 12, 10], &[0, 1, 2], SLOTS);
        assert!(state.settling.is_none());
        assert!(!state.step(SLOTS, now + Duration::from_millis(1400)));
        set_phoenix(false);
    }
}
