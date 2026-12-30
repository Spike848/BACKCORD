//! A [`wgpu`] renderer for [Iced].
//!
//! ![The native path of the Iced ecosystem](https://github.com/iced-rs/iced/blob/0525d76ff94e828b7b21634fa94a747022001c83/docs/graphs/native.png?raw=true)
//!
//! [`wgpu`] supports most modern graphics backends: Vulkan, Metal, DX11, and
//! DX12 (OpenGL and WebGL are still WIP). Additionally, it will support the
//! incoming [WebGPU API].
//!
//! Currently, `iced_wgpu` supports the following primitives:
//! - Text, which is rendered using [`glyphon`].
//! - Quads or rectangles, with rounded borders and a solid background color.
//! - Clip areas, useful to implement scrollables or hide overflowing content.
//! - Images and SVG, loaded from memory or the file system.
//! - Meshes of triangles, useful to draw geometry freely.
//!
//! [Iced]: https://github.com/iced-rs/iced
//! [`wgpu`]: https://github.com/gfx-rs/wgpu-rs
//! [WebGPU API]: https://gpuweb.github.io/gpuweb/
//! [`glyphon`]: https://github.com/grovesNL/glyphon
#![doc(
    html_logo_url = "https://raw.githubusercontent.com/iced-rs/iced/9ab6923e943f784985e9ef9ca28b10278297225d/docs/logo.svg"
)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![allow(missing_docs)]
/// BACKCORD port: whether the window asks for the low-power (integrated)
/// GPU rather than the fastest, set before the first window opens.
pub static LOW_POWER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// BACKCORD port: how the last window's surface presents (the backend,
/// the format and the alpha mode), for the window's own log; empty until
/// a surface is made.
pub static PRESENTS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// BACKCORD port: the graphics card the windows draw with, by its driver's
/// name, for Settings; empty until a surface is made.
pub static ADAPTER: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub mod layer;
pub mod primitive;
pub mod settings;
/// BACKCORD port: one more frame for a window that then stays still.
pub mod settle;
/// BACKCORD port: a frame that comes this soon after the last is of
/// something that moves.
const MOVING: std::time::Duration = std::time::Duration::from_millis(50);

/// BACKCORD port: how long such a frame may take to make letters it hasn't
/// drawn before.
const LETTERS_A_FRAME: std::time::Duration =
    std::time::Duration::from_micros(1500);

static ON_UNFINISHED: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>> =
    std::sync::OnceLock::new();

/// BACKCORD port: what to do when a frame was drawn without some letters:
/// have another drawn, which has them.
pub fn on_unfinished(wake: impl Fn() + Send + Sync + 'static) {
    let _ = ON_UNFINISHED.set(Box::new(wake));
}

pub mod glass;
/// BACKCORD port: new frames of moving pictures in a window already drawn.
pub mod swap;
/// BACKCORD port: what the windows have the graphics card draw.
pub mod tally;
pub mod timing;
pub mod window;
// BACKCORD port: whether this renderer may start.
mod enabled;
pub use enabled::set_enabled;

// BACKCORD port: the device's errors to the app's log.
mod errors;
pub use errors::{
    device_lost, on_device_lost, panic_is_the_devices, pretend_device_lost,
    set_error_report,
};

// BACKCORD port: the adapters looked for before the window is made.
mod ahead;
pub use ahead::{Step, let_go_ahead, start_ahead, wait_for_card};

mod memory;
pub use memory::{GpuMemory, gpu_memory, last_gpu_memory, want_gpu_memory};
// BACKCORD port: how much text the frames prepared, and how much they kept.
pub use text::text_layers;
// BACKCORD port: Appearance's corner roundness.
mod corners;
pub use corners::{set_corner_scale, set_round_scale};
mod fade;
pub use fade::set_fade;
// BACKCORD port: what was drawn, drawn again once it's gone.
pub mod ghost;

#[cfg(feature = "geometry")]
pub mod geometry;

mod belt;
mod buffer;
// BACKCORD port: a window kept, drawn on where it changed.
mod canvas;
mod color;
// BACKCORD port: where the layers show round the solid boxes over them.
pub mod covered;
mod engine;
mod quad;
mod text;
mod triangle;

#[cfg(any(feature = "image", feature = "svg"))]
#[path = "image/mod.rs"]
mod image;
#[cfg(feature = "image")]
pub use image::set_packed;

#[cfg(not(any(feature = "image", feature = "svg")))]
#[path = "image/null.rs"]
mod image;

use buffer::Buffer;

use iced_debug as debug;
pub use iced_graphics as graphics;
pub use iced_graphics::core;

pub use wgpu;

pub use engine::Engine;
pub use layer::Layer;
pub use primitive::Primitive;
pub use settings::Settings;

#[cfg(feature = "geometry")]
pub use geometry::Geometry;

use crate::core::renderer;
use crate::core::{
    Background, Color, Font, Pixels, Point, Rectangle, Size, Transformation,
};
use crate::graphics::mesh;
use crate::graphics::text::{Editor, Paragraph};
use crate::graphics::{Shell, Viewport};

/// A [`wgpu`] graphics renderer for [`iced`].
///
/// [`wgpu`]: https://github.com/gfx-rs/wgpu-rs
/// [`iced`]: https://github.com/iced-rs/iced
pub struct Renderer {
    engine: Engine,

    default_font: Font,
    default_text_size: Pixels,
    layers: layer::Stack,

    quad: quad::State,
    /// BACKCORD port: made with the first mesh drawn.
    triangle: Option<triangle::State>,
    text: text::State,
    text_viewport: text::Viewport,

    #[cfg(any(feature = "svg", feature = "image"))]
    image: image::State,

    // TODO: Centralize all the image feature handling
    #[cfg(any(feature = "svg", feature = "image"))]
    image_cache: std::cell::RefCell<image::Cache>,

    staging_belt: crate::belt::StagingBelt,
    /// BACKCORD port: the size and scale the layers were last prepared at,
    /// with nothing drawn in them since.
    prepared: Option<(Size<u32>, f32)>,
    /// BACKCORD port: words were put in the layers since they were prepared.
    words: bool,
    /// BACKCORD port: where what was put in the layers since the last frame
    /// shows, in pixels, while there's a canvas.
    changed: Vec<Rectangle<u32>>,
    /// BACKCORD port: what the frame being drawn is for, if all of it is
    /// there, and what the one on the screen was.
    drawing: Option<canvas::Seen>,
    screen: Option<canvas::Seen>,
    /// BACKCORD port: when its last frame was drawn for the window.
    presented: Option<std::time::Instant>,
    /// BACKCORD port: where the frames that change little are drawn, when
    /// it's asked for.
    canvas: Option<canvas::Canvas>,
    /// BACKCORD port: how many shaders of the application's own its last
    /// frame had.
    shaders: usize,
    /// BACKCORD port: the thread that has the driver give memory back.
    resting: std::sync::Arc<Resting>,
    /// BACKCORD port: until when it keeps what it doesn't draw.
    settling: settle::Window,
}

impl Renderer {
    pub fn new(
        engine: Engine,
        default_font: Font,
        default_text_size: Pixels,
    ) -> Self {
        Self {
            default_font,
            default_text_size,
            layers: layer::Stack::new(),

            quad: quad::State::new(),
            triangle: None,
            text: text::State::new(),
            text_viewport: engine.text_pipeline.create_viewport(&engine.device),
            prepared: None,
            words: false,
            changed: Vec::new(),
            drawing: None,
            screen: None,
            presented: None,
            canvas: canvas::wanted().then(canvas::Canvas::default),
            shaders: 0,
            resting: std::sync::Arc::default(),
            settling: settle::Window::new(),

            #[cfg(any(feature = "svg", feature = "image"))]
            image: image::State::new(canvas::wanted()),

            #[cfg(any(feature = "svg", feature = "image"))]
            image_cache: std::cell::RefCell::new(engine.create_image_cache()),

            // TODO: Resize belt smartly (?)
            // It would be great if the `StagingBelt` API exposed methods
            // for introspection to detect when a resize may be worth it.
            staging_belt: crate::belt::StagingBelt::new(
                buffer::MAX_WRITE_SIZE as u64,
            ),

            engine,
        }
    }

    /// BACKCORD port: the layer to draw in, and how.
    fn layer(&mut self) -> (&mut Layer, Transformation) {
        self.prepared = None;
        self.layers.current_mut()
    }

    fn draw(
        &mut self,
        clear_color: Option<Color>,
        target: &wgpu::TextureView,
        viewport: &Viewport,
        changed: Option<Vec<Rectangle<u32>>>,
    ) -> wgpu::CommandEncoder {
        let mut encoder = self.engine.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor {
                label: Some("iced_wgpu encoder"),
            },
        );

        #[cfg(any(feature = "svg", feature = "image"))]
        let missing = self.image.missing.len();
        self.prepare(&mut encoder, viewport);
        // BACKCORD port: the window's frame, on its canvas if it can be.
        let kept = changed.is_some_and(|changed| {
            // A picture that wasn't there may be now, and the other way
            // round.
            #[cfg(any(feature = "svg", feature = "image"))]
            let late = {
                let late = self.image.missing.clone();
                drop(self.image.missing.drain(..missing));
                late
            };
            #[cfg(not(any(feature = "svg", feature = "image")))]
            let late: Vec<Rectangle> = Vec::new();
            self.render_on_canvas(
                &mut encoder,
                target,
                clear_color,
                viewport,
                &changed,
                &late,
            )
        });
        if !kept {
            self.render(&mut encoder, target, clear_color, viewport);
        }
        if tally::wanted() {
            let shown = covered::shown(
                self.layers.iter(),
                viewport.physical_size(),
                viewport.scale_factor(),
            );
            tally::presented(self.layers.iter(), &shown, viewport);
        }

        // BACKCORD port: the same frame again, for the glass over it.
        if let Some(copy) =
            glass::target(&self.engine.device, self.engine.format, viewport)
        {
            let view =
                copy.create_view(&wgpu::TextureViewDescriptor::default());
            self.render(
                &mut encoder,
                &view,
                glass::ground(clear_color),
                viewport,
            );
            glass::copy(&mut encoder, &copy);
        }

        self.quad.trim();
        if let Some(triangle) = &mut self.triangle {
            triangle.trim();
        }
        self.text.trim();

        // TODO: Provide window id (?)
        self.engine.trim();

        #[cfg(any(feature = "svg", feature = "image"))]
        {
            self.image.trim();
            self.image_cache.get_mut().trim();
        }

        // A stream or a camera ended: what it had on the card goes though
        // the window then stays still, with no frame to end.
        let shaders =
            self.layers.iter().map(|layer| layer.primitives.len()).sum();
        let fewer = std::mem::replace(&mut self.shaders, shaders) > shaders;
        #[cfg(feature = "image")]
        let fewer = self.image_cache.get_mut().video_ended() || fewer;
        if fewer {
            self.give_back();
        }

        encoder
    }

    pub fn present(
        &mut self,
        clear_color: Option<Color>,
        _format: wgpu::TextureFormat,
        frame: &wgpu::TextureView,
        viewport: &Viewport,
    ) -> wgpu::SubmissionIndex {
        // BACKCORD port: while something moves, letters never drawn before
        // come over a few frames rather than hold one up.
        let now = std::time::Instant::now();
        let moving = self
            .presented
            .replace(now)
            .is_some_and(|last| now - last < MOVING);
        let text = &self.engine.text_pipeline;
        text.limit(moving.then_some(LETTERS_A_FRAME));
        swap::presented();
        self.screen = None;
        self.drawing = clear_color.map(|color| canvas::Seen::of(viewport, color));
        self.take_in(viewport);
        let changed = self
            .canvas
            .is_some()
            .then(|| std::mem::take(&mut self.changed));
        let encoder = self.draw(clear_color, frame, viewport, changed);
        let text = &self.engine.text_pipeline;
        text.limit(None);
        #[cfg(any(feature = "svg", feature = "image"))]
        if !self.image.missing.is_empty() {
            self.drawing = None;
        }
        if text.unfinished() {
            self.drawing = None;
            if let Some(canvas) = &mut self.canvas {
                canvas.anew();
            }
            if let Some(wake) = ON_UNFINISHED.get() {
                wake();
            }
        }

        let submission = self.submit(encoder);
        self.settle();
        submission
    }

    /// BACKCORD port: says until when this window keeps what it draws no
    /// more, so one more frame comes by then though it stays still. The last
    /// of those has the driver give the memory back.
    fn settle(&mut self) {
        let waits = self.staging_belt.waits();
        #[cfg(any(feature = "svg", feature = "image"))]
        let waits = waits.max(self.image_cache.get_mut().waits());
        if self.settling.drew(waits) {
            self.give_back();
        }
    }

    /// BACKCORD port: a drawn frame's commands to the GPU, with what they
    /// copy from, the pictures' own staging belt included.
    fn submit(
        &mut self,
        encoder: wgpu::CommandEncoder,
    ) -> wgpu::SubmissionIndex {
        let started = std::time::Instant::now();
        self.staging_belt.finish();
        #[cfg(any(feature = "svg", feature = "image"))]
        self.image_cache.get_mut().finish();

        let submission = self.engine.queue.submit([encoder.finish()]);
        glass::submitted(&self.engine.device);

        self.staging_belt.recall();
        #[cfg(any(feature = "svg", feature = "image"))]
        self.image_cache.get_mut().recall();
        timing::add("handing over", started);

        submission
    }

    /// BACKCORD port: gives back what only a window that shows needs: its
    /// pictures' textures, the buffers they were uploaded through, those its
    /// layers are drawn from, the last frame's layers, which hold the
    /// pictures' own pixels, and what the primitives' pipelines keep for
    /// what nothing draws any more (a stream's textures). The next frame,
    /// which iced draws anew, uploads again what it draws.
    pub(crate) fn release(&mut self) {
        self.layers = layer::Stack::new();
        self.prepared = None;
        self.changed.clear();
        self.screen = None;
        self.quad = quad::State::new();
        self.triangle = None;
        if let Some(canvas) = &mut self.canvas {
            canvas.release();
        }
        self.text.release();
        #[cfg(any(feature = "svg", feature = "image"))]
        {
            self.image = image::State::new(self.canvas.is_some());
            *self.image_cache.get_mut() = self.engine.create_image_cache();
        }
        self.staging_belt =
            crate::belt::StagingBelt::new(buffer::MAX_WRITE_SIZE as u64);
        self.shaders = 0;
        let _ = self.settling.drew(None);
        self.give_back();
    }

    /// BACKCORD port: has the driver give back what was let go of
    /// ([`give_back`]).
    fn give_back(&self) {
        give_back(
            self.engine.device.clone(),
            self.engine.queue.clone(),
            std::sync::Arc::downgrade(&self.engine.primitive_storage),
            self.resting.clone(),
        );
    }

    /// Renders the current surface to an offscreen buffer.
    ///
    /// Returns RGBA bytes of the texture data.
    pub fn screenshot(
        &mut self,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        #[derive(Clone, Copy, Debug)]
        struct BufferDimensions {
            width: u32,
            height: u32,
            unpadded_bytes_per_row: usize,
            padded_bytes_per_row: usize,
        }

        impl BufferDimensions {
            fn new(size: Size<u32>) -> Self {
                let unpadded_bytes_per_row = size.width as usize * 4; //slice of buffer per row; always RGBA
                let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize; //256
                let padded_bytes_per_row_padding = (alignment
                    - unpadded_bytes_per_row % alignment)
                    % alignment;
                let padded_bytes_per_row =
                    unpadded_bytes_per_row + padded_bytes_per_row_padding;

                Self {
                    width: size.width,
                    height: size.height,
                    unpadded_bytes_per_row,
                    padded_bytes_per_row,
                }
            }
        }

        let dimensions = BufferDimensions::new(viewport.physical_size());

        let texture_extent = wgpu::Extent3d {
            width: dimensions.width,
            height: dimensions.height,
            depth_or_array_layers: 1,
        };

        let texture =
            self.engine.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("iced_wgpu.offscreen.source_texture"),
                size: texture_extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.engine.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self.draw(Some(background_color), &view, viewport, None);

        let texture = crate::color::convert(
            &self.engine.device,
            &mut encoder,
            texture,
            if graphics::color::GAMMA_CORRECTION {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
        );

        let output_buffer =
            self.engine.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("iced_wgpu.offscreen.output_texture_buffer"),
                size: (dimensions.padded_bytes_per_row
                    * dimensions.height as usize) as u64,
                usage: wgpu::BufferUsages::MAP_READ
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });

        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &output_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(dimensions.padded_bytes_per_row as u32),
                    rows_per_image: None,
                },
            },
            texture_extent,
        );

        let index = self.submit(encoder);

        let slice = output_buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});

        let _ = self.engine.device.poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: None,
        });

        let mapped_buffer = slice.get_mapped_range();

        mapped_buffer.chunks(dimensions.padded_bytes_per_row).fold(
            vec![],
            |mut acc, row| {
                acc.extend(&row[..dimensions.unpadded_bytes_per_row]);
                acc
            },
        )
    }

    fn prepare(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        viewport: &Viewport,
    ) {
        let scale_factor = viewport.scale_factor();

        self.text_viewport
            .update(&self.engine.queue, viewport.physical_size());

        let physical_bounds = Rectangle::<f32>::from(Rectangle::with_size(
            viewport.physical_size(),
        ));

        // BACKCORD port: only pictures and parts were put in them since: the
        // letters are as they were.
        let now = Some((viewport.physical_size(), scale_factor));
        // New words among them: the letters are prepared, those that stayed
        // kept.
        let words = std::mem::take(&mut self.words);
        let still = std::mem::replace(&mut self.prepared, now) == now && !words;

        self.layers.merge();

        for layer in self.layers.iter() {
            let clip_bounds = layer.bounds * scale_factor;

            if physical_bounds
                .intersection(&clip_bounds)
                .and_then(Rectangle::snap)
                .is_none()
            {
                continue;
            }

            if !layer.quads.borrow().is_empty() {
                let started = std::time::Instant::now();
                let prepare_span = debug::prepare(debug::Primitive::Quad);

                self.quad.prepare(&layer.quads.borrow());

                prepare_span.finish();
                timing::add("boxes", started);
            }

            if !layer.triangles.is_empty() {
                let started = std::time::Instant::now();
                let prepare_span = debug::prepare(debug::Primitive::Triangle);

                let pipeline = self.engine.triangles();
                let triangle = self.triangle.get_or_insert_with(|| {
                    triangle::State::new(&self.engine.device, pipeline)
                });
                triangle.prepare(
                    pipeline,
                    &self.engine.device,
                    &mut self.staging_belt,
                    encoder,
                    &layer.triangles,
                    Transformation::scale(scale_factor),
                    viewport.physical_size(),
                );

                prepare_span.finish();
                timing::add("shapes", started);
            }

            if !layer.primitives.is_empty() {
                let started = std::time::Instant::now();
                let prepare_span = debug::prepare(debug::Primitive::Shader);

                let mut primitive_storage = self
                    .engine
                    .primitive_storage
                    .write()
                    .expect("Write primitive storage");

                for instance in &layer.primitives {
                    instance.primitive.prepare(
                        &mut primitive_storage,
                        &self.engine.device,
                        &self.engine.queue,
                        self.engine.format,
                        &instance.bounds,
                        viewport,
                    );
                }

                prepare_span.finish();
                timing::add("shaders", started);
            }

            #[cfg(any(feature = "svg", feature = "image"))]
            if !layer.images.borrow().is_empty() {
                let started = std::time::Instant::now();
                let prepare_span = debug::prepare(debug::Primitive::Image);

                self.image.prepare(
                    &self.engine.device,
                    encoder,
                    &mut self.image_cache.borrow_mut(),
                    &layer.images.borrow(),
                    scale_factor,
                );

                prepare_span.finish();
                timing::add("pictures", started);
            }

            if !layer.text.borrow().is_empty() {
                let started = std::time::Instant::now();
                let prepare_span = debug::prepare(debug::Primitive::Text);

                self.text.prepare(
                    &self.engine.text_pipeline,
                    &self.engine.device,
                    &self.engine.queue,
                    &self.text_viewport,
                    encoder,
                    &mut self.staging_belt,
                    &layer.text.borrow(),
                    layer.bounds,
                    Transformation::scale(scale_factor),
                    still,
                );

                prepare_span.finish();
                timing::add("letters", started);
            }
        }

        // BACKCORD port: every layer's boxes and pictures at once.
        let started = std::time::Instant::now();
        self.quad.upload(
            &self.engine.quad_pipeline,
            &self.engine.device,
            &mut self.staging_belt,
            encoder,
            viewport.projection(),
            scale_factor,
        );
        timing::add("boxes", started);

        #[cfg(any(feature = "svg", feature = "image"))]
        {
            let started = std::time::Instant::now();
            self.image.upload(
                &self.engine.image_pipeline,
                &self.engine.device,
                &mut self.staging_belt,
                encoder,
                viewport.projection(),
                scale_factor,
            );
            timing::add("pictures", started);
        }
    }

    fn render(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        clear_color: Option<Color>,
        viewport: &Viewport,
    ) {
        use std::mem::ManuallyDrop;

        let mut render_pass = ManuallyDrop::new(encoder.begin_render_pass(
            &wgpu::RenderPassDescriptor {
                label: Some("iced_wgpu render pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: match clear_color {
                            Some(background_color) => wgpu::LoadOp::Clear({
                                let [r, g, b, a] = ground(background_color);

                                wgpu::Color {
                                    r: f64::from(r),
                                    g: f64::from(g),
                                    b: f64::from(b),
                                    a: f64::from(a),
                                }
                            }),
                            None => wgpu::LoadOp::Load,
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            },
        ));

        let mut quad_layer = 0;
        let mut mesh_layer = 0;
        let mut text_layer = 0;

        #[cfg(any(feature = "svg", feature = "image"))]
        let mut image_layer = 0;

        let scale_factor = viewport.scale_factor();
        let physical_bounds = Rectangle::<f32>::from(Rectangle::with_size(
            viewport.physical_size(),
        ));

        let scale = Transformation::scale(scale_factor);

        // BACKCORD port: what solid boxes hide isn't drawn.
        let shown = covered::shown(
            self.layers.iter(),
            viewport.physical_size(),
            scale_factor,
        );

        for (layer, shown) in self.layers.iter().zip(&shown) {
            let Some(physical_bounds) =
                physical_bounds.intersection(&(layer.bounds * scale_factor))
            else {
                continue;
            };

            if physical_bounds.snap().is_none() {
                continue;
            }

            // BACKCORD port: those prepared are counted all the same.
            if shown.hidden {
                quad_layer += usize::from(!layer.quads.borrow().is_empty());
                #[cfg(any(feature = "svg", feature = "image"))]
                {
                    image_layer +=
                        usize::from(!layer.images.borrow().is_empty());
                }
                text_layer += text::groups(&layer.text.borrow());
                continue;
            }

            if !layer.quads.borrow().is_empty() {
                let render_span = debug::render(debug::Primitive::Quad);
                self.quad.render(
                    &self.engine.quad_pipeline,
                    quad_layer,
                    &shown.places,
                    &shown.grounds,
                    &layer.quads.borrow(),
                    &mut render_pass,
                );
                render_span.finish();

                quad_layer += 1;
            }

            if !layer.triangles.is_empty() {
                let _ = ManuallyDrop::into_inner(render_pass);

                let render_span = debug::render(debug::Primitive::Triangle);
                if let Some(triangle) = &mut self.triangle {
                    mesh_layer += triangle.render(
                        self.engine.triangles(),
                        encoder,
                        frame,
                        mesh_layer,
                        &layer.triangles,
                        physical_bounds,
                        scale,
                    );
                }
                render_span.finish();

                render_pass = ManuallyDrop::new(encoder.begin_render_pass(
                    &wgpu::RenderPassDescriptor {
                        label: Some("iced_wgpu render pass"),
                        color_attachments: &[Some(
                            wgpu::RenderPassColorAttachment {
                                view: frame,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Load,
                                    store: wgpu::StoreOp::Store,
                                },
                            },
                        )],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    },
                ));
            }

            if !layer.primitives.is_empty() {
                let render_span = debug::render(debug::Primitive::Shader);

                let primitive_storage = self
                    .engine
                    .primitive_storage
                    .read()
                    .expect("Read primitive storage");

                let mut need_render = Vec::new();

                for instance in &layer.primitives {
                    let bounds = instance.bounds * scale;

                    if let Some(clip_bounds) = (instance.bounds * scale)
                        .intersection(&physical_bounds)
                        .and_then(Rectangle::snap)
                    {
                        render_pass.set_viewport(
                            bounds.x,
                            bounds.y,
                            bounds.width,
                            bounds.height,
                            0.0,
                            1.0,
                        );

                        // BACKCORD port: in each place it shows in. One
                        // that needs a pass of its own has it whole.
                        for place in &shown.places {
                            let Some(seen) =
                                covered::common(&clip_bounds, place)
                            else {
                                continue;
                            };
                            render_pass.set_scissor_rect(
                                seen.x,
                                seen.y,
                                seen.width,
                                seen.height,
                            );

                            let drawn = instance
                                .primitive
                                .draw(&primitive_storage, &mut render_pass);

                            if !drawn {
                                need_render.push((instance, clip_bounds));
                                break;
                            }
                        }
                    }
                }

                render_pass.set_viewport(
                    0.0,
                    0.0,
                    viewport.physical_width() as f32,
                    viewport.physical_height() as f32,
                    0.0,
                    1.0,
                );

                render_pass.set_scissor_rect(
                    0,
                    0,
                    viewport.physical_width(),
                    viewport.physical_height(),
                );

                if !need_render.is_empty() {
                    let _ = ManuallyDrop::into_inner(render_pass);

                    for (instance, clip_bounds) in need_render {
                        instance.primitive.render(
                            &primitive_storage,
                            encoder,
                            frame,
                            &clip_bounds,
                        );
                    }

                    render_pass = ManuallyDrop::new(encoder.begin_render_pass(
                        &wgpu::RenderPassDescriptor {
                            label: Some("iced_wgpu render pass"),
                            color_attachments: &[Some(
                                wgpu::RenderPassColorAttachment {
                                    view: frame,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Load,
                                        store: wgpu::StoreOp::Store,
                                    },
                                },
                            )],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        },
                    ));
                }

                render_span.finish();
            }

            #[cfg(any(feature = "svg", feature = "image"))]
            if !layer.images.borrow().is_empty() {
                let render_span = debug::render(debug::Primitive::Image);
                for place in &shown.places {
                    self.image.render(
                        &self.engine.image_pipeline,
                        image_layer,
                        *place,
                        &mut render_pass,
                    );
                }
                render_span.finish();

                image_layer += 1;
            }

            if !layer.text.borrow().is_empty() {
                let render_span = debug::render(debug::Primitive::Text);
                let words = layer.text.borrow();
                for place in &shown.places {
                    let _ = self.text.render(
                        &self.engine.text_pipeline,
                        &self.text_viewport,
                        text_layer,
                        &words,
                        *place,
                        &mut render_pass,
                    );
                }
                text_layer += text::groups(&words);
                render_span.finish();
            }
        }

        let _ = ManuallyDrop::into_inner(render_pass);

        debug::layers_rendered(|| {
            self.layers
                .iter()
                .filter(|layer| {
                    !layer.is_empty()
                        && physical_bounds
                            .intersection(&(layer.bounds * scale_factor))
                            .is_some_and(|viewport| viewport.snap().is_some())
                })
                .count()
        });
    }
}

/// BACKCORD port: what a frame is cleared to for this colour: premultiplied,
/// as every shader writes the frame (and the desktop composes a see-through
/// window). A straight see-through clear would add its colour over the
/// desktop, too bright.
fn ground(color: Color) -> [f32; 4] {
    let [r, g, b, a] = graphics::color::pack(color).components();
    [r * a, g * a, b * a, a]
}

/// BACKCORD port: sends the GPU commands that do nothing.
fn nothing(device: &wgpu::Device, queue: &wgpu::Queue) {
    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("iced_wgpu nothing"),
        });
    encoder.insert_debug_marker("nothing");
    let _ = queue.submit([encoder.finish()]);
    let _ = device.poll(wgpu::PollType::Poll);
}

/// BACKCORD port: has the driver give back what was just let go of. NVIDIA's
/// keeps the memory, the process's as much as the card's, until commands come
/// a second or two later, and a minimized window sends none. A thread sends
/// some that do nothing, and ends.
///
/// The primitives' pipelines keep some things a while longer, and look
/// whether it's over as a frame ends: with no frame, the thread has them
/// look (`primitive::Pipeline::rest`), and sends its commands after the last
/// thing went. It holds the device a second at most once the windows closed.
///
/// A window has one such thread at a time: asked while it's at it, it does it
/// all once more.
fn give_back(
    device: wgpu::Device,
    queue: wgpu::Queue,
    storage: std::sync::Weak<std::sync::RwLock<primitive::Storage>>,
    resting: std::sync::Arc<Resting>,
) {
    if !resting.begins() {
        return;
    }
    let own = resting.clone();
    let sending = std::thread::Builder::new()
        .name("backcord-gpu-rest".to_owned())
        .spawn(move || {
            loop {
                send_nothing(&device, &queue, &storage);
                if !own.again() {
                    return;
                }
            }
        });
    if let Err(error) = sending {
        while resting.again() {}
        log::warn!("no thread to give GPU memory back on: {error}");
    }
}

/// BACKCORD port: [`give_back`]'s commands, once.
fn send_nothing(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    storage: &std::sync::Weak<std::sync::RwLock<primitive::Storage>>,
) {
    let mut times = GiveBack::default();
    loop {
        if errors::device_lost() {
            return;
        }
        let Some(storage) = storage.upgrade() else {
            return;
        };
        let sent = errors::beside(|| {
            let waits = storage
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .rest();
            drop(storage);
            nothing(device, queue);
            waits
        });
        let Some(waits) = sent else {
            return;
        };
        if !times.again(waits) {
            return;
        }
        std::thread::sleep(GiveBack::APART);
    }
}

/// BACKCORD port: whether a window's thread of [`give_back`] is at it, and
/// whether it was asked again since it began.
#[derive(Default)]
struct Resting(std::sync::Mutex<(bool, bool)>);

impl Resting {
    fn state(&self) -> std::sync::MutexGuard<'_, (bool, bool)> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Asked for: whether a thread has to be started.
    fn begins(&self) -> bool {
        let mut state = self.state();
        let (at_it, again) = *state;
        *state = (true, at_it || again);
        !at_it
    }

    /// Done once: whether to do it again, or else the thread ends.
    fn again(&self) -> bool {
        let mut state = self.state();
        let (_, again) = *state;
        *state = (again, false);
        again
    }
}

/// BACKCORD port: how many times more [`give_back`] sends its commands.
#[derive(Default)]
struct GiveBack {
    sent: u32,
    /// Those sent since nothing waited to go.
    after: u32,
}

impl GiveBack {
    /// How long between one and the next.
    const APART: std::time::Duration = std::time::Duration::from_secs(1);
    /// What the driver needs to hear after the last thing went.
    const AFTER: u32 = 4;
    /// The most of them, whatever waits: another window may go on drawing
    /// what does. Longer than anything is kept.
    const MOST: u32 = 75;

    /// Commands were sent, something still waiting to go or not: whether
    /// more are to be.
    fn again(&mut self, waits: bool) -> bool {
        self.sent += 1;
        self.after = if waits { 0 } else { self.after + 1 };
        self.after < Self::AFTER && self.sent < Self::MOST
    }
}

#[cfg(test)]
mod tests {
    use super::{GiveBack, Resting};

    /// One thread for a window however often it's asked, and what was asked
    /// while it was at it is done after.
    #[test]
    fn one_thread_gives_back_for_a_window_at_a_time() {
        let resting = Resting::default();
        assert!(resting.begins());
        assert!(!resting.begins() && !resting.begins());
        assert!(resting.again(), "asked meanwhile");
        assert!(!resting.again());
        assert!(resting.begins(), "the last one ended");
        assert!(!resting.again());
    }

    /// How many times commands are sent when things wait for the first
    /// `waiting` of them.
    fn sent(waiting: u32) -> u32 {
        let mut times = GiveBack::default();
        let mut sent = 1;
        while times.again(sent <= waiting) {
            sent += 1;
        }
        sent
    }

    #[test]
    fn the_driver_hears_after_the_last_thing_went() {
        assert_eq!(sent(0), GiveBack::AFTER);
        // The weights of a video's network, a minute after it.
        assert_eq!(sent(61), 61 + GiveBack::AFTER);
        // Drawn by another window all the while.
        assert_eq!(sent(u32::MAX), GiveBack::MOST);
    }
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
        quad: core::renderer::Quad,
        background: impl Into<Background>,
    ) {
        let background = background.into();
        // As asked for: playing it back rounds its corners again.
        ghost::note(|| ghost::Command::Quad(quad, background));
        // BACKCORD port: Appearance's corner roundness.
        let mut quad = quad;
        quad.border.radius = corners::corners(quad.border.radius, quad.bounds);
        let (layer, transformation) = self.layer();
        layer.draw_quad(quad, background, transformation);
    }

    fn reset(&mut self, new_bounds: Rectangle) {
        self.layers.reset(new_bounds);
        self.prepared = None;
        self.changed.clear();
        self.screen = None;
        // BACKCORD port: it's drawn anew.
        if let Some(canvas) = &mut self.canvas {
            canvas.anew();
        }
    }

    fn allocate_image(
        &mut self,
        _handle: &core::image::Handle,
        _callback: impl FnOnce(Result<core::image::Allocation, core::image::Error>)
        + Send
        + 'static,
    ) {
        #[cfg(feature = "image")]
        self.image_cache
            .get_mut()
            .allocate_image(_handle, _callback);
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
        let (layer, transformation) = self.layer();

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
        let (layer, transformation) = self.layer();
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
        let (layer, transformation) = self.layer();
        layer.draw_text(text, position, color, clip_bounds, transformation);
    }
}

impl graphics::text::Renderer for Renderer {
    fn fill_raw(&mut self, raw: graphics::text::Raw) {
        let (layer, transformation) = self.layer();
        layer.draw_text_raw(raw, transformation);
    }
}

#[cfg(feature = "image")]
impl core::image::Renderer for Renderer {
    type Handle = core::image::Handle;

    fn load_image(
        &self,
        handle: &Self::Handle,
    ) -> Result<core::image::Allocation, core::image::Error> {
        self.image_cache.borrow_mut().load_image(
            &self.engine.device,
            &self.engine.queue,
            handle,
        )
    }

    fn measure_image(&self, handle: &Self::Handle) -> Option<core::Size<u32>> {
        self.image_cache.borrow_mut().measure_image(handle)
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
        let (layer, transformation) = self.layer();
        layer.draw_raster(image, bounds, clip_bounds, transformation);
    }
}

#[cfg(feature = "svg")]
impl core::svg::Renderer for Renderer {
    fn measure_svg(&self, handle: &core::svg::Handle) -> core::Size<u32> {
        self.image_cache.borrow_mut().measure_svg(handle)
    }

    fn draw_svg(
        &mut self,
        svg: core::Svg,
        bounds: Rectangle,
        clip_bounds: Rectangle,
    ) {
        let (layer, transformation) = self.layer();
        layer.draw_svg(svg, bounds, clip_bounds, transformation);
    }
}

impl graphics::mesh::Renderer for Renderer {
    fn draw_mesh(&mut self, mesh: graphics::Mesh) {
        debug_assert!(
            !mesh.indices().is_empty(),
            "Mesh must not have empty indices"
        );

        debug_assert!(
            mesh.indices().len().is_multiple_of(3),
            "Mesh indices length must be a multiple of 3"
        );

        let (layer, transformation) = self.layer();
        layer.draw_mesh(mesh, transformation);
    }

    fn draw_mesh_cache(&mut self, cache: mesh::Cache) {
        let (layer, transformation) = self.layer();
        layer.draw_mesh_cache(cache, transformation);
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
        let (layer, transformation) = self.layer();

        match geometry {
            Geometry::Live {
                meshes,
                images,
                text,
            } => {
                layer.draw_mesh_group(meshes, transformation);

                for image in images {
                    layer.draw_image(image, transformation);
                }

                layer.draw_text_group(text, transformation);
            }
            Geometry::Cached(cache) => {
                if let Some(meshes) = cache.meshes {
                    layer.draw_mesh_cache(meshes, transformation);
                }

                if let Some(images) = cache.images {
                    for image in images.iter().cloned() {
                        layer.draw_image(image, transformation);
                    }
                }

                if let Some(text) = cache.text {
                    layer.draw_text_cache(text, transformation);
                }
            }
        }
    }
}

impl primitive::Renderer for Renderer {
    fn draw_primitive(&mut self, bounds: Rectangle, primitive: impl Primitive) {
        let (layer, transformation) = self.layer();
        layer.draw_primitive(bounds, primitive, transformation);
    }
}

impl graphics::compositor::Default for crate::Renderer {
    type Compositor = window::Compositor;
}

impl renderer::Headless for Renderer {
    async fn new(
        default_font: Font,
        default_text_size: Pixels,
        backend: Option<&str>,
    ) -> Option<Self> {
        // BACKCORD port: not unless the app draws with the GPU.
        if !enabled::enabled()
            || backend.is_some_and(|backend| backend != "wgpu")
        {
            return None;
        }

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env()
                .unwrap_or(wgpu::Backends::PRIMARY),
            flags: wgpu::InstanceFlags::empty(),
            ..wgpu::InstanceDescriptor::default()
        });

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
            })
            .await
            .ok()?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("iced_wgpu [headless]"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits {
                    max_bind_groups: 2,
                    ..wgpu::Limits::default()
                },
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
            })
            .await
            .ok()?;
        // BACKCORD port: its errors logged, not a panic.
        crate::errors::watch(&device);

        let engine = Engine::new(
            &adapter,
            device,
            queue,
            if graphics::color::GAMMA_CORRECTION {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
            Some(graphics::Antialiasing::MSAAx4),
            Shell::headless(),
        );

        Some(Self::new(engine, default_font, default_text_size))
    }

    fn name(&self) -> String {
        "wgpu".to_owned()
    }

    fn screenshot(
        &mut self,
        size: Size<u32>,
        scale_factor: f32,
        background_color: Color,
    ) -> Vec<u8> {
        self.screenshot(
            &Viewport::with_physical_size(size, scale_factor),
            background_color,
        )
    }
}
