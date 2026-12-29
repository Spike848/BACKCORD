//! What grows or shrinks to its new height as more or less of it shows
//! ([`unroll`]), what folds away ([`fold`]), and a popup's list whose
//! rows come and go ([`eases`]).

use std::time::{Duration, Instant};

use iced::{
    Element, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
};

use super::{
    Renderer,
    motion::{lasts, moment, next_frame, redraw},
    rail_motion::lively,
};

/// How long it takes.
const UNROLL: Duration = Duration::from_millis(280);
/// How long a popup's list takes to its new height ([`eases`]).
const EASE: Duration = Duration::from_millis(140);

/// `child`, at its own height, which it goes to from the one it had when
/// `open` changes, uncovered from its top; what's under it goes along. Any
/// other change of its height is there at once, as everything is with
/// Reduce Motion or without Phoenix animations.
pub fn unroll<'a, M: 'a>(child: impl Into<Element<'a, M>>, open: bool) -> Element<'a, M> {
    Element::new(Unroll {
        child: child.into(),
        open,
        folds: None,
        eases: false,
    })
}

/// `child`, what a popup over something holds ([`crate::popover`]), going to
/// each new height it takes: its foot stays, so its rows are where they'll be
/// at once, and its top comes to them. A popup is laid out in each frame, so
/// nothing else is laid out again for it.
pub fn eases<'a, M: 'a>(child: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Element::new(Unroll {
        child: child.into(),
        open: true,
        folds: None,
        eases: true,
    })
}

/// `child`, all of it while `open` and none of it folded: it goes from one to
/// the other as [`unroll`] does. Folded it takes nothing and nothing finds
/// it. `key` says which one it is, so another in its place is there at once.
pub fn fold<'a, M: 'a>(child: impl Into<Element<'a, M>>, open: bool, key: u64) -> Element<'a, M> {
    Element::new(Unroll {
        child: child.into(),
        open,
        folds: Some(key),
        eases: false,
    })
}

struct Unroll<'a, M> {
    child: Element<'a, M>,
    open: bool,
    /// What it is, for one that folds.
    folds: Option<u64>,
    /// It goes to every new height, not only as it opens or closes.
    eases: bool,
}

#[derive(Debug, Default)]
pub(super) struct State {
    folds: Option<u64>,
    open: Option<bool>,
    /// The height shown, and the one it goes from, since when.
    height: f32,
    way: Option<(f32, Instant)>,
    /// Its child's height last, for one that goes to each new one.
    full: Option<f32>,
}

impl State {
    /// The height at `now` of a child `full` tall.
    pub(super) fn step(&mut self, open: bool, full: f32, now: Instant) -> f32 {
        if self.open.replace(open).is_some_and(|before| before != open) && lively() {
            self.way = Some((self.height, now));
        }
        self.go(full, now, lasts(UNROLL))
    }

    /// Whether it's on its way.
    pub(super) fn moves(&self) -> bool {
        self.way.is_some()
    }

    /// The same for one that goes to each new height ([`eases`]).
    fn ease(&mut self, full: f32, now: Instant) -> f32 {
        let new = self.full.replace(full);
        if new.is_some_and(|before| (before - full).abs() > 0.5) && lively() && super::come::on() {
            self.way = Some((self.height, now));
        }
        self.go(full, now, lasts(EASE))
    }

    /// The height at `now`, on its way to `full` over `length` or there.
    fn go(&mut self, full: f32, now: Instant, length: Duration) -> f32 {
        self.height = full;
        if let Some((from, start)) = self.way {
            let along = now.saturating_duration_since(start).as_secs_f32() / length.as_secs_f32();
            if along < 1.0 && lively() {
                let left = (1.0 - along).powi(3);
                self.height = full + (from - full) * left;
            } else {
                self.way = None;
            }
        }
        self.height
    }
}

impl<M> Unroll<'_, M> {
    /// It's folded, or on its way there.
    fn folded(&self) -> bool {
        self.folds.is_some() && !self.open
    }

    /// What shows of it: all, unless it's on its way.
    fn cut(tree: &Tree, layout: Layout<'_>) -> Option<Rectangle> {
        let moving = tree.state.downcast_ref::<State>().way.is_some();
        moving.then(|| layout.bounds())
    }

    fn cursor(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor) -> mouse::Cursor {
        match Self::cut(tree, layout) {
            Some(shown) if self.folded() || !cursor.is_over(shown) => mouse::Cursor::Unavailable,
            _ => cursor,
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for Unroll<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            folds: self.folds,
            ..State::default()
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.child)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.folds != self.folds {
            *state = State {
                folds: self.folds,
                ..State::default()
            };
        }
        tree.diff_children(std::slice::from_ref(&self.child));
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.child.as_widget().size().width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        if self.folded() {
            // Nothing of it once it's there.
            let height = state.step(false, 0.0, moment());
            if state.way.is_none() {
                return layout::Node::new(Size::ZERO);
            }
            let child = self
                .child
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, limits);
            let width = child.size().width;
            return layout::Node::with_children(Size::new(width, height), vec![child]);
        }
        let child = self
            .child
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let full = child.size();
        let state = tree.state.downcast_mut::<State>();
        if self.eases {
            let height = state.ease(full.height, moment());
            let child = child.move_to((0.0, height - full.height));
            return layout::Node::with_children(Size::new(full.width, height), vec![child]);
        }
        let height = state.step(self.open, full.height, moment());
        layout::Node::with_children(Size::new(full.width, height), vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.folded() {
            return;
        }
        if let Some(child) = layout.children().next() {
            self.child
                .as_widget_mut()
                .operate(&mut tree.children[0], child, renderer, operation);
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
        if redraw(event).is_some() && tree.state.downcast_ref::<State>().way.is_some() {
            if !self.eases {
                shell.invalidate_layout();
            }
            next_frame(shell, event);
        }
        let cursor = self.cursor(tree, layout, cursor);
        if let Some(child) = layout.children().next() {
            self.child.as_widget_mut().update(
                &mut tree.children[0],
                event,
                child,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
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
        let cursor = self.cursor(tree, layout, cursor);
        layout
            .children()
            .next()
            .map_or_else(Default::default, |child| {
                self.child.as_widget().mouse_interaction(
                    &tree.children[0],
                    child,
                    cursor,
                    viewport,
                    renderer,
                )
            })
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
        let Some(child) = layout.children().next() else {
            return;
        };
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            self.child.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                child,
                cursor,
                viewport,
            );
        };
        match Self::cut(tree, layout) {
            // A layer's clip replaces the one around it.
            Some(shown) => {
                if let Some(shown) = shown.intersection(viewport) {
                    renderer.with_layer(shown, |renderer| draw(renderer, &shown));
                }
            }
            None => draw(renderer, viewport),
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
        if self.folded() {
            return None;
        }
        self.child.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::motion::set_phoenix;

    #[test]
    fn it_goes_to_its_new_height_only_as_it_opens() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        set_phoenix(true);
        let mut state = State::default();
        assert_eq!(state.step(false, 24.0, now), 24.0, "there from the first");
        assert_eq!(state.step(false, 52.0, now), 52.0, "loaded meanwhile");
        assert_eq!(state.step(true, 252.0, now), 52.0);
        let half = state.step(true, 252.0, now + ms(140));
        assert!(half > 150.0 && half < 252.0, "{half}");
        // Closed midway, it goes back from where it is.
        assert_eq!(state.step(false, 52.0, now + ms(140)), half);
        assert_eq!(state.step(false, 52.0, now + ms(500)), 52.0);
        assert!(state.way.is_none());
        set_phoenix(false);
        assert_eq!(state.step(true, 252.0, now + ms(600)), 252.0, "at once");
    }

    #[test]
    fn a_popups_list_goes_to_each_new_height_and_rests() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        set_phoenix(true);
        crate::widgets::come::set_arrivals(true);
        let mut state = State::default();
        assert_eq!(state.ease(352.0, now), 352.0, "there from the first");
        assert!(state.way.is_none());
        assert_eq!(state.ease(88.0, now), 352.0);
        let half = state.ease(88.0, now + ms(50));
        assert!(half > 88.0 && half < 352.0, "{half}");
        // Narrowed again midway, it goes on from where it is.
        assert_eq!(state.ease(44.0, now + ms(50)), half);
        assert_eq!(state.ease(44.0, now + ms(200)), 44.0);
        assert!(state.way.is_none(), "no more frames");
        crate::widgets::motion::set_reduce_motion(true);
        assert_eq!(state.ease(352.0, now + ms(300)), 352.0, "at once");
        crate::widgets::motion::set_reduce_motion(false);
        set_phoenix(false);
    }
}
