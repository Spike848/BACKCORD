mod state;

use state::State;

pub use crate::core::window::{Event, Id, RedrawRequest, Settings};

use crate::conversion;
use crate::core::alignment;
use crate::core::input_method;
use crate::core::mouse;
use crate::core::renderer;
use crate::core::text;
use crate::core::theme;
use crate::core::time::Instant;
use crate::core::{
    Color, InputMethod, Padding, Point, Rectangle, Size, Text, Vector,
};
use crate::graphics::Compositor;
use crate::program::{self, Program};
use crate::runtime::window::raw_window_handle;

use winit::dpi::{LogicalPosition, LogicalSize};
use winit::monitor::MonitorHandle;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

/// BACKCORD: how long the screen's rate is taken to stay what it was.
const ASKED: Duration = Duration::from_secs(1);

/// BACKCORD: how long a screen of `rate` thousandths of a frame a second
/// shows one; one that doesn't say, or says nonsense, shows 60 a second.
fn period_of(rate: Option<u32>) -> Duration {
    let rate = rate
        .filter(|rate| (24_000..=1_000_000).contains(rate))
        .unwrap_or(60_000);
    Duration::from_secs(1_000) / rate
}

pub struct WindowManager<P, C>
where
    P: Program,
    C: Compositor<Renderer = P::Renderer>,
    P::Theme: theme::Base,
{
    aliases: BTreeMap<winit::window::WindowId, Id>,
    entries: BTreeMap<Id, Window<P, C>>,
}

impl<P, C> WindowManager<P, C>
where
    P: Program,
    C: Compositor<Renderer = P::Renderer>,
    P::Theme: theme::Base,
{
    pub fn new() -> Self {
        Self {
            aliases: BTreeMap::new(),
            entries: BTreeMap::new(),
        }
    }

    pub fn insert(
        &mut self,
        id: Id,
        window: Arc<winit::window::Window>,
        program: &program::Instance<P>,
        compositor: &mut C,
        exit_on_close_request: bool,
        system_theme: theme::Mode,
    ) -> &mut Window<P, C> {
        let state = State::new(program, id, &window, system_theme);
        let surface_size = state.physical_size();
        let surface_version = state.surface_version();
        let surface = compositor.create_surface(
            window.clone(),
            surface_size.width,
            surface_size.height,
        );
        let renderer = compositor.create_renderer();

        let _ = self.aliases.insert(window.id(), id);

        let _ = self.entries.insert(
            id,
            Window {
                raw: window,
                state,
                exit_on_close_request,
                surface,
                surface_version,
                configured: surface_size,
                renderer,
                mouse_interaction: mouse::Interaction::None,
                redraw_at: None,
                pictures_at: None,
                period: None,
                whole: true,
                pictures: false,
                presented: false,
                preedit: None,
                ime_state: None,
            },
        );

        self.entries
            .get_mut(&id)
            .expect("Get window that was just inserted")
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// BACKCORD: whether there are windows and none has shown a frame yet.
    pub fn is_opening(&self) -> bool {
        !self.is_empty()
            && self.entries.values().all(|window| !window.presented)
    }

    pub fn is_idle(&self) -> bool {
        self.entries
            .values()
            .all(|window| {
                window.redraw_at.is_none() && window.pictures_at.is_none()
            })
    }

    pub fn redraw_at(&self) -> Option<Instant> {
        self.entries
            .values()
            .flat_map(|window| [window.redraw_at, window.pictures_at])
            .flatten()
            .min()
    }

    pub fn first(&self) -> Option<&Window<P, C>> {
        self.entries.first_key_value().map(|(_id, window)| window)
    }

    pub fn iter_mut(
        &mut self,
    ) -> impl Iterator<Item = (Id, &mut Window<P, C>)> {
        self.entries.iter_mut().map(|(k, v)| (*k, v))
    }

    pub fn get(&self, id: Id) -> Option<&Window<P, C>> {
        self.entries.get(&id)
    }

    pub fn get_mut(&mut self, id: Id) -> Option<&mut Window<P, C>> {
        self.entries.get_mut(&id)
    }

    pub fn get_mut_alias(
        &mut self,
        id: winit::window::WindowId,
    ) -> Option<(Id, &mut Window<P, C>)> {
        let id = self.aliases.get(&id).copied()?;

        Some((id, self.get_mut(id)?))
    }

    pub fn last_monitor(&self) -> Option<MonitorHandle> {
        self.entries.values().last()?.raw.current_monitor()
    }

    pub fn remove(&mut self, id: Id) -> Option<Window<P, C>> {
        let window = self.entries.remove(&id)?;
        let _ = self.aliases.remove(&window.raw.id());

        Some(window)
    }
}

impl<P, C> Default for WindowManager<P, C>
where
    P: Program,
    C: Compositor<Renderer = P::Renderer>,
    P::Theme: theme::Base,
{
    fn default() -> Self {
        Self::new()
    }
}

pub struct Window<P, C>
where
    P: Program,
    C: Compositor<Renderer = P::Renderer>,
    P::Theme: theme::Base,
{
    pub raw: Arc<winit::window::Window>,
    pub state: State<P>,
    pub exit_on_close_request: bool,
    pub mouse_interaction: mouse::Interaction,
    pub surface: C::Surface,
    pub surface_version: u64,
    /// BACKCORD: the size, in pixels, its surface was last made at. Told the
    /// same one again, as when it comes back from minimized, the surface
    /// stays, and with it the last frame, which shows until the next: one
    /// made again shows nothing until then.
    pub configured: Size<u32>,
    pub renderer: P::Renderer,
    pub redraw_at: Option<Instant>,
    /// BACKCORD: when its moving pictures alone ask to be drawn again.
    pub pictures_at: Option<Instant>,
    /// BACKCORD: how long its screen shows a frame, and when it was asked.
    period: Option<(Instant, Duration)>,
    /// BACKCORD: its next redraw draws all of it.
    whole: bool,
    /// BACKCORD: its pictures asked for its next redraw.
    pictures: bool,
    /// BACKCORD: a frame of it was handed to the screen, or tried to be.
    pub presented: bool,
    preedit: Option<Preedit<P::Renderer>>,
    ime_state: Option<(Rectangle, input_method::Purpose)>,
}

impl<P, C> Window<P, C>
where
    P: Program,
    C: Compositor<Renderer = P::Renderer>,
    P::Theme: theme::Base,
{
    pub fn position(&self) -> Option<Point> {
        self.raw
            .outer_position()
            .ok()
            .map(|position| position.to_logical(self.raw.scale_factor()))
            .map(|position| Point {
                x: position.x,
                y: position.y,
            })
    }

    pub fn logical_size(&self) -> Size {
        self.state.logical_size()
    }

    /// BACKCORD: has all of it drawn again.
    pub fn redraw(&mut self) {
        self.whole = true;
        self.raw.request_redraw();
    }

    /// BACKCORD: has its moving pictures alone drawn again, unless anything
    /// else asks for a redraw before that one comes.
    pub fn redraw_pictures(&mut self) {
        self.pictures = true;
        self.raw.request_redraw();
    }

    /// BACKCORD: its pictures' frame at `now` wasn't handed to the screen, as
    /// nothing that changed shows. Handing one over is what waits for the
    /// screen: without it, what moves with its every frame would ask again
    /// at once, over and over, so the next comes with the screen's next.
    pub fn unshown(&mut self, now: Instant) {
        let Some(at) = self.pictures_at else {
            return;
        };
        let period = match self.period {
            Some((asked, period))
                if now.saturating_duration_since(asked) < ASKED =>
            {
                period
            }
            _ => {
                let period = period_of(
                    self.raw
                        .current_monitor()
                        .and_then(|screen| screen.refresh_rate_millihertz()),
                );
                self.period = Some((now, period));
                period
            }
        };
        self.pictures_at = Some(at.max(now + period));
    }

    /// BACKCORD: something of it may have changed since it was drawn, though
    /// nothing asked for a redraw: the next one, whoever asks, is whole.
    pub fn stale(&mut self) {
        self.whole = true;
    }

    /// BACKCORD: whether the redraw that came is for its pictures alone. One
    /// nobody here asked for, as the system does, is whole.
    pub fn takes_pictures(&mut self) -> bool {
        let whole = std::mem::take(&mut self.whole);
        std::mem::take(&mut self.pictures) && !whole
    }

    pub fn request_redraw(&mut self, redraw_request: RedrawRequest) {
        match redraw_request {
            RedrawRequest::NextFrame => {
                self.redraw();
                self.redraw_at = None;
            }
            RedrawRequest::At(at) => {
                self.redraw_at = Some(at);
            }
            RedrawRequest::Wait => {}
        }
    }

    pub fn request_input_method(&mut self, input_method: InputMethod) {
        match input_method {
            InputMethod::Disabled => {
                self.disable_ime();
            }
            InputMethod::Enabled {
                cursor,
                purpose,
                preedit,
            } => {
                self.enable_ime(cursor, purpose);

                if let Some(preedit) = preedit {
                    if preedit.content.is_empty() {
                        self.preedit = None;
                    } else {
                        let mut overlay =
                            self.preedit.take().unwrap_or_else(Preedit::new);

                        overlay.update(
                            cursor,
                            &preedit,
                            self.state.background_color(),
                            &self.renderer,
                        );

                        self.preedit = Some(overlay);
                    }
                } else {
                    self.preedit = None;
                }
            }
        }
    }

    pub fn update_mouse(&mut self, interaction: mouse::Interaction) {
        if interaction != self.mouse_interaction {
            if let Some(icon) = conversion::mouse_interaction(interaction) {
                self.raw.set_cursor(icon);

                if self.mouse_interaction == mouse::Interaction::Hidden {
                    self.raw.set_cursor_visible(true);
                }
            } else {
                self.raw.set_cursor_visible(false);
            }

            self.mouse_interaction = interaction;
        }
    }

    pub fn draw_preedit(&mut self) {
        if let Some(preedit) = &self.preedit {
            preedit.draw(
                &mut self.renderer,
                self.state.text_color(),
                self.state.background_color(),
                &Rectangle::new(
                    Point::ORIGIN,
                    self.state.viewport().logical_size(),
                ),
            );
        }
    }

    fn enable_ime(
        &mut self,
        cursor: Rectangle,
        purpose: input_method::Purpose,
    ) {
        if self.ime_state.is_none() {
            self.raw.set_ime_allowed(true);
        }

        if self.ime_state != Some((cursor, purpose)) {
            self.raw.set_ime_cursor_area(
                LogicalPosition::new(cursor.x, cursor.y),
                LogicalSize::new(cursor.width, cursor.height),
            );
            self.raw.set_ime_purpose(conversion::ime_purpose(purpose));

            self.ime_state = Some((cursor, purpose));
        }
    }

    fn disable_ime(&mut self) {
        if self.ime_state.is_some() {
            self.raw.set_ime_allowed(false);
            self.ime_state = None;
        }

        self.preedit = None;
    }
}

impl<P, C> raw_window_handle::HasWindowHandle for Window<P, C>
where
    P: Program,
    C: Compositor<Renderer = P::Renderer>,
{
    fn window_handle(
        &self,
    ) -> Result<
        raw_window_handle::WindowHandle<'_>,
        raw_window_handle::HandleError,
    > {
        self.raw.window_handle()
    }
}

impl<P, C> raw_window_handle::HasDisplayHandle for Window<P, C>
where
    P: Program,
    C: Compositor<Renderer = P::Renderer>,
{
    fn display_handle(
        &self,
    ) -> Result<
        raw_window_handle::DisplayHandle<'_>,
        raw_window_handle::HandleError,
    > {
        self.raw.display_handle()
    }
}

struct Preedit<Renderer>
where
    Renderer: text::Renderer,
{
    position: Point,
    content: Renderer::Paragraph,
    spans: Vec<text::Span<'static, (), Renderer::Font>>,
}

impl<Renderer> Preedit<Renderer>
where
    Renderer: text::Renderer,
{
    fn new() -> Self {
        Self {
            position: Point::ORIGIN,
            spans: Vec::new(),
            content: Renderer::Paragraph::default(),
        }
    }

    fn update(
        &mut self,
        cursor: Rectangle,
        preedit: &input_method::Preedit,
        background: Color,
        renderer: &Renderer,
    ) {
        self.position = cursor.position() + Vector::new(0.0, cursor.height);

        let background = Color {
            a: 1.0,
            ..background
        };

        let spans = match &preedit.selection {
            Some(selection) => {
                vec![
                    text::Span::new(&preedit.content[..selection.start]),
                    text::Span::new(if selection.start == selection.end {
                        "\u{200A}"
                    } else {
                        &preedit.content[selection.start..selection.end]
                    })
                    .color(background),
                    text::Span::new(&preedit.content[selection.end..]),
                ]
            }
            _ => vec![text::Span::new(&preedit.content)],
        };

        if spans != self.spans.as_slice() {
            use text::Paragraph as _;

            self.content = Renderer::Paragraph::with_spans(Text {
                content: &spans,
                bounds: Size::INFINITE,
                size: preedit
                    .text_size
                    .unwrap_or_else(|| renderer.default_size()),
                line_height: text::LineHeight::default(),
                font: renderer.default_font(),
                align_x: text::Alignment::Default,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::None,
            });

            self.spans.clear();
            self.spans
                .extend(spans.into_iter().map(text::Span::to_static));
        }
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        color: Color,
        background: Color,
        viewport: &Rectangle,
    ) {
        use text::Paragraph as _;

        if self.content.min_width() < 1.0 {
            return;
        }

        let mut bounds = Rectangle::new(
            self.position - Vector::new(0.0, self.content.min_height()),
            self.content.min_bounds(),
        );

        bounds.x = bounds
            .x
            .max(viewport.x)
            .min(viewport.x + viewport.width - bounds.width);

        bounds.y = bounds
            .y
            .max(viewport.y)
            .min(viewport.y + viewport.height - bounds.height);

        renderer.with_layer(bounds, |renderer| {
            let background = Color {
                a: 1.0,
                ..background
            };

            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    ..Default::default()
                },
                background,
            );

            renderer.fill_paragraph(
                &self.content,
                bounds.position(),
                color,
                bounds,
            );

            const UNDERLINE: f32 = 2.0;

            renderer.fill_quad(
                renderer::Quad {
                    bounds: bounds.shrink(Padding {
                        top: bounds.height - UNDERLINE,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                color,
            );

            for span_bounds in self.content.span_bounds(1) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: span_bounds
                            + (bounds.position() - Point::ORIGIN),
                        ..Default::default()
                    },
                    color,
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_lasts_as_long_as_the_screen_shows_it() {
        let millis = |rate| period_of(rate).as_secs_f64() * 1000.0;
        assert!((millis(Some(159_962)) - 6.2515).abs() < 1e-3);
        assert!((millis(Some(60_000)) - 16.6667).abs() < 1e-3);
        for unsaid in [None, Some(0), Some(1_000), Some(u32::MAX)] {
            assert_eq!(period_of(unsaid), period_of(Some(60_000)));
        }
    }
}
