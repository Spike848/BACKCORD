#![allow(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]
pub mod window;

mod blit;
mod engine;
mod hidden;
mod layer;
mod primitive;
mod settings;
mod text;
// BACKCORD port (patch 13): the app draws its video frames itself; see video.rs.
pub mod video;
// BACKCORD port (patch 22): frame timings for the app's trace.
pub mod timing;
// BACKCORD port (patch 26): whether this renderer may start.
mod enabled;
pub use enabled::set_enabled;
// BACKCORD port: Appearance's corner roundness.
mod corners;
pub use corners::{set_corner_scale, set_round_scale};
mod fade;
pub use fade::set_fade;
// BACKCORD port: what was drawn, drawn again once it's gone.
pub mod ghost;

#[cfg(feature = "image")]
mod raster;

#[cfg(feature = "svg")]
mod vector;

#[cfg(feature = "geometry")]
pub mod geometry;

use iced_debug as debug;
pub use iced_graphics as graphics;
pub use iced_graphics::core;

pub use layer::Layer;
pub use primitive::Primitive;
pub use settings::Settings;

#[cfg(feature = "geometry")]
pub use geometry::Geometry;

use crate::core::renderer;
use crate::core::{
    Background, Color, Font, Pixels, Point, Rectangle, Size, Transformation,
};
use crate::engine::Engine;
use crate::graphics::Viewport;
use crate::graphics::compositor;
use crate::graphics::text::{Editor, Paragraph};

/// A [`tiny-skia`] graphics renderer for [`iced`].
///
/// [`tiny-skia`]: https://github.com/RazrFalcon/tiny-skia
/// [`iced`]: https://github.com/iced-rs/iced
#[derive(Debug)]
pub struct Renderer {
    default_font: Font,
    default_text_size: Pixels,
    layers: layer::Stack,
    engine: Engine, // TODO: Shared engine
}

impl Renderer {
    pub fn new(default_font: Font, default_text_size: Pixels) -> Self {
        Self {
            default_font,
            default_text_size,
            layers: layer::Stack::new(),
            engine: Engine::new(),
        }
    }

    pub fn layers(&mut self) -> &[Layer] {
        self.layers.flush();
        self.layers.as_slice()
    }

    pub fn draw(
        &mut self,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        viewport: &Viewport,
        damage: &[Rectangle],
        background_color: Color,
    ) {
        let scale_factor = viewport.scale_factor();

        self.layers.flush();

        let regions = damage.iter().filter_map(|region| {
            // BACKCORD port (patch 38): whole pixels are drawn again, each the
            // region reaches into. At a scale that leaves its edges within
            // a pixel, the clear and what was drawn after it didn't agree
            // on that pixel, so an old border's last row stayed.
            whole_region(*region * scale_factor, viewport.physical_size())
        });
        // BACKCORD port (patches 20 and 40): what an opaque quad or picture
        // hides isn't drawn; see hidden.rs.
        let parts: Vec<_> = regions
            .flat_map(|region| {
                hidden::parts(self.layers.as_slice(), region, scale_factor, |image| {
                    self.engine.opaque(image)
                })
            })
            .collect();

        for hidden::Part { region: damage_bounds, first_layer, first } in parts {
            // BACKCORD port (patch 19): the region is cleared to the
            // background directly, as its rasterized path covered it:
            // the pixels whose centres are inside.
            if first == hidden::First::Ground {
                crate::blit::fill(
                    (
                        damage_bounds.x.round() as i32,
                        damage_bounds.y.round() as i32,
                        (damage_bounds.x + damage_bounds.width).round() as i32,
                        (damage_bounds.y + damage_bounds.height).round() as i32,
                    ),
                    engine::into_color(background_color),
                    true,
                    pixels,
                );
            }

            for (index, layer) in self.layers.iter().enumerate().skip(first_layer) {
                let Some(layer_bounds) =
                    damage_bounds.intersection(&(layer.bounds * scale_factor))
                else {
                    continue;
                };

                let (first_quad, first_image) = match first {
                    hidden::First::Quad(quad) if index == first_layer => (quad, 0),
                    // The meshes before the layer's pictures are under it too.
                    hidden::First::Image(image) if index == first_layer => {
                        (layer.quads.len(), image)
                    }
                    _ => (0, 0),
                };
                let under_image =
                    index == first_layer && matches!(first, hidden::First::Image(_));

                if !layer.quads.is_empty() {
                    let render_span = debug::render(debug::Primitive::Quad);
                    for (quad, background) in &layer.quads[first_quad..] {
                        self.engine.draw_quad(
                            quad,
                            background,
                            Transformation::scale(scale_factor),
                            pixels,
                            layer_bounds,
                        );
                    }
                    render_span.finish();
                }

                if !layer.primitives.is_empty() && !under_image {
                    let render_span = debug::render(debug::Primitive::Triangle);

                    for group in &layer.primitives {
                        let Some(group_bounds) = (group.clip_bounds()
                            * scale_factor)
                            .intersection(&layer_bounds)
                        else {
                            continue;
                        };

                        for primitive in group.as_slice() {
                            self.engine.draw_primitive(
                                primitive,
                                Transformation::scale(scale_factor)
                                    * group.transformation(),
                                pixels,
                                group_bounds,
                            );
                        }
                    }

                    render_span.finish();
                }

                if !layer.images.is_empty() {
                    let render_span = debug::render(debug::Primitive::Image);

                    for image in &layer.images[first_image..] {
                        self.engine.draw_image(
                            image,
                            Transformation::scale(scale_factor),
                            pixels,
                            layer_bounds,
                        );
                    }

                    render_span.finish();
                }

                if !layer.text.is_empty() {
                    let render_span = debug::render(debug::Primitive::Image);

                    for group in &layer.text {
                        for text in group.as_slice() {
                            self.engine.draw_text(
                                text,
                                Transformation::scale(scale_factor)
                                    * group.transformation(),
                                pixels,
                                layer_bounds,
                            );
                        }
                    }

                    render_span.finish();
                }
            }
        }

        self.engine.trim(self.layers.as_slice(), scale_factor);
    }
}

/// BACKCORD port (patch 38): `region` out to whole pixels, within a frame
/// of `size`; none if nothing of it is in the frame.
fn whole_region(region: Rectangle, size: Size<u32>) -> Option<Rectangle> {
    let left = region.x.floor().max(0.0);
    let top = region.y.floor().max(0.0);
    let right = (region.x + region.width).ceil().min(size.width as f32);
    let bottom = (region.y + region.height).ceil().min(size.height as f32);
    (left < right && top < bottom).then(|| Rectangle {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

impl core::Renderer for Renderer {
    fn start_layer(&mut self, bounds: Rectangle) {
        ghost::note(|| ghost::Command::StartLayer(bounds));
        self.layers.push_clip(bounds);
    }

    fn end_layer(&mut self) {
        ghost::note(|| ghost::Command::EndLayer);
        self.layers.pop_clip();
    }

    fn start_transformation(&mut self, transformation: Transformation) {
        ghost::note(|| ghost::Command::StartTransformation(transformation));
        self.layers.push_transformation(transformation);
    }

    fn end_transformation(&mut self) {
        ghost::note(|| ghost::Command::EndTransformation);
        self.layers.pop_transformation();
    }

    fn fill_quad(
        &mut self,
        quad: renderer::Quad,
        background: impl Into<Background>,
    ) {
        let background = background.into();
        // As asked for: playing it back rounds its corners again.
        ghost::note(|| ghost::Command::Quad(quad, background));
        // BACKCORD port: Appearance's corner roundness.
        let mut quad = quad;
        quad.border.radius = corners::corners(quad.border.radius, quad.bounds);
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_quad(quad, background, transformation);
    }

    fn reset(&mut self, new_bounds: Rectangle) {
        self.layers.reset(new_bounds);
    }

    fn allocate_image(
        &mut self,
        _handle: &core::image::Handle,
        callback: impl FnOnce(Result<core::image::Allocation, core::image::Error>)
        + Send
        + 'static,
    ) {
        #[cfg(feature = "image")]
        #[allow(unsafe_code)]
        // TODO: Concurrency
        callback(self.engine.raster_pipeline.load(_handle));

        #[cfg(not(feature = "image"))]
        callback(Err(core::image::Error::Unsupported));
    }
}

impl core::text::Renderer for Renderer {
    type Font = Font;
    type Paragraph = Paragraph;
    type Editor = Editor;

    const ICON_FONT: Font = Font::with_name("Iced-Icons");
    const CHECKMARK_ICON: char = '\u{f00c}';
    const ARROW_DOWN_ICON: char = '\u{e800}';
    const ICED_LOGO: char = '\u{e801}';
    const SCROLL_UP_ICON: char = '\u{e802}';
    const SCROLL_DOWN_ICON: char = '\u{e803}';
    const SCROLL_LEFT_ICON: char = '\u{e804}';
    const SCROLL_RIGHT_ICON: char = '\u{e805}';

    fn default_font(&self) -> Self::Font {
        self.default_font
    }

    fn default_size(&self) -> Pixels {
        self.default_text_size
    }

    fn fill_paragraph(
        &mut self,
        text: &Self::Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        ghost::note(|| {
            ghost::Command::Paragraph(
                ghost::Held::new(text),
                position,
                color,
                clip_bounds,
            )
        });
        let (layer, transformation) = self.layers.current_mut();

        layer.draw_paragraph(
            text,
            position,
            color,
            clip_bounds,
            transformation,
        );
    }

    fn fill_editor(
        &mut self,
        editor: &Self::Editor,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_editor(editor, position, color, clip_bounds, transformation);
    }

    fn fill_text(
        &mut self,
        text: core::Text,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        ghost::note(|| {
            ghost::Command::Text(text.clone(), position, color, clip_bounds)
        });
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_text(text, position, color, clip_bounds, transformation);
    }
}

impl graphics::text::Renderer for Renderer {
    fn fill_raw(&mut self, raw: graphics::text::Raw) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_text_raw(raw, transformation);
    }
}

#[cfg(feature = "geometry")]
impl graphics::geometry::Renderer for Renderer {
    type Geometry = Geometry;
    type Frame = geometry::Frame;

    fn new_frame(&self, bounds: Rectangle) -> Self::Frame {
        geometry::Frame::new(bounds)
    }

    fn draw_geometry(&mut self, geometry: Self::Geometry) {
        let (layer, transformation) = self.layers.current_mut();

        match geometry {
            Geometry::Live {
                primitives,
                images,
                text,
                clip_bounds,
            } => {
                layer.draw_primitive_group(
                    primitives,
                    clip_bounds,
                    transformation,
                );

                for image in images {
                    layer.draw_image(image, transformation);
                }

                layer.draw_text_group(text, clip_bounds, transformation);
            }
            Geometry::Cache(cache) => {
                layer.draw_primitive_cache(
                    cache.primitives,
                    cache.clip_bounds,
                    transformation,
                );

                for image in cache.images.iter() {
                    layer.draw_image(image.clone(), transformation);
                }

                layer.draw_text_cache(
                    cache.text,
                    cache.clip_bounds,
                    transformation,
                );
            }
        }
    }
}

impl graphics::mesh::Renderer for Renderer {
    fn draw_mesh(&mut self, _mesh: graphics::Mesh) {
        log::warn!("iced_tiny_skia does not support drawing meshes");
    }

    fn draw_mesh_cache(&mut self, _cache: iced_graphics::mesh::Cache) {
        log::warn!("iced_tiny_skia does not support drawing meshes");
    }
}

#[cfg(feature = "image")]
impl core::image::Renderer for Renderer {
    type Handle = core::image::Handle;

    fn load_image(
        &self,
        handle: &Self::Handle,
    ) -> Result<core::image::Allocation, core::image::Error> {
        self.engine.raster_pipeline.load(handle)
    }

    fn measure_image(
        &self,
        handle: &Self::Handle,
    ) -> Option<crate::core::Size<u32>> {
        self.engine.raster_pipeline.dimensions(handle)
    }

    fn draw_image(
        &mut self,
        image: core::Image,
        bounds: Rectangle,
        clip_bounds: Rectangle,
    ) {
        ghost::note(|| {
            ghost::Command::Image(image.clone(), bounds, clip_bounds)
        });
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_raster(image, bounds, clip_bounds, transformation);
    }
}

#[cfg(feature = "svg")]
impl core::svg::Renderer for Renderer {
    fn measure_svg(
        &self,
        handle: &core::svg::Handle,
    ) -> crate::core::Size<u32> {
        self.engine.vector_pipeline.viewport_dimensions(handle)
    }

    fn draw_svg(
        &mut self,
        svg: core::Svg,
        bounds: Rectangle,
        clip_bounds: Rectangle,
    ) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_svg(svg, bounds, clip_bounds, transformation);
    }
}

impl compositor::Default for Renderer {
    type Compositor = window::Compositor;
}

impl renderer::Headless for Renderer {
    async fn new(
        default_font: Font,
        default_text_size: Pixels,
        backend: Option<&str>,
    ) -> Option<Self> {
        // BACKCORD port (patch 26): not while the app draws with the GPU.
        if !enabled::enabled()
            || backend.is_some_and(|backend| {
                !["tiny-skia", "tiny_skia"].contains(&backend)
            })
        {
            return None;
        }

        Some(Self::new(default_font, default_text_size))
    }

    fn name(&self) -> String {
        "tiny-skia".to_owned()
    }

    fn screenshot(
        &mut self,
        size: Size<u32>,
        scale_factor: f32,
        background_color: Color,
    ) -> Vec<u8> {
        let viewport = Viewport::with_physical_size(size, scale_factor);

        window::compositor::screenshot(self, &viewport, background_color)
    }
}

#[cfg(test)]
mod tests {
    use super::Rectangle;
    use crate::core::{
        Background, Border, Color, Font, Pixels, Renderer as _, renderer::Quad,
    };
    use crate::graphics::Viewport;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle { x, y, width, height }
    }

    /// A menu closed at a zoom of 1.0714 left its border's last row on the
    /// screen: the region drawn again ended within that row of pixels.
    #[test]
    fn what_goes_at_a_zoom_leaves_no_line() {
        for scale in [1.0714, 1.1, 1.25, 1.357, 1.8] {
            let size = crate::core::Size::new(200, 160);
            let viewport = Viewport::with_physical_size(size, scale);
            let draw = |pixels: &mut [u8], menu: Option<Color>, damage: &[Rectangle]| {
                let mut renderer = super::Renderer::new(Font::default(), Pixels(16.0));
                renderer.reset(rect(0.0, 0.0, 200.0, 160.0));
                if let Some(fill) = menu {
                    renderer.fill_quad(
                        Quad {
                            bounds: rect(20.0, 20.0, 71.0, 53.0),
                            border: Border {
                                color: Color::WHITE,
                                width: 1.0,
                                radius: 6.0.into(),
                            },
                            ..Quad::default()
                        },
                        Background::Color(fill),
                    );
                }
                let mut pixels =
                    tiny_skia::PixmapMut::from_bytes(pixels, 200, 160).expect("a frame");
                renderer.draw(&mut pixels, &viewport, damage, Color::BLACK);
            };
            let whole = [rect(0.0, 0.0, 200.0, 160.0)];
            for fill in [Color::from_rgb(0.2, 0.2, 0.2), Color::from_rgba(0.2, 0.2, 0.2, 0.6)] {
                let (mut frame, mut fresh) = (vec![0; 200 * 160 * 4], vec![0; 200 * 160 * 4]);
                draw(&mut fresh, None, &whole);
                draw(&mut frame, Some(fill), &whole);
                assert!(frame != fresh, "the menu shows");
                draw(&mut frame, None, &[rect(20.0, 20.0, 71.0, 53.0)]);
                assert!(frame == fresh, "a line left at {scale} by {fill:?}");
            }
        }
    }
}
