use crate::core::{Color, Rectangle, Size};
use crate::graphics::compositor::{self, Information};
use crate::graphics::error::{self, Error};
use crate::graphics::{self, Shell, Viewport};
use crate::{Layer, Renderer, Settings, layer};

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

pub struct Compositor {
    context: softbuffer::Context<Box<dyn compositor::Display>>,
    settings: Settings,
}

pub struct Surface {
    window: softbuffer::Surface<
        Box<dyn compositor::Display>,
        Box<dyn compositor::Window>,
    >,
    /// BACKCORD port (14): each past frame's layers with the background it
    /// was drawn on. Stock kept one background for all of them, so after
    /// the background changed, a buffer two frames old was diffed as if it
    /// had the new one, and kept the old one where nothing else changed.
    /// Shared (patch 35): a frame in which nothing differs is the same one.
    layer_stack: VecDeque<(Arc<Vec<Layer>>, Color)>,
    max_age: u8,
}

impl crate::graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = Surface;

    async fn with_backend(
        settings: graphics::Settings,
        display: impl compositor::Display,
        _compatible_window: impl compositor::Window,
        _shell: Shell,
        backend: Option<&str>,
    ) -> Result<Self, Error> {
        // BACKCORD port (patch 26): off while the app draws with the GPU.
        if !crate::enabled::enabled() {
            return Err(Error::GraphicsAdapterNotFound {
                backend: "tiny-skia",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: "wgpu".to_owned(),
                },
            });
        }
        match backend {
            None | Some("tiny-skia") | Some("tiny_skia") => {
                Ok(new(settings.into(), display))
            }
            Some(backend) => Err(Error::GraphicsAdapterNotFound {
                backend: "tiny-skia",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: backend.to_owned(),
                },
            }),
        }
    }

    fn create_renderer(&self) -> Self::Renderer {
        Renderer::new(
            self.settings.default_font,
            self.settings.default_text_size,
        )
    }

    fn create_surface<W: compositor::Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let window = softbuffer::Surface::new(
            &self.context,
            Box::new(window.clone()) as _,
        )
        .expect("Create softbuffer surface for window");

        let mut surface = Surface {
            window,
            layer_stack: VecDeque::new(),
            max_age: 0,
        };

        if width > 0 && height > 0 {
            self.configure_surface(&mut surface, width, height);
        }

        surface
    }

    fn configure_surface(
        &mut self,
        surface: &mut Self::Surface,
        width: u32,
        height: u32,
    ) {
        surface
            .window
            .resize(
                NonZeroU32::new(width).expect("Non-zero width"),
                NonZeroU32::new(height).expect("Non-zero height"),
            )
            .expect("Resize surface");

        surface.layer_stack.clear();
    }

    fn information(&self) -> Information {
        Information {
            adapter: String::from("CPU"),
            backend: String::from("tiny-skia"),
        }
    }

    fn present(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), compositor::SurfaceError> {
        present(
            renderer,
            surface,
            viewport,
            background_color,
            on_pre_present,
        )
    }

    fn screenshot(
        &mut self,
        renderer: &mut Self::Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        screenshot(renderer, viewport, background_color)
    }
}

pub fn new(
    settings: Settings,
    display: impl compositor::Display,
) -> Compositor {
    #[allow(unsafe_code)]
    let context = softbuffer::Context::new(Box::new(display) as _)
        .expect("Create softbuffer context");

    Compositor { context, settings }
}

pub fn present(
    renderer: &mut Renderer,
    surface: &mut Surface,
    viewport: &Viewport,
    background_color: Color,
    on_pre_present: impl FnOnce(),
) -> Result<(), compositor::SurfaceError> {
    let physical_size = viewport.physical_size();
    // BACKCORD port (patch 22): the frame's timings, while a hook asks.
    let hook = crate::timing::hook();
    let start = hook.map(|_| Instant::now());

    let mut buffer = surface
        .window
        .buffer_mut()
        .map_err(|_| compositor::SurfaceError::Lost)?;
    let waited = start.map(|_| Instant::now());

    // BACKCORD port (patch 35): the oldest frame's layers, no longer needed,
    // whose room this one's are kept in.
    let mut spare = None;
    let age = buffer.age();
    let last_layers = {
        surface.max_age = surface.max_age.max(age);
        while surface.layer_stack.len() > surface.max_age as usize {
            spare = surface.layer_stack.pop_back();
        }

        if age > 0 {
            surface.layer_stack.get(age as usize - 1)
        } else {
            None
        }
    };

    let bounds = Rectangle::with_size(viewport.logical_size());
    renderer.layers.flush();
    let layers = renderer.layers.as_slice();
    let walk = walk(layers, viewport.scale_factor());
    let damage = last_layers
        .filter(|(_, last_background)| *last_background == background_color)
        .map_or_else(
            || vec![bounds],
            |(last_layers, _)| {
                merged(layer::damage(last_layers, layers), bounds, walk)
            },
        );

    // BACKCORD port (patch 23): the compositor is told what differs from
    // the frame it shows, the one presented last, not the whole window.
    // `damage` is against the buffer's own older frame, which may differ.
    let shown = if age == 1 {
        Some(physical(&damage, viewport))
    } else {
        surface
            .layer_stack
            .front()
            .filter(|(_, previous_background)| *previous_background == background_color)
            .map(|(previous, _)| {
                physical(
                    &merged(layer::damage(previous, layers), bounds, walk),
                    viewport,
                )
            })
    };

    let diffed = start.map(|_| Instant::now());
    let (mut regions, mut area) = (0, 0.0);

    if damage.is_empty() {
        if let Some(last_layers) = last_layers {
            surface.layer_stack.push_front(last_layers.clone());
        }
    } else {
        let mut kept = spare
            .and_then(|(layers, _)| Arc::try_unwrap(layers).ok())
            .unwrap_or_default();
        layers.clone_into(&mut kept);
        surface
            .layer_stack
            .push_front((Arc::new(kept), background_color));

        let mut pixels = tiny_skia::PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(&mut buffer),
            physical_size.width,
            physical_size.height,
        )
        .expect("Create pixel map");

        if hook.is_some() {
            regions = damage.len();
            area = damage.iter().map(Rectangle::area).sum();
        }

        renderer.draw(
            &mut pixels,
            viewport,
            &damage,
            background_color,
        );
    }

    let drawn = start.map(|_| Instant::now());
    let shown_area = hook.and(shown.as_ref()).map(|shown| {
        shown
            .iter()
            .map(|rect| u64::from(rect.width.get()) * u64::from(rect.height.get()))
            .sum()
    });
    on_pre_present();
    let presented = match shown {
        Some(shown) => buffer.present_with_damage(&shown),
        None => buffer.present(),
    }
    .map_err(|_| compositor::SurfaceError::Lost);
    if let (Some(hook), Some(start), Some(waited), Some(diffed), Some(drawn)) =
        (hook, start, waited, diffed, drawn)
    {
        hook(&crate::timing::Frame {
            start,
            wait: waited - start,
            diff: diffed - waited,
            draw: drawn - diffed,
            present: drawn.elapsed(),
            regions,
            area,
            shown: shown_area,
        });
    }
    presented
}

pub fn screenshot(
    renderer: &mut Renderer,
    viewport: &Viewport,
    background_color: Color,
) -> Vec<u8> {
    let size = viewport.physical_size();

    let mut offscreen_buffer: Vec<u32> =
        vec![0; size.width as usize * size.height as usize];

    renderer.draw(
        &mut tiny_skia::PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(&mut offscreen_buffer),
            size.width,
            size.height,
        )
        .expect("Create offscreen pixel map"),
        viewport,
        &[Rectangle::with_size(Size::new(
            size.width as f32,
            size.height as f32,
        ))],
        background_color,
    );

    offscreen_buffer.iter().fold(
        Vec::with_capacity(offscreen_buffer.len() * 4),
        |mut acc, pixel| {
            const A_MASK: u32 = 0xFF_00_00_00;
            const R_MASK: u32 = 0x00_FF_00_00;
            const G_MASK: u32 = 0x00_00_FF_00;
            const B_MASK: u32 = 0x00_00_00_FF;

            let a = ((A_MASK & pixel) >> 24) as u8;
            let r = ((R_MASK & pixel) >> 16) as u8;
            let g = ((G_MASK & pixel) >> 8) as u8;
            let b = (B_MASK & pixel) as u8;

            acc.extend([r, g, b, a]);
            acc
        },
    )
}

/// BACKCORD port (patch 23): `regions`, in logical pixels, as the buffer's
/// pixels they touch, within it.
fn physical(regions: &[Rectangle], viewport: &Viewport) -> Vec<softbuffer::Rect> {
    let scale = viewport.scale_factor();
    let size = viewport.physical_size();
    regions
        .iter()
        .filter_map(|region| {
            let x = ((region.x * scale).floor().max(0.0) as u32).min(size.width);
            let y = ((region.y * scale).floor().max(0.0) as u32).min(size.height);
            let right =
                (((region.x + region.width) * scale).ceil().max(0.0) as u32).min(size.width);
            let bottom =
                (((region.y + region.height) * scale).ceil().max(0.0) as u32).min(size.height);
            Some(softbuffer::Rect {
                x,
                y,
                width: NonZeroU32::new(right.saturating_sub(x))?,
                height: NonZeroU32::new(bottom.saturating_sub(y))?,
            })
        })
        .collect()
}

/// BACKCORD port (patch 31): the most regions a frame is drawn in.
const MOST_REGIONS: usize = 64;

/// BACKCORD port (patch 31): what drawing one more region costs whatever its
/// size, as the pixels (logical) that take as long: each thing in the layers
/// is looked at to see whether it's in it, about as long as a few pixels take
/// to draw. Stock took 20,000 pixels for any window.
fn walk(layers: &[Layer], scale: f32) -> f32 {
    let items: usize = layers.iter().map(Layer::items).sum();
    (items as f32 * 4.0).clamp(2_000.0, 20_000.0) / (scale * scale)
}

/// BACKCORD port (patches 9 and 31): the damaged regions inside `bounds`,
/// any two merged when drawing one region round both costs no more than
/// drawing each, and `walk` pixels more for having two: each region is drawn
/// whole, background and all, so what two share is drawn twice. No merge adds
/// to the total, unless there are more than `MOST_REGIONS`. Stock merged a region
/// only into the one before it, in order of distance from the window's
/// corner, whenever that took in no more than 20,000 pixels more: a few
/// dozen small moving parts spread over a window became all of it, and a
/// scrolled list's rows stayed apart and were drawn twice or more.
fn merged(damage: Vec<Rectangle>, bounds: Rectangle, walk: f32) -> Vec<Rectangle> {
    let mut walk = walk;
    let mut waiting: Vec<Rectangle> = damage
        .into_iter()
        .filter_map(|region| region.intersection(&bounds))
        .collect();
    loop {
        let mut regions: Vec<Rectangle> = Vec::new();
        for mut region in waiting {
            // The newest first: what's drawn one after another is mostly
            // side by side.
            while let Some(at) = regions.iter().rposition(|other| {
                region.union(other).area() <= region.area() + other.area() + walk
            }) {
                region = region.union(&regions.swap_remove(at));
            }
            regions.push(region);
        }
        if regions.len() <= MOST_REGIONS {
            return regions;
        }
        waiting = regions;
        walk *= 2.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(rect: &softbuffer::Rect) -> (u32, u32, u32, u32) {
        (rect.x, rect.y, rect.width.get(), rect.height.get())
    }

    #[test]
    fn damage_is_told_in_the_buffers_pixels_within_it() {
        let viewport = Viewport::with_physical_size(Size::new(300, 200), 1.5);
        let regions = [
            // A fractional region takes in every pixel it touches.
            Rectangle::new(crate::core::Point::new(10.2, 20.0), Size::new(10.0, 4.6)),
            // Past the edge, it stops at it.
            Rectangle::new(crate::core::Point::new(-5.0, 120.0), Size::new(50.0, 50.0)),
            // Outside, or of no size, it goes.
            Rectangle::new(crate::core::Point::new(400.0, 10.0), Size::new(10.0, 10.0)),
            Rectangle::new(crate::core::Point::new(10.0, 10.0), Size::new(0.0, 10.0)),
        ];
        let shown: Vec<_> = physical(&regions, &viewport).iter().map(rect).collect();
        assert_eq!(shown, [(15, 30, 16, 7), (0, 180, 68, 20)]);
    }

    fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(crate::core::Point::new(x, y), Size::new(width, height))
    }

    fn area(regions: &[Rectangle]) -> f32 {
        regions.iter().map(Rectangle::area).sum()
    }

    /// BACKCORD port (patch 31): many small moving parts spread over a
    /// window are drawn as themselves, not as the window.
    #[test]
    fn many_small_parts_do_not_become_the_window() {
        let window = at(0.0, 0.0, 1920.0, 1080.0);
        let parts: Vec<_> = (0..48_u8)
            .map(|part| at(f32::from(part % 8) * 240.0, f32::from(part / 8) * 180.0, 20.0, 20.0))
            .collect();
        let regions = merged(parts.clone(), window, 2_000.0);
        assert_eq!(regions.len(), 48);
        assert_eq!(area(&regions), area(&parts));
        // Where a part was and where it is are one region.
        let moved = parts.iter().flat_map(|part| [*part, Rectangle { x: part.x + 3.0, ..*part }]);
        assert_eq!(merged(moved.collect(), window, 2_000.0).len(), 48);
    }

    #[test]
    fn merging_never_draws_more_and_leaves_nothing_out() {
        let window = at(0.0, 0.0, 800.0, 600.0);
        // A scrolled list's rows, overlapping, and things about it.
        let mut parts: Vec<_> = (0..30_u8)
            .map(|row| at(10.0, f32::from(row) * 20.0, 300.0, 26.0))
            .collect();
        parts.push(at(700.0, 500.0, 30.0, 30.0));
        parts.push(at(790.0, 10.0, 60.0, 8.0));
        let walk = 4_000.0;
        let regions = merged(parts.clone(), window, walk);
        assert_eq!(regions.len(), 3, "{regions:?}");
        let cost = |regions: &[Rectangle]| area(regions) + regions.len() as f32 * walk;
        assert!(cost(&regions) <= cost(&parts));
        for part in parts.iter().filter_map(|part| part.intersection(&window)) {
            assert!(regions.iter().any(|region| part.is_within(region)), "{part:?}");
        }
    }

    #[test]
    fn a_frame_is_never_drawn_in_too_many_regions() {
        let window = at(0.0, 0.0, 4000.0, 4000.0);
        let parts = (0..900_u16)
            .map(|part| at(f32::from(part % 30) * 130.0, f32::from(part / 30) * 130.0, 4.0, 4.0))
            .collect();
        assert!(merged(parts, window, 2_000.0).len() <= MOST_REGIONS);
    }
}
