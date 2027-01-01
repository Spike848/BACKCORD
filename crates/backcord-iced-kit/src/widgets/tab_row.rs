//! A row of tabs, each as wide as its words: while they all fit they share
//! the row's width, else the row scrolls sideways. The wheel moves it, turned
//! down or across, and so does dragging it; it shows no bar, and fades softly
//! into its ground at an edge past which there are more. The chosen tab
//! glides into view, however it was chosen.

use iced::{
    Color, Element, Font, Rectangle, Vector,
    advanced::{
        Renderer as _, Shell,
        graphics::text::Paragraph,
        mouse,
        text::{self, LineHeight, Paragraph as _, Shaping, Wrapping},
        widget::{Id, Operation, operation},
    },
    widget::scrollable::AbsoluteOffset,
    window,
};

use super::{
    At, Hooks, Inner, Renderer, Wrap, gradient_quad, moved_to,
    smooth::{GlideTo, scroll_view},
};

/// How far the pointer moves before a press on the row drags it.
const SLOP: f32 = 6.0;
/// How wide the fade at an edge is, and how far past the edge the row goes
/// on for it to be whole.
const FADE: f32 = 28.0;

/// How wide `words` are on one line.
pub fn words_width(words: &str, size: f32, font: Font) -> f32 {
    Paragraph::with_text(text::Text {
        content: words,
        bounds: iced::Size::INFINITE,
        size: size.into(),
        line_height: LineHeight::default(),
        font,
        align_x: text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::None,
    })
    .min_width()
}

/// How wide each tab is in `room`, `spacing` apart, given how wide each
/// must be: the room shared out in proportion while they fit in it, else as
/// they must be.
pub fn tab_widths(natural: &[f32], room: f32, spacing: f32) -> Vec<f32> {
    let gaps = spacing * natural.len().saturating_sub(1) as f32;
    let whole: f32 = natural.iter().sum();
    // A hair less than the room, so rounding never makes the row scroll.
    let share = (room - gaps - 0.25) / whole.max(1.0);
    natural.iter().map(|width| width * share.max(1.0)).collect()
}

/// `tabs`, a row laid out by [`tab_widths`], in `width`: named `id`, over
/// `ground`, its chosen tab `chosen.1` wide at `chosen.0` from the row's
/// start.
pub fn tab_row<'a, M: 'a>(
    id: impl Into<Id>,
    tabs: impl Into<Element<'a, M>>,
    width: f32,
    chosen: (f32, f32),
    ground: Color,
) -> Element<'a, M> {
    let id = id.into();
    let row = scroll_view(tabs).across().id(id.clone()).width(width);
    Wrap::new(row, TabRow { id, chosen, ground }).into()
}

struct TabRow {
    id: Id,
    chosen: (f32, f32),
    ground: Color,
}

/// Where the row is: how far it's scrolled, how far it can be, and how
/// much of it shows.
#[derive(Clone, Copy, Default)]
struct Place {
    offset: f32,
    most: f32,
    shown: f32,
}

/// The mouse's button held on the row: where the pointer last was, and
/// whether it drags the row.
#[derive(Clone, Copy)]
struct Held {
    x: f32,
    drags: bool,
}

#[derive(Default)]
struct RowState {
    place: Place,
    held: Option<Held>,
    shift: bool,
    /// The chosen tab last brought into view, and the room it was in.
    chosen: Option<(f32, f32, f32)>,
}

impl RowState {
    /// Whether there's more of the row than shows.
    fn scrolls(&self) -> bool {
        self.place.most > 0.5
    }

    fn drags(&self) -> bool {
        self.held.is_some_and(|held| held.drags)
    }
}

/// Finds where the row is, moved `by` first.
struct Slide {
    by: f32,
    found: Option<Place>,
}

impl Operation for Slide {
    fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn Operation)) {}

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if self.found.is_some() {
            return;
        }
        if self.by != 0.0 {
            let by = AbsoluteOffset { x: self.by, y: 0.0 };
            state.scroll_by(by, bounds, content);
        }
        self.found = Some(Place {
            offset: translation.x,
            most: (content.width - bounds.width).max(0.0),
            shown: bounds.width,
        });
    }
}

fn slide<M>(child: &mut Inner<'_, '_, M>, by: f32) -> Place {
    let mut slide = Slide { by, found: None };
    child.operate(&mut slide);
    slide.found.unwrap_or_default()
}

/// A wheel turned down, as one turned across; none for one that is across
/// already.
fn across(delta: mouse::ScrollDelta) -> Option<mouse::ScrollDelta> {
    match delta {
        mouse::ScrollDelta::Lines { x, y } if y.abs() > x.abs() => {
            Some(mouse::ScrollDelta::Lines { x: y, y: 0.0 })
        }
        mouse::ScrollDelta::Pixels { x, y } if y.abs() > x.abs() => {
            Some(mouse::ScrollDelta::Pixels { x: y, y: 0.0 })
        }
        _ => None,
    }
}

impl<M> Hooks<M> for TabRow {
    type State = RowState;

    fn update(
        &mut self,
        state: &mut RowState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        match event {
            iced::Event::Window(window::Event::RedrawRequested(_)) => {
                let place = slide(child, 0.0);
                let chosen = (self.chosen.0, self.chosen.1, place.shown);
                if state.chosen != Some(chosen) {
                    // In the row's middle, where it can be; there at once as
                    // the row first shows.
                    let first = state.chosen.replace(chosen).is_none();
                    let middle = self.chosen.0 + (self.chosen.1 - place.shown) / 2.0;
                    child.operate(&mut GlideTo {
                        id: self.id.clone(),
                        to: middle.clamp(0.0, place.most),
                        near: if first { 0.0 } else { f32::INFINITY },
                    });
                }
                child.update(shell);
                state.place = slide(child, 0.0);
                return;
            }
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
                state.shift = modifiers.shift();
            }
            // With Shift the scroller itself turns it.
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta })
                if !state.shift && state.scrolls() && at.cursor.is_over(at.bounds) =>
            {
                if let Some(delta) = across(*delta) {
                    let event = iced::Event::Mouse(mouse::Event::WheelScrolled { delta });
                    child.send(&event, at.cursor, shell);
                    return;
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.held = at
                    .cursor
                    .position_over(at.bounds)
                    .filter(|_| state.scrolls())
                    .map(|from| Held {
                        x: from.x,
                        drags: false,
                    });
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(held) = &mut state.held
                    && let Some(to) = moved_to(event, at.cursor)
                    && (held.drags || (to.x - held.x).abs() > SLOP)
                {
                    // From here on, so it doesn't start with a jump.
                    let by = if held.drags { held.x - to.x } else { 0.0 };
                    *held = Held {
                        x: to.x,
                        drags: true,
                    };
                    slide(child, by);
                    // No tab is lit under it.
                    child.send(event, mouse::Cursor::Unavailable, shell);
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
            }
            // Let go over another window, the release doesn't come here.
            iced::Event::Window(window::Event::Unfocused) => state.held = None,
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let dragged = state.drags();
                state.held = None;
                if dragged {
                    // The tab it began on isn't pressed.
                    child.send(event, mouse::Cursor::Unavailable, shell);
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
            }
            _ => {}
        }
        child.update(shell);
    }

    fn interaction(
        &self,
        state: &RowState,
        _at: At,
        child: mouse::Interaction,
    ) -> mouse::Interaction {
        if state.drags() {
            mouse::Interaction::Grabbing
        } else {
            child
        }
    }

    fn draw(
        &self,
        state: &RowState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        child(renderer);
        let Some(shown) = at.bounds.intersection(&at.viewport) else {
            return;
        };
        let Place { offset, most, .. } = state.place;
        let ground = |strength: f32| Color {
            a: self.ground.a * strength.clamp(0.0, 1.0),
            ..self.ground
        };
        let wide = FADE.min(at.bounds.width / 2.0);
        let (before, after) = (offset / FADE, (most - offset) / FADE);
        if before.max(after) <= 0.02 {
            return;
        }
        // Over the words, which a layer draws after its quads.
        renderer.with_layer(shown, |renderer| {
            if before > 0.02 {
                let edge = Rectangle {
                    width: wide,
                    ..at.bounds
                };
                let stops = [(0.0, ground(before)), (1.0, ground(0.0))];
                gradient_quad(renderer, edge, 0.0_f32, 90.0, &stops);
            }
            if after > 0.02 {
                let edge = Rectangle {
                    x: at.bounds.x + at.bounds.width - wide,
                    width: wide,
                    ..at.bounds
                };
                let stops = [(0.0, ground(0.0)), (1.0, ground(after))];
                gradient_quad(renderer, edge, 0.0_f32, 90.0, &stops);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use iced::{
        Event, Point, Settings, Size,
        widget::{Space, button, row},
    };
    use iced_test::{Simulator, selector::Candidate};

    use super::*;
    use crate::testing::Message;

    /// Six tabs of 100 px in 300 px, the one at `chosen` chosen.
    fn tabs<'a>(chosen: usize) -> Simulator<'a, Message> {
        let tab = || {
            button(Space::new().width(100).height(30))
                .padding(0)
                .on_press(Message::Nothing)
        };
        let tabs = row![tab(), tab(), tab(), tab(), tab(), tab()];
        let place = (chosen as f32 * 100.0, 100.0);
        let view = tab_row("tabs", tabs, 300.0, place, Color::BLACK);
        Simulator::with_size(Settings::default(), Size::new(300.0, 100.0), view)
    }

    fn offset(ui: &mut Simulator<'_, Message>) -> f32 {
        ui.find(|candidate: Candidate<'_>| match candidate {
            Candidate::Scrollable { translation, .. } => Some(translation.x),
            _ => None,
        })
        .expect("the row")
    }

    /// The frames of the next half second.
    fn frames(ui: &mut Simulator<'_, Message>) {
        let start = Instant::now();
        for millis in (0..500).step_by(16) {
            let at = start + Duration::from_millis(millis);
            ui.simulate([Event::Window(window::Event::RedrawRequested(at))]);
        }
    }

    fn point(ui: &mut Simulator<'_, Message>, x: f32) {
        let position = Point::new(x, 15.0);
        ui.point_at(position);
        ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
    }

    const PRESS: Event = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    const RELEASE: Event = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));

    #[test]
    fn tabs_share_the_room_while_they_fit_and_keep_their_width_past_it() {
        let spread = tab_widths(&[50.0, 100.0], 304.0, 4.0);
        assert!(
            (spread.iter().sum::<f32>() - 300.0).abs() < 0.5,
            "{spread:?}"
        );
        assert!((spread[1] - 2.0 * spread[0]).abs() < 0.01, "{spread:?}");
        assert_eq!(tab_widths(&[50.0, 100.0], 120.0, 4.0), [50.0, 100.0]);
        assert!(tab_widths(&[], 120.0, 4.0).is_empty());
    }

    #[test]
    fn the_wheel_turned_down_moves_the_row_across() {
        let mut ui = tabs(0);
        frames(&mut ui);
        assert_eq!(offset(&mut ui), 0.0);
        point(&mut ui, 150.0);
        ui.simulate([Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
        })]);
        frames(&mut ui);
        assert!(offset(&mut ui) > 20.0);
    }

    #[test]
    fn a_drag_moves_the_row_and_presses_no_tab() {
        let mut ui = tabs(0);
        frames(&mut ui);
        point(&mut ui, 250.0);
        ui.simulate([PRESS]);
        point(&mut ui, 240.0);
        point(&mut ui, 140.0);
        ui.simulate([RELEASE]);
        assert_eq!(offset(&mut ui), 100.0);
        assert_eq!(ui.into_messages().count(), 0, "no tab was pressed");
        // A press that stays is a tab's.
        let mut ui = tabs(0);
        frames(&mut ui);
        point(&mut ui, 250.0);
        ui.simulate([PRESS]);
        point(&mut ui, 252.0);
        ui.simulate([RELEASE]);
        assert_eq!(ui.into_messages().count(), 1);
    }

    #[test]
    fn the_chosen_tab_shows_in_the_middle() {
        for (chosen, at) in [(0, 0.0), (3, 200.0), (5, 300.0)] {
            let mut ui = tabs(chosen);
            frames(&mut ui);
            assert_eq!(offset(&mut ui), at, "tab {chosen}");
        }
    }

    /// Let go over another window, the release never comes here.
    #[test]
    fn a_drag_ends_as_the_window_loses_the_keys() {
        let mut ui = tabs(0);
        frames(&mut ui);
        point(&mut ui, 250.0);
        ui.simulate([PRESS]);
        point(&mut ui, 240.0);
        point(&mut ui, 200.0);
        let left = offset(&mut ui);
        ui.simulate([Event::Window(window::Event::Unfocused)]);
        point(&mut ui, 140.0);
        assert_eq!(offset(&mut ui), left);
    }
}
