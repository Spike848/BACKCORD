//! A list whose rows are put in another order by dragging, as a server's
//! roles are: a row is taken by its handle (a strip at its left), follows
//! the pointer up or down over the others, lifted on a ground of its own,
//! and where it's let go, rounded to whole rows, is where it moves to. The
//! list only says so (`on_move`, from and to); its owner moves it. Rows
//! that may not move have no handle. A long list may give only the rows in
//! view ([`Reorder::part`]): the one being dragged goes on over those that
//! come in as it's scrolled.

use std::collections::HashMap;

use iced::{
    Background, Border, Color, Element, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
};

type Renderer = iced::Renderer;

/// A list of rows that dragging reorders.
pub struct Reorder<'a, M> {
    rows: Vec<Element<'a, M>>,
    movable: Vec<bool>,
    keys: Vec<u64>,
    handle: f32,
    lifted: Color,
    radius: f32,
    on_move: Box<dyn Fn(usize, usize) -> M + 'a>,
    on_lift: Option<Box<dyn Fn(Option<usize>) -> M + 'a>>,
    part: Option<Part>,
}

/// Which rows are given, when not all are.
struct Part {
    /// Each one's place among all, in order.
    places: Vec<usize>,
    /// How tall every row is.
    height: f32,
}

impl<'a, M: Clone> Reorder<'a, M> {
    /// `rows`, each `movable` or not; `handle` is how wide the strip at a
    /// row's left is that takes it; a row let go elsewhere sends
    /// `on_move(from, to)`.
    pub fn new(
        rows: Vec<Element<'a, M>>,
        movable: Vec<bool>,
        handle: f32,
        on_move: impl Fn(usize, usize) -> M + 'a,
    ) -> Self {
        Self {
            rows,
            movable,
            keys: Vec::new(),
            handle,
            lifted: Color::TRANSPARENT,
            radius: 0.0,
            on_move: Box::new(on_move),
            on_lift: None,
            part: None,
        }
    }

    /// The ground a row being dragged is drawn on, with round corners.
    pub fn lifted(mut self, ground: Color, radius: f32) -> Self {
        self.lifted = ground;
        self.radius = radius;
        self
    }

    /// What each row is, for rows that others may add, take away or move
    /// meanwhile: a drag ends once its row is no longer at its place.
    pub fn keys(mut self, keys: Vec<u64>) -> Self {
        self.keys = keys;
        self
    }

    /// The rows are only some of the list's, every one `height` tall:
    /// `places` says where each is among them all, in order. Whether rows
    /// may move, their keys, which it takes, and the places it sends are
    /// still of the whole list.
    pub fn part(mut self, places: Vec<usize>, height: f32) -> Self {
        self.part = Some(Part { places, height });
        self
    }

    /// Sends which row is being dragged as it's taken, and none once it's let
    /// go: a list that gives a [`part`](Self::part) keeps that row in it,
    /// scrolled out of view too.
    pub fn on_lift(mut self, on_lift: impl Fn(Option<usize>) -> M + 'a) -> Self {
        self.on_lift = Some(Box::new(on_lift));
        self
    }

    fn movable(&self, index: usize) -> bool {
        self.movable.get(index).copied().unwrap_or(false)
    }

    /// How many rows the whole list has.
    fn count(&self) -> usize {
        match self.part {
            Some(_) => self.movable.len(),
            None => self.rows.len(),
        }
    }

    /// The place in the list of the row given at `at`.
    fn place(&self, at: usize) -> usize {
        match &self.part {
            Some(part) => part.places.get(at).copied().unwrap_or(usize::MAX),
            None => at,
        }
    }

    /// Which of the rows given is at `index` in the list, if it's given.
    fn given(&self, index: usize) -> Option<usize> {
        match &self.part {
            Some(part) => part.places.binary_search(&index).ok(),
            None => (index < self.rows.len()).then_some(index),
        }
    }

    /// The given rows' keys, by which each keeps its state as others come
    /// into view; none for a list given whole, whose rows keep theirs by
    /// their place.
    fn given_keys(&self) -> Vec<u64> {
        match &self.part {
            Some(part) => part
                .places
                .iter()
                .map(|place| self.keys.get(*place).copied().unwrap_or_default())
                .collect(),
            None => Vec::new(),
        }
    }

    /// How tall the row at `index` in the list is.
    fn height(&self, layout: Layout<'_>, index: usize) -> Option<f32> {
        match &self.part {
            Some(part) => Some(part.height),
            None => Some(layout.children().nth(index)?.bounds().height),
        }
    }
}

/// The row being dragged, and what the list was as it was last drawn.
#[derive(Default)]
struct Dragging {
    /// Its place, where the press was, how far it has come.
    row: Option<(usize, f32, f32)>,
    /// Its key, where rows have one.
    key: Option<u64>,
    /// How many rows the list had, and the keys of those given of a part.
    count: usize,
    given: Vec<u64>,
}

impl<M: Clone> Widget<M, Theme, Renderer> for Reorder<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Dragging>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Dragging {
            count: self.count(),
            given: self.given_keys(),
            ..Dragging::default()
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.rows.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let given = self.given_keys();
        let dragging = tree.state.downcast_mut::<Dragging>();
        // A list of another length isn't the one being dragged: the row at
        // that place may be another now, so letting go moves nothing.
        if let Some((index, _, _)) = dragging.row
            && (dragging.count != self.count() || self.keys.get(index).copied() != dragging.key)
        {
            dragging.row = None;
        }
        dragging.count = self.count();
        if dragging.given == given {
            tree.diff_children(&self.rows);
            return;
        }
        // Others are in view: each row still here keeps its state.
        let was = std::mem::replace(&mut dragging.given, given);
        let mut was: HashMap<u64, Tree> = was.into_iter().zip(tree.children.drain(..)).collect();
        for (key, row) in dragging.given.iter().zip(&self.rows) {
            tree.children.push(match was.remove(key) {
                Some(mut state) => {
                    state.diff(row);
                    state
                }
                None => Tree::new(row),
            });
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let mut top = 0.0;
        let count = self.count() as f32;
        let whole = self.part.as_ref().map(|part| part.height * count);
        let mut nodes = Vec::with_capacity(self.rows.len());
        for (at, (row, tree)) in self.rows.iter_mut().zip(&mut tree.children).enumerate() {
            if let Some(part) = &self.part {
                top = part.places.get(at).copied().unwrap_or_default() as f32 * part.height;
            }
            let limits =
                layout::Limits::new(Size::new(width, 0.0), Size::new(width, f32::INFINITY));
            let node = row
                .as_widget_mut()
                .layout(tree, renderer, &limits)
                .move_to((0.0, top));
            top += node.size().height;
            nodes.push(node);
        }
        layout::Node::with_children(Size::new(width, whole.unwrap_or(top)), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for ((row, tree), layout) in self
            .rows
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            row.as_widget_mut()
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
        let dragging = tree.state.downcast_mut::<Dragging>();
        if let Some((index, start, offset)) = &mut dragging.row {
            let index = *index;
            match event {
                // The cursor, as the press's start: in a scrolled page or
                // under the own title bar the raw position is elsewhere.
                iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                    // Off the list too, where a scrollable lifts it.
                    if let Some(position) = cursor.land().position() {
                        *offset = position.y - *start;
                    }
                    shell.request_redraw();
                    shell.capture_event();
                }
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | iced::Event::Mouse(mouse::Event::CursorLeft) => {
                    let height = self.height(layout, index).unwrap_or(1.0);
                    let to = target(index, *offset, height, self.count());
                    dragging.row = None;
                    shell.request_redraw();
                    shell.capture_event();
                    if to != index {
                        shell.publish((self.on_move)(index, to));
                    }
                    if let Some(on_lift) = &self.on_lift {
                        shell.publish(on_lift(None));
                    }
                }
                _ => {}
            }
            return;
        }
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(position) = cursor.position()
        {
            for (at, row) in layout.children().enumerate() {
                let index = self.place(at);
                let bounds = row.bounds();
                let handle =
                    Rectangle::new(bounds.position(), Size::new(self.handle, bounds.height));
                if self.movable(index) && handle.contains(position) {
                    dragging.row = Some((index, position.y, 0.0));
                    dragging.key = self.keys.get(index).copied();
                    if let Some(on_lift) = &self.on_lift {
                        shell.publish(on_lift(Some(index)));
                    }
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
            }
        }
        for ((row, tree), layout) in self
            .rows
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            row.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
            if shell.is_event_captured() {
                return;
            }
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
        if tree.state.downcast_ref::<Dragging>().row.is_some() {
            return mouse::Interaction::Grabbing;
        }
        for (at, ((row, tree), layout)) in self
            .rows
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
        {
            let index = self.place(at);
            let bounds = layout.bounds();
            let handle = Rectangle::new(bounds.position(), Size::new(self.handle, bounds.height));
            if self.movable(index) && cursor.is_over(handle) {
                return mouse::Interaction::Grab;
            }
            let interaction = row
                .as_widget()
                .mouse_interaction(tree, layout, cursor, viewport, renderer);
            if interaction != mouse::Interaction::None {
                return interaction;
            }
        }
        mouse::Interaction::None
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
        use iced::advanced::Renderer as _;
        let dragging = tree.state.downcast_ref::<Dragging>().row;
        // The rows between the dragged one's place and where it would go
        // move aside for it, by its height.
        let aside = dragging.and_then(|(dragged, _, offset)| {
            let height = self.height(layout, dragged)?;
            let to = target(dragged, offset, height, self.count());
            Some((dragged, to, height))
        });
        for (at, ((row, tree), layout)) in self
            .rows
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
        {
            let index = self.place(at);
            let shift = match aside {
                Some((dragged, _, _)) if dragged == index => continue,
                Some((dragged, to, height)) if dragged < index && index <= to => -height,
                Some((dragged, to, height)) if to <= index && index < dragged => height,
                _ => 0.0,
            };
            if shift == 0.0 {
                row.as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            } else {
                renderer.with_translation(Vector::new(0.0, shift), |renderer| {
                    row.as_widget()
                        .draw(tree, renderer, theme, style, layout, cursor, viewport);
                });
            }
        }
        let Some((index, _, offset)) = dragging else {
            return;
        };
        let Some(at) = self.given(index) else {
            return;
        };
        let (Some(row), Some(tree), Some(layout)) = (
            self.rows.get(at),
            tree.children.get(at),
            layout.children().nth(at),
        ) else {
            return;
        };
        let moved = layout.bounds() + Vector::new(0.0, offset);
        renderer.with_layer(*viewport, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: moved,
                    border: Border::default().rounded(self.radius),
                    ..Default::default()
                },
                Background::Color(self.lifted),
            );
            renderer.with_translation(Vector::new(0.0, offset), |renderer| {
                row.as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            });
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        iced::advanced::overlay::from_children(
            &mut self.rows,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: Clone + 'a> From<Reorder<'a, M>> for Element<'a, M> {
    fn from(list: Reorder<'a, M>) -> Self {
        Element::new(list)
    }
}

/// Where row `index`, dragged `offset` down, would go among `rows`:
/// rounded to whole rows of its `height`.
fn target(index: usize, offset: f32, height: f32, rows: usize) -> usize {
    let steps = (offset / height.max(1.0)).round() as i64;
    let last = rows.saturating_sub(1) as i64;
    (index as i64 + steps).clamp(0, last) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_ends_when_a_row_comes_or_goes() {
        let rows = |count: usize| -> Element<'static, ()> {
            let rows = (0..count).map(|_| Element::from(iced::widget::Space::new()));
            Reorder::new(rows.collect(), vec![true; count], 10.0, |_, _| ()).into()
        };
        let mut tree = Tree::new(rows(3));
        tree.state.downcast_mut::<Dragging>().row = Some((1, 0.0, 50.0));
        tree.diff(rows(3));
        let held = tree.state.downcast_ref::<Dragging>().row;
        assert!(held.is_some(), "the same list drawn again");
        tree.diff(rows(2));
        assert!(tree.state.downcast_ref::<Dragging>().row.is_none());
    }

    /// One made and another deleted at once: as many rows, but another at
    /// the dragged one's place.
    #[test]
    fn a_drag_ends_when_another_row_takes_its_place() {
        let rows = |keys: &[u64]| -> Element<'static, ()> {
            let rows = keys
                .iter()
                .map(|_| Element::from(iced::widget::Space::new()));
            Reorder::new(rows.collect(), vec![true; keys.len()], 10.0, |_, _| ())
                .keys(keys.to_vec())
                .into()
        };
        let mut tree = Tree::new(rows(&[7, 8, 9]));
        let held = tree.state.downcast_mut::<Dragging>();
        (held.row, held.key) = (Some((1, 0.0, 50.0)), Some(8));
        tree.diff(rows(&[7, 8, 6]));
        assert!(tree.state.downcast_ref::<Dragging>().row.is_some());
        tree.diff(rows(&[5, 7, 8]));
        assert!(tree.state.downcast_ref::<Dragging>().row.is_none());
    }

    /// Of `count` rows, those at `places`.
    fn part(places: &[usize], count: usize) -> Reorder<'static, ()> {
        let rows = places
            .iter()
            .map(|_| Element::from(iced::widget::Space::new()));
        Reorder::new(rows.collect(), vec![true; count], 10.0, |_, _| ())
            .keys((0..count as u64).map(|place| 1000 + place).collect())
            .part(places.to_vec(), 20.0)
    }

    #[test]
    fn a_drag_goes_on_as_other_rows_come_into_view() {
        let list = |places: &[usize], count| Element::from(part(places, count));
        let mut tree = Tree::new(list(&[4, 5, 6], 100));
        let held = tree.state.downcast_mut::<Dragging>();
        (held.row, held.key) = (Some((5, 0.0, 50.0)), Some(1005));
        // Scrolled on: the dragged row is still given, before the others.
        tree.diff(list(&[5, 60, 61, 62], 100));
        let held = tree.state.downcast_ref::<Dragging>();
        assert_eq!(held.row, Some((5, 0.0, 50.0)));
        assert_eq!(held.given, [1005, 1060, 1061, 1062]);
        assert_eq!(tree.children.len(), 4);
        // A role made elsewhere meanwhile.
        tree.diff(list(&[5, 60, 61, 62], 101));
        assert!(tree.state.downcast_ref::<Dragging>().row.is_none());
    }

    #[test]
    fn a_part_knows_its_rows_places() {
        let list = part(&[5, 60, 61], 100);
        assert_eq!((list.count(), list.place(1)), (100, 60));
        assert_eq!((list.given(61), list.given(6)), (Some(2), None));
        assert!(!list.movable(list.place(9)), "no such row");
    }

    #[test]
    fn a_row_goes_to_the_whole_row_it_is_nearest() {
        assert_eq!(super::target(2, 0.0, 40.0, 5), 2);
        assert_eq!(super::target(2, 59.0, 40.0, 5), 3, "past half a row");
        assert_eq!(super::target(2, -100.0, 40.0, 5), 0);
        assert_eq!(
            super::target(2, 400.0, 40.0, 5),
            4,
            "no further than the last"
        );
    }
}
