//! A colour's saturation, brightness and hue ([`ColourPad`]).

use iced::{
    Background, Border, Color, Element, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
    keyboard::{self, key::Named},
};

use super::{
    Renderer, gradient_quad,
    press::{self, Parts, Role},
};

/// A colour as hue (0 to 360), saturation and brightness (0 to 1 each).
pub type Hsv = [f32; 3];

/// The colour of `hsv`, as 0xRRGGBB.
pub fn hsv_rgb([hue, sat, val]: Hsv) -> u32 {
    let hue = hue.rem_euclid(360.0) / 60.0;
    let chroma = val * sat;
    let x = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let channel = |c: f32| (((c + val - chroma) * 255.0).round().clamp(0.0, 255.0)) as u32;
    channel(r) << 16 | channel(g) << 8 | channel(b)
}

/// The hue, saturation and brightness of 0xRRGGBB.
pub fn rgb_hsv(rgb: u32) -> Hsv {
    let [_, r, g, b] = rgb.to_be_bytes().map(|c| f32::from(c) / 255.0);
    let max = r.max(g).max(b);
    let chroma = max - r.min(g).min(b);
    let hue = if chroma == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / chroma + 2.0)
    } else {
        60.0 * ((r - g) / chroma + 4.0)
    };
    let sat = if max == 0.0 { 0.0 } else { chroma / max };
    [hue, sat, max]
}

/// The square and strip a colour is chosen on: saturation across and
/// brightness down a square of the hue, a ring where the colour is; under
/// it the hues, a handle at the one chosen. Pressing or dragging on either
/// chooses; the colour is the caller's, kept as [`Hsv`] so a hue isn't lost
/// at grey or black. Tab goes to each, where the arrows choose.
pub struct ColourPad<'a, M> {
    hsv: Hsv,
    /// The colour of the ring round the part with the keys.
    ring: Color,
    chosen: Box<dyn Fn(Hsv) -> M + 'a>,
}

/// The square's height, the gap and the strip's.
const PAD_SQUARE: f32 = 150.0;
const PAD_GAP: f32 = 10.0;
const PAD_STRIP: f32 = 10.0;

impl<'a, M> ColourPad<'a, M> {
    pub fn new(hsv: Hsv, chosen: impl Fn(Hsv) -> M + 'a) -> Self {
        Self {
            hsv,
            ring: Color::WHITE,
            chosen: Box::new(chosen),
        }
    }

    /// Rings the part with the keys in `color`: the theme's accent.
    pub fn ring(mut self, color: Color) -> Self {
        self.ring = color;
        self
    }

    fn parts(bounds: Rectangle) -> (Rectangle, Rectangle) {
        let square = Rectangle::new(bounds.position(), Size::new(bounds.width, PAD_SQUARE));
        let strip = Rectangle::new(
            Point::new(bounds.x, bounds.y + PAD_SQUARE + PAD_GAP),
            Size::new(bounds.width, PAD_STRIP),
        );
        (square, strip)
    }

    /// The colour a point in a part chooses.
    fn at(&self, part: PadPart, bounds: Rectangle, point: Point) -> Hsv {
        let (square, strip) = Self::parts(bounds);
        let [hue, sat, val] = self.hsv;
        let across = |part: Rectangle| ((point.x - part.x) / part.width.max(1.0)).clamp(0.0, 1.0);
        match part {
            PadPart::Square => [
                hue,
                across(square),
                1.0 - ((point.y - square.y) / square.height).clamp(0.0, 1.0),
            ],
            PadPart::Strip => [across(strip) * 360.0, sat, val],
        }
    }
}

#[derive(Clone, Copy)]
enum PadPart {
    Square,
    Strip,
}

/// How far an arrow, and Page Up and Page Down, go: of the whole for
/// saturation and brightness, in degrees for the hue.
const PAD_STEP: f32 = 0.02;
const PAD_LEAP: f32 = 0.1;
const HUE_STEP: f32 = 4.0;
const HUE_LEAP: f32 = 30.0;

/// The colour a key makes of `hsv` on `part`; none for a key it doesn't
/// take.
fn keyed(part: PadPart, [hue, sat, val]: Hsv, named: Named) -> Option<Hsv> {
    let part_of = |value: f32| value.clamp(0.0, 1.0);
    let turned = |hue: f32| [hue.clamp(0.0, 360.0), sat, val];
    Some(match (part, named) {
        (PadPart::Square, Named::ArrowLeft) => [hue, part_of(sat - PAD_STEP), val],
        (PadPart::Square, Named::ArrowRight) => [hue, part_of(sat + PAD_STEP), val],
        (PadPart::Square, Named::ArrowDown) => [hue, sat, part_of(val - PAD_STEP)],
        (PadPart::Square, Named::ArrowUp) => [hue, sat, part_of(val + PAD_STEP)],
        (PadPart::Square, Named::Home) => [hue, 0.0, val],
        (PadPart::Square, Named::End) => [hue, 1.0, val],
        (PadPart::Square, Named::PageDown) => [hue, sat, part_of(val - PAD_LEAP)],
        (PadPart::Square, Named::PageUp) => [hue, sat, part_of(val + PAD_LEAP)],
        (PadPart::Strip, Named::ArrowLeft | Named::ArrowDown) => turned(hue - HUE_STEP),
        (PadPart::Strip, Named::ArrowRight | Named::ArrowUp) => turned(hue + HUE_STEP),
        (PadPart::Strip, Named::Home) => turned(0.0),
        (PadPart::Strip, Named::End) => turned(360.0),
        (PadPart::Strip, Named::PageDown) => turned(hue - HUE_LEAP),
        (PadPart::Strip, Named::PageUp) => turned(hue + HUE_LEAP),
        _ => return None,
    })
}

/// The part the button went down on, while it's down.
#[derive(Default)]
struct PadState {
    held: Option<PadPart>,
    /// The colour the drag is at, drawn before the caller has it, and
    /// whether the caller hasn't been told of it yet: it is at the next
    /// frame, once however far the pointer went, as the whole window may be
    /// drawn anew for it.
    at: Option<Hsv>,
    owed: bool,
    /// The keys' hold on the square (0) and the strip (1).
    keys: Parts,
}

impl PadState {
    fn keyed(&self) -> Option<PadPart> {
        self.keys.held().map(|part| match part {
            0 => PadPart::Square,
            _ => PadPart::Strip,
        })
    }
}

impl<M> Widget<M, Theme, Renderer> for ColourPad<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fill,
            Length::Fixed(PAD_SQUARE + PAD_GAP + PAD_STRIP),
        )
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<PadState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(PadState::default())
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(
            Length::Fill,
            PAD_SQUARE + PAD_GAP + PAD_STRIP,
            Size::ZERO,
        ))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let (square, strip) = Self::parts(layout.bounds());
        let state = tree.state.downcast_mut::<PadState>();
        let words = crate::i18n::tr("Saturation and brightness");
        state.keys.reach(0, Role::Slider, words, square, operation);
        let words = crate::i18n::tr("Hue");
        state.keys.reach(1, Role::Slider, words, strip, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let (square, strip) = Self::parts(bounds);
        let state = tree.state.downcast_mut::<PadState>();
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(_)) = event {
            state.keys.mouse(shell);
        }
        match event {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(named),
                modifiers,
                ..
            }) if modifiers.is_empty() && !shell.is_event_captured() => {
                if let Some(part) = state.keyed()
                    && let Some(hsv) = keyed(part, self.hsv, *named)
                {
                    state.keys.count();
                    if hsv != self.hsv {
                        shell.publish((self.chosen)(hsv));
                    }
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let part = if cursor.is_over(square) {
                    PadPart::Square
                } else if cursor.is_over(strip.expand(3.0)) {
                    PadPart::Strip
                } else {
                    return;
                };
                if let Some(position) = cursor.position() {
                    state.held = Some(part);
                    (state.at, state.owed) = (None, false);
                    shell.publish((self.chosen)(self.at(part, bounds, position)));
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                // Past the edge of a list it's in too, where a scrollable
                // lifts the pointer.
                if let Some(part) = state.held
                    && let Some(position) = cursor.land().position()
                {
                    state.at = Some(self.at(part, bounds, position));
                    state.owed = true;
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
            iced::Event::Window(iced::window::Event::RedrawRequested(_)) => {
                if std::mem::take(&mut state.owed)
                    && let Some(at) = state.at
                {
                    shell.publish((self.chosen)(at));
                }
            }
            // The window losing the focus too: the release may go to another.
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | iced::Event::Window(iced::window::Event::Unfocused) => {
                state.held = None;
                if let Some(at) = state.at.take()
                    && std::mem::take(&mut state.owed)
                {
                    shell.publish((self.chosen)(at));
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let (square, strip) = Self::parts(layout.bounds());
        if cursor.is_over(square) || cursor.is_over(strip.expand(3.0)) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let (square, strip) = Self::parts(layout.bounds());
        let dragged = tree.state.downcast_ref::<PadState>().at;
        let [hue, sat, val] = dragged.unwrap_or(self.hsv);
        let colour = crate::style::hex;
        // White to the hue across, then clear to black down.
        gradient_quad(
            renderer,
            square,
            8.0,
            90.0,
            &[(0.0, Color::WHITE), (1.0, colour(hsv_rgb([hue, 1.0, 1.0])))],
        );
        gradient_quad(
            renderer,
            square,
            8.0,
            180.0,
            &[(0.0, Color::TRANSPARENT), (1.0, Color::BLACK)],
        );
        let ring = Rectangle::new(
            Point::new(
                square.x + sat * square.width - 6.0,
                square.y + (1.0 - val) * square.height - 6.0,
            ),
            Size::new(12.0, 12.0),
        );
        renderer.fill_quad(
            renderer::Quad {
                bounds: ring,
                border: Border {
                    color: Color::WHITE,
                    width: 2.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            },
            Background::Color(Color::TRANSPARENT),
        );
        let hues = [
            (0.0, 0xff0000),
            (0.17, 0xffff00),
            (0.33, 0x00ff00),
            (0.5, 0x00ffff),
            (0.67, 0x0000ff),
            (0.83, 0xff00ff),
            (1.0, 0xff0000),
        ]
        .map(|(offset, rgb)| (offset, colour(rgb)));
        gradient_quad(renderer, strip, 5.0, 90.0, &hues);
        let handle = Rectangle::new(
            Point::new(strip.x + hue / 360.0 * strip.width - 4.0, strip.y - 3.0),
            Size::new(8.0, 16.0),
        );
        renderer.fill_quad(
            renderer::Quad {
                bounds: handle,
                border: Border::default().rounded(4),
                ..Default::default()
            },
            Background::Color(Color::WHITE),
        );
        // Past the handle, which is taller than the strip.
        match tree.state.downcast_ref::<PadState>().keyed() {
            Some(PadPart::Square) => press::ring(renderer, square, self.ring, 8.0, 1.0),
            Some(PadPart::Strip) => press::ring(renderer, strip, self.ring, 5.0, 4.0),
            None => {}
        }
    }
}

impl<'a, M: 'a> From<ColourPad<'a, M>> for Element<'a, M> {
    fn from(pad: ColourPad<'a, M>) -> Self {
        Element::new(pad)
    }
}

#[cfg(test)]
mod colour_tests {
    use super::*;

    #[test]
    fn colours_go_to_hsv_and_back() {
        for rgb in [
            0xff0000, 0x00ff00, 0x0000ff, 0x5865f2, 0xfde2e4, 0x000000, 0xffffff, 0x808080,
        ] {
            assert_eq!(hsv_rgb(rgb_hsv(rgb)), rgb, "{rgb:06x}");
        }
        assert_eq!(rgb_hsv(0x00ff00), [120.0, 1.0, 1.0]);
        assert_eq!(hsv_rgb([240.0, 1.0, 0.5]), 0x000080);
    }

    #[test]
    fn the_arrows_move_the_part_with_the_keys() {
        let grey = [120.0, 0.5, 0.99];
        let square = |named| keyed(PadPart::Square, grey, named);
        assert_eq!(square(Named::ArrowRight), Some([120.0, 0.52, 0.99]));
        assert_eq!(square(Named::ArrowUp), Some([120.0, 0.5, 1.0]), "its end");
        assert_eq!(square(Named::Home), Some([120.0, 0.0, 0.99]));
        assert_eq!(square(Named::Enter), None, "the dialog's");
        assert_eq!(square(Named::Tab), None, "the window's");
        let strip = |named| keyed(PadPart::Strip, grey, named);
        assert_eq!(strip(Named::ArrowLeft), Some([116.0, 0.5, 0.99]));
        assert_eq!(strip(Named::PageUp), Some([150.0, 0.5, 0.99]));
        assert_eq!(strip(Named::End), Some([360.0, 0.5, 0.99]));
    }

    /// A drag past the edge of the list the pad is in goes on to the pad's
    /// own edge, and ends as the window loses the focus.
    #[test]
    fn a_drag_goes_on_past_the_list_its_in() {
        let pad: Element<'_, Hsv> = ColourPad::new([0.0, 1.0, 1.0], |hsv| hsv).into();
        let list: Element<'_, Hsv> = crate::widgets::scroll_view(pad).height(100).into();
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(100.0, 100.0),
            list,
        );
        let mut moved = |event: mouse::Event, position: Point| {
            ui.point_at(position);
            ui.simulate([
                iced::Event::Mouse(event),
                iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
            ]);
        };
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        moved(press, Point::new(50.0, 75.0));
        let position = Point::new(50.0, 300.0);
        moved(mouse::Event::CursorMoved { position }, position);
        ui.simulate([iced::Event::Window(iced::window::Event::Unfocused)]);
        let position = Point::new(50.0, 30.0);
        ui.point_at(position);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::CursorMoved { position }),
            iced::Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            )),
        ]);
        let told: Vec<f32> = ui.into_messages().map(|[_, _, val]| val).collect();
        assert_eq!(told, [0.5, 0.0]);
    }

    /// A drag tells of the newest colour alone, once a frame, and of the
    /// last one as it's let go of.
    #[test]
    fn a_drag_tells_once_a_frame() {
        let pad: Element<'_, Hsv> = ColourPad::new([0.0, 1.0, 1.0], |hsv| hsv).into();
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(100.0, 170.0),
            pad,
        );
        let button = |event| iced::Event::Mouse(event);
        let frame = || {
            iced::Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))
        };
        ui.point_at(Point::new(10.0, 0.0));
        ui.simulate([button(mouse::Event::ButtonPressed(mouse::Button::Left))]);
        for x in [20.0, 30.0, 50.0] {
            let position = Point::new(x, 0.0);
            ui.point_at(position);
            ui.simulate([button(mouse::Event::CursorMoved { position })]);
        }
        ui.simulate([frame()]);
        ui.simulate([frame()]);
        let position = Point::new(75.0, 0.0);
        ui.point_at(position);
        ui.simulate([button(mouse::Event::CursorMoved { position })]);
        ui.simulate([button(mouse::Event::ButtonReleased(mouse::Button::Left))]);
        ui.simulate([frame()]);
        let told: Vec<u32> = ui
            .into_messages()
            .map(|[_, sat, _]| (sat * 100.0).round() as u32)
            .collect();
        assert_eq!(told, [10, 50, 75]);
    }
}
