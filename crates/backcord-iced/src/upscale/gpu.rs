//! Upscale on the GPU: a frame drawn through `fsr.wgsl`'s passes as a
//! primitive of iced's wgpu renderer. Each source keeps its textures for
//! the size it's drawn at: the frame as it comes, uploaded once per frame,
//! and while it's grown, the frame deblocked and EASU's picture, made once
//! per frame too. RCAS runs as it's drawn, so the Sharpness slider and the
//! fade cost no pass of their own. With AI Upscale the deblocked frame is
//! doubled by [`super::ai`]'s network before EASU (or, drawn at exactly
//! twice its size, RCAS) reads it.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use iced::{Rectangle, advanced::image as raster, wgpu, widget::shader};

use super::{Pass, ai, chain};

/// The passes, in WGSL: AMD FidelityFX Super Resolution 1.0's EASU and
/// RCAS, and the deblocking before them.
pub const SHADER: &str = include_str!("fsr.wgsl");

/// The largest side EASU's picture is made at; a picture drawn larger (a
/// zoomed one) is made at this and stretched as it's drawn.
const MOST_SIDE: u32 = 4096;

/// How long a source's textures stay once it's no longer drawn.
const KEPT: Duration = Duration::from_secs(2);

/// How recently another window must have drawn a source at another size
/// for its textures there to stay as it's drawn at a new one.
const SHARED: Duration = Duration::from_millis(250);

/// After the GPU ran out of memory (or reported an error of its own),
/// how long video is drawn without Upscale before its passes are tried
/// again, doubling with each such error up to [`MOST_PAUSE`].
const PAUSE: Duration = Duration::from_secs(2);
const MOST_PAUSE: Duration = Duration::from_secs(64);

/// Set once the GPU reported a validation error drawing through Upscale's
/// passes: from then on the window draws its video as it would without
/// Upscale.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Until when video is drawn without Upscale after the GPU ran out of
/// memory: it used to turn Upscale (or AI Upscale) off for the session, a
/// tile zoomed frame by frame having kept a set of textures per size.
static PAUSED: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether Upscale's passes failed on this GPU, or are paused after it ran
/// out of memory, and video is drawn without them.
pub fn failed() -> bool {
    FAILED.load(Ordering::Relaxed)
        || PAUSED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some_and(|until| Instant::now() < until)
}

/// How long Upscale pauses after the `errors`-th error that doesn't last
/// (counted from 0).
fn pause_for(errors: u32) -> Duration {
    PAUSE.saturating_mul(1 << errors.min(6)).min(MOST_PAUSE)
}

/// Whether the GPU's `error` turns Upscale off for good: a validation
/// error, which the same passes would make again. Out of memory (and the
/// GPU's own errors) pass once what's kept is let go.
fn lasts(error: &wgpu::Error) -> bool {
    matches!(error, wgpu::Error::Validation { .. })
}

/// Whether a source's textures at another size than the one it's drawn at
/// now stay: drawn in this same frame (the source drawn twice in a
/// window), or lately by another `window` (by its size in pixels). The
/// window's own textures at its last size go: a tile zoomed or resized
/// frame by frame used to keep a set per size (with AI Upscale a whole
/// network each, up to ~180 MB), about fifteen at once, until the GPU ran
/// out of memory.
/// `drawn` is the frame the slot was last drawn in, `by` that window's
/// size and `used` when.
fn stays(
    (drawn, by, used): (u64, (u32, u32), Instant),
    frame: u64,
    window: (u32, u32),
    now: Instant,
) -> bool {
    drawn == frame || (by != window && now.saturating_duration_since(used) < SHARED)
}

/// Set once the window's [`Pipeline`] is made: until then the GPU keeps
/// nothing of any source.
static MADE: AtomicBool = AtomicBool::new(false);

/// The sources whose options were turned off, for the pipeline to let go
/// of at once: their textures, and their frames kept for AI Smoothness.
static LET_GO: Mutex<Vec<(String, bool, bool)>> = Mutex::new(Vec::new());

/// The video `key`'s options went off: what the GPU keeps for it goes at
/// the next frame drawn ([`Release`] is drawn for it while one is due),
/// its textures where `textures`, its frames for AI Smoothness where
/// `frames`.
pub fn let_go(key: &str, textures: bool, frames: bool) {
    if !MADE.load(Ordering::Relaxed) || !(textures || frames) {
        return;
    }
    LET_GO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push((key.to_owned(), textures, frames));
}

/// Whether something is waiting to be let go of.
pub fn letting_go() -> bool {
    !LET_GO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_empty()
}

/// Draws nothing; its preparing lets go of what [`let_go`] asked for,
/// though no upscaled or smoothed video is drawn any more.
#[derive(Debug)]
pub struct Release;

impl shader::Primitive for Release {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &shader::Viewport,
    ) {
        pipeline.let_go();
    }

    fn draw(&self, _pipeline: &Pipeline, _pass: &mut wgpu::RenderPass<'_>) -> bool {
        true
    }
}

/// A point the window draws, which draws [`Release`] while something is
/// to be let go of.
pub struct Releaser;

impl<M> iced::advanced::Widget<M, iced::Theme, iced::Renderer> for Releaser {
    fn size(&self) -> iced::Size<iced::Length> {
        iced::Size::new(iced::Length::Fixed(1.0), iced::Length::Fixed(1.0))
    }

    fn layout(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        _renderer: &iced::Renderer,
        _limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        iced::advanced::layout::Node::new(iced::Size::new(1.0, 1.0))
    }

    fn draw(
        &self,
        _tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        if crate::renderer::gpu() && letting_go() {
            use iced_wgpu::primitive::Renderer as _;
            renderer.draw_primitive(layout.bounds(), Release);
        }
    }
}

impl<'a, M: 'a> From<Releaser> for iced::Element<'a, M> {
    fn from(releaser: Releaser) -> Self {
        Self::new(releaser)
    }
}

/// A future that's ready at once, as wgpu's native ones are; None if not.
fn now<T>(future: impl std::future::Future<Output = T>) -> Option<T> {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(future).poll(&mut context) {
        std::task::Poll::Ready(value) => Some(value),
        std::task::Poll::Pending => None,
    }
}

/// Runs `make` with the device's errors caught in error scopes of this
/// thread, rather than told to its handler for errors no one caught: what
/// it made, and the first error the GPU reported meanwhile.
pub(crate) fn caught<T>(
    device: &wgpu::Device,
    make: impl FnOnce() -> T,
) -> (T, Option<wgpu::Error>) {
    let filters = [
        wgpu::ErrorFilter::Validation,
        wgpu::ErrorFilter::OutOfMemory,
        wgpu::ErrorFilter::Internal,
    ];
    for filter in filters {
        device.push_error_scope(filter);
    }
    let made = make();
    let mut first = None;
    for _ in filters {
        if let Some(Some(error)) = now(device.pop_error_scope()) {
            first.get_or_insert(error);
        }
    }
    (made, first)
}

/// What changes of an upscaled source with each of its frames.
#[derive(Clone)]
struct Latest {
    frame: raster::Id,
    pixels: bytes::Bytes,
    /// AI Smoothness: what of the source shows now, a frame or a
    /// picture between two ([`crate::smooth`]).
    smooth: Option<crate::smooth::Show>,
}

/// Puts a source's new frames in the [`Upscaled`] a window holds, which
/// reads them as the window is presented again.
pub struct Follower(Arc<Mutex<Latest>>);

impl Follower {
    /// The source's newest frame is `handle`, of the size of the last, and
    /// it shows `smooth` if it's smoothed. Whether the frame is a new one;
    /// none for a handle that isn't pixels.
    pub fn shows(
        &self,
        handle: &raster::Handle,
        smooth: Option<crate::smooth::Show>,
    ) -> Option<bool> {
        let raster::Handle::Rgba { id, pixels, .. } = handle else {
            return None;
        };
        let mut latest = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let new = latest.frame != *id;
        if new {
            latest.frame = *id;
            latest.pixels = pixels.clone();
        }
        latest.smooth = smooth;
        Some(new)
    }
}

/// A frame of an upscaled source, as the GPU draws it.
pub struct Upscaled {
    key: String,
    latest: Arc<Mutex<Latest>>,
    size: (u32, u32),
    /// The whole picture, in the app's units: past the area drawn while
    /// it's zoomed or cropped.
    picture: Rectangle,
    /// The tile it's cut round at, and the corners' radius, in the app's
    /// units.
    tile: Rectangle,
    /// The bounds it's drawn in as the widget gave them, in the app's
    /// units: `prepare` gets them moved (and scaled) as its layer is, a
    /// scrolled list's say, and moves the picture with them.
    clip: Rectangle,
    radius: f32,
    opacity: f32,
    /// RCAS's, 0 to 1: the Sharpness slider's as it's made.
    pub(super) sharpness: f32,
    /// Upscaled (else drawn as it comes, only smoothed), and by AI
    /// Upscale where `ai`, its strength 0 to 1.
    upscale: bool,
    ai: bool,
    pub(super) strength: f32,
    /// The picture's size in the window's pixels, as `prepare` found it:
    /// its textures' key.
    target: OnceLock<(u32, u32)>,
}

impl std::fmt::Debug for Upscaled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upscaled")
            .field("key", &self.key)
            .field("size", &self.size)
            .field("picture", &self.picture)
            .finish_non_exhaustive()
    }
}

impl Upscaled {
    /// The frame `handle` of the source `key`, `size` pixels, drawn
    /// over `picture`, cut round at `tile`'s corners of `radius`, by
    /// AI Upscale where `ai`. None for a handle that isn't pixels.
    pub fn new(
        key: &str,
        handle: &raster::Handle,
        size: (u32, u32),
        picture: Rectangle,
        (tile, radius): (Rectangle, f32),
        opacity: f32,
        ai: bool,
    ) -> Option<Self> {
        let raster::Handle::Rgba { id, pixels, .. } = handle else {
            return None;
        };
        Some(Self {
            key: key.to_owned(),
            latest: Arc::new(Mutex::new(Latest {
                frame: *id,
                pixels: pixels.clone(),
                smooth: None,
            })),
            size,
            picture,
            tile,
            clip: picture,
            radius,
            opacity,
            sharpness: super::amount(),
            upscale: true,
            ai,
            strength: f32::from(ai::strength()) / 100.0,
            target: OnceLock::new(),
        })
    }

    /// Drawn within `clip` (the bounds given the renderer with it).
    pub fn within(mut self, clip: Rectangle) -> Self {
        self.clip = clip;
        self
    }

    /// Upscaled, or only drawn as it comes (for AI Smoothness alone).
    pub fn upscaled(mut self, upscale: bool) -> Self {
        self.upscale = upscale;
        self.ai &= upscale;
        self
    }

    /// Smoothed by AI Smoothness, showing `show`.
    pub fn smoothed(self, show: Option<crate::smooth::Show>) -> Self {
        self.latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .smooth = show;
        self
    }

    /// What has it show the source's next frames.
    pub fn follower(&self) -> Follower {
        Follower(self.latest.clone())
    }

    /// The source's frame now.
    fn latest(&self) -> Latest {
        self.latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// `rect`, of a primitive drawn within `clip`, in the window's pixels
/// (`scale` to the app's unit) where the renderer has the primitive: its
/// `bounds`, `clip` moved and scaled by its layer's transformation (a
/// scrolled list's offset, say). Where `snap`, its corners on whole
/// pixels, as the renderer snaps a picture drawn as an image: the same
/// pixels, upscaled or not.
pub fn place(
    rect: Rectangle,
    clip: Rectangle,
    bounds: Rectangle,
    scale: f32,
    snap: bool,
) -> Rectangle {
    let ratio = if clip.width > 0.0 {
        bounds.width / clip.width
    } else {
        1.0
    };
    let x = |x: f32| ((x - clip.x) * ratio + bounds.x) * scale;
    let y = |y: f32| ((y - clip.y) * ratio + bounds.y) * scale;
    let round = |value: f32| if snap { value.round() } else { value };
    let (left, top) = (round(x(rect.x)), round(y(rect.y)));
    let (right, bottom) = (
        round(x(rect.x + rect.width)),
        round(y(rect.y + rect.height)),
    );
    Rectangle::new(
        iced::Point::new(left, top),
        iced::Size::new(right - left, bottom - top),
    )
}

/// The size of EASU's picture for a picture drawn over `target` pixels:
/// that, or within `most` on its longer side, keeping its shape.
fn easu_size(target: (u32, u32), most: u32) -> (u32, u32) {
    let longer = target.0.max(target.1).max(1);
    if longer <= most {
        return target;
    }
    let shrink = f64::from(most) / f64::from(longer);
    (
        ((f64::from(target.0) * shrink).round() as u32).max(1),
        ((f64::from(target.1) * shrink).round() as u32).max(1),
    )
}

impl shader::Primitive for Upscaled {
    type Pipeline = Pipeline;

    /// Uploads the frame and runs its passes, the GPU's errors caught: one
    /// with AI Upscale's network and that's left to FSR's passes from then
    /// on, else Upscale stops and the window draws video without it. This
    /// frame's picture isn't drawn.
    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &shader::Viewport,
    ) {
        pipeline.let_go();
        if failed() {
            return;
        }
        let ((), error) = caught(device, || {
            self.make(pipeline, device, queue, bounds, viewport);
        });
        let Some(error) = error else {
            return;
        };
        pipeline.slots.retain(|(key, _), _| *key != self.key);
        let smoothed = self.latest().smooth.is_some();
        if !lasts(&error) {
            // Out of memory: everything kept goes, and Upscale is tried
            // again after a pause, video drawn without it meanwhile.
            // One long after the last pause ended starts the count over.
            let calm = PAUSED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_some_and(|until| until.elapsed() > Duration::from_secs(600));
            if calm {
                pipeline.errors = 0;
            }
            let pause = pause_for(pipeline.errors);
            pipeline.errors += 1;
            tracing::warn!(
                %error,
                again_in_s = pause.as_secs(),
                "Upscale: the GPU reported an error; tried again shortly, video drawn without it meanwhile"
            );
            pipeline.slots.clear();
            if smoothed && pipeline.smoother.ask(device, queue) {
                pipeline.smoother.fail(Some(&error));
            }
            *PAUSED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now() + pause);
        } else if smoothed && pipeline.smoother.ask(device, queue) {
            pipeline.smoother.fail(Some(&error));
        } else if self.ai && pipeline.networks().is_some() {
            tracing::warn!(%error, "AI Upscale: the GPU reported an error; Upscale instead");
            pipeline.ai = Networks::Unavailable;
        } else {
            tracing::warn!(%error, "Upscale: the GPU reported an error; video drawn without it");
            FAILED.store(true, Ordering::Relaxed);
        }
    }

    /// By what its textures hold, whoever put it there: another window that
    /// shows the source may have.
    fn drawn(&self, pipeline: &Pipeline) -> Option<u64> {
        self.slot(pipeline).map(|slot| slot.turn)
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let Some(slot) = self.slot(pipeline) else {
            return true;
        };
        pass.set_pipeline(&pipeline.present);
        pass.set_bind_group(0, &slot.present, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

impl Upscaled {
    /// Its textures, once they hold something to draw.
    fn slot<'a>(&self, pipeline: &'a Pipeline) -> Option<&'a Slot> {
        pipeline
            .slots
            .get(&(self.key.clone(), *self.target.get()?))
            .filter(|slot| slot.shows.is_some())
    }

    /// [`shader::Primitive::prepare`]'s work.
    fn make(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &shader::Viewport,
    ) {
        #[cfg(test)]
        if std::mem::take(&mut pipeline.spoiled) {
            // A texture no GPU makes: a validation error.
            let _ = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("spoiled"),
                size: wgpu::Extent3d {
                    width: 0,
                    height: 0,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
        }
        let scale = viewport.scale_factor();
        // Where the image would be drawn, to the pixel; moved with its
        // layer, as a scrolled list's pictures are.
        let picture = place(self.picture, self.clip, *bounds, scale, true);
        let tile = place(self.tile, self.clip, *bounds, scale, false);
        let ratio = if self.clip.width > 0.0 {
            bounds.width / self.clip.width
        } else {
            1.0
        };
        let pixels = |value: f32| value.round().max(1.0) as u32;
        let target = (pixels(picture.width), pixels(picture.height));
        self.target.get_or_init(|| target);
        let grows = target.0 > self.size.0 || target.1 > self.size.1;
        let ai = self.ai && grows && pipeline.ai_runs(device, queue, self.size);
        let (big, doubled, grown) = if self.upscale {
            let passes = chain(self.size, target, true, ai);
            super::log_chain(passes, true);
            let big = easu_size(target, pipeline.most);
            let doubled = passes
                .contains(&Pass::Cnn)
                .then_some((self.size.0 * 2, self.size.1 * 2));
            let grown = (passes.contains(&Pass::Easu)
                && (doubled.is_some() || big.0 > self.size.0 || big.1 > self.size.1))
                .then_some(big);
            (big, doubled, grown)
        } else {
            // Drawn as it comes: RCAS at no sharpness is a plain stretch.
            (self.size, None, None)
        };
        let key = (self.key.clone(), target);
        let window = {
            let size = viewport.physical_size();
            (size.width, size.height)
        };
        let frame = pipeline.frame;
        let fits = pipeline.slots.get(&key).is_some_and(|slot| {
            slot.from == self.size && slot.grown == grown && slot.doubled == doubled
        });
        if !fits {
            // The source's textures at other sizes go unless drawn in this
            // frame or lately by another window ([`stays`]): a picture
            // zoomed by the wheel, or a tile resized, doesn't keep one set
            // per size it passed through.
            let now = Instant::now();
            pipeline.slots.retain(|(key, _), slot| {
                *key != self.key || stays((slot.frame, slot.window, slot.used), frame, window, now)
            });
            let slot = Slot::new(device, pipeline, self.size, doubled, grown);
            pipeline.slots.insert(key.clone(), slot);
        }
        let latest = self.latest();
        let smooth = latest
            .smooth
            .filter(|_| pipeline.smoother.ask(device, queue));
        let Pipeline {
            slots,
            smoother,
            turns,
            ..
        } = pipeline;
        let Some(slot) = slots.get_mut(&key) else {
            return;
        };
        slot.used = Instant::now();
        slot.frame = frame;
        slot.window = window;
        let (width, height) = self.size;
        let length = width as usize * height as usize * 4;
        // Smoothed: the frame or picture shown now, from the source's own.
        let shows = smooth.unwrap_or(crate::smooth::Show::Real(latest.frame));
        // Smoothed, the picture put while it changes; the frame come is
        // kept all the same while it doesn't, for the picture between it
        // and the one before. A picture that couldn't be put (a frame
        // asked for that isn't held) leaves the last one in place, rather
        // than the newest frame, up to the pacer's delay ahead.
        let put = smooth.map(|show| {
            if slot.shows == Some(show) {
                smoother.hold(
                    device,
                    queue,
                    &self.key,
                    self.size,
                    (latest.frame, &latest.pixels),
                    show,
                );
                false
            } else {
                smoother.put(
                    device,
                    queue,
                    &self.key,
                    self.size,
                    (latest.frame, &latest.pixels),
                    show,
                    &slot.source,
                )
            }
        });
        // Whether what's drawn from here on differs from what was.
        let mut new = !fits;
        if put == Some(true) {
            slot.shows = smooth;
            slot.made = false;
            new = true;
        } else if (put.is_none() || slot.shows.is_none())
            && slot.shows != Some(shows)
            && latest.pixels.len() >= length
        {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &slot.source,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &latest.pixels[..length],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            slot.shows = Some(crate::smooth::Show::Real(latest.frame));
            slot.made = false;
            new = true;
        }
        if let Some(network) = slot
            .passes
            .as_ref()
            .and_then(|passes| passes.network.as_ref())
            && slot.strength != self.strength
        {
            network.set_strength(queue, self.strength);
            slot.strength = self.strength;
            slot.made = false;
            new = true;
        }
        let uniforms: [f32; 16] = [
            picture.x,
            picture.y,
            picture.width.max(1.0),
            picture.height.max(1.0),
            tile.x,
            tile.y,
            tile.width,
            tile.height,
            self.radius * ratio * scale,
            self.opacity,
            if self.upscale { self.sharpness } else { 0.0 },
            f32::from(u8::from(grown.is_some() || doubled.is_some())),
            big.0 as f32,
            big.1 as f32,
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = uniforms
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        if slot.placed != bytes {
            queue.write_buffer(&slot.uniforms, 0, &bytes);
            slot.placed = bytes;
            new = true;
        }
        if new {
            *turns += 1;
            slot.turn = *turns;
        }
        // Grown: deblocked and grown once per frame (doubled by the network
        // first with AI Upscale), ahead of the window's own passes, which
        // RCAS then draws from.
        if let Some(passes) = slot.passes.as_ref().filter(|_| !slot.made) {
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("upscale"),
            });
            let draw = |encoder: &mut wgpu::CommandEncoder,
                        pipeline: &wgpu::RenderPipeline,
                        target: &wgpu::TextureView,
                        bind: &wgpu::BindGroup| {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("upscale pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            };
            draw(
                &mut encoder,
                &pipeline.deblock,
                &passes.clean,
                &passes.deblock,
            );
            if let (Some(network), Some(networks)) = (&passes.network, pipeline.ai.ready()) {
                network.record(networks, &mut encoder);
            }
            if let Some((big, easu)) = &passes.easu {
                draw(&mut encoder, &pipeline.easu, big, easu);
            }
            queue.submit([encoder.finish()]);
            slot.made = true;
        }
    }
}

/// A source's textures at a size it's drawn at.
struct Slot {
    from: (u32, u32),
    /// The network's picture's size, with AI Upscale.
    doubled: Option<(u32, u32)>,
    grown: Option<(u32, u32)>,
    /// The AI Strength its network's picture was last made at.
    strength: f32,
    /// The frame in `source` (or AI Smoothness's picture), and whether
    /// `passes` have made it.
    shows: Option<crate::smooth::Show>,
    made: bool,
    source: wgpu::Texture,
    uniforms: wgpu::Buffer,
    /// What `uniforms` holds: where and how it's drawn.
    placed: Vec<u8>,
    /// Which of the pictures drawn so far this is ([`Pipeline::turns`]):
    /// another once anything it's made or drawn from is.
    turn: u64,
    passes: Option<Grown>,
    /// RCAS's, reading EASU's picture while grown, else the network's
    /// while doubled, else the frame.
    present: wgpu::BindGroup,
    used: Instant,
    /// The window's frame ([`Pipeline::frame`]) it was last drawn in, and
    /// the size in pixels of the window that drew it.
    frame: u64,
    window: (u32, u32),
}

/// The textures a grown frame passes through: deblocked, doubled by the
/// network with AI Upscale, then EASU's picture unless the network's is the
/// size drawn.
struct Grown {
    clean: wgpu::TextureView,
    deblock: wgpu::BindGroup,
    network: Option<ai::Network>,
    easu: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

impl Slot {
    fn new(
        device: &wgpu::Device,
        pipeline: &Pipeline,
        from: (u32, u32),
        doubled: Option<(u32, u32)>,
        grown: Option<(u32, u32)>,
    ) -> Self {
        let texture = |label, (width, height): (u32, u32), usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | usage,
                view_formats: &[],
            })
        };
        let source = texture("upscale frame", from, wgpu::TextureUsages::COPY_DST);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("upscale uniforms"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("upscale bind group"),
                layout: &pipeline.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                    },
                ],
            })
        };
        let source_view = source.create_view(&wgpu::TextureViewDescriptor::default());
        let passes = (doubled.is_some() || grown.is_some()).then(|| {
            let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT;
            let clean = texture("upscale deblocked", from, drawn)
                .create_view(&wgpu::TextureViewDescriptor::default());
            let network = doubled
                .and(pipeline.networks())
                .map(|passes| ai::Network::new(device, passes, &clean, &pipeline.sampler, from));
            let easu = grown.map(|big| {
                let big = texture("upscale grown", big, drawn)
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let read = network.as_ref().map_or(&clean, |network| &network.out);
                (big, bind(read))
            });
            Grown {
                deblock: bind(&source_view),
                clean,
                network,
                easu,
            }
        });
        let present = bind(passes.as_ref().map_or(&source_view, |passes| {
            match (&passes.easu, &passes.network) {
                (Some((big, _)), _) => big,
                (None, Some(network)) => &network.out,
                (None, None) => &passes.clean,
            }
        }));
        Self {
            from,
            doubled,
            grown,
            strength: f32::from(ai::DEFAULT_STRENGTH) / 100.0,
            shows: None,
            made: false,
            source,
            uniforms,
            placed: Vec::new(),
            turn: 0,
            passes,
            present,
            used: Instant::now(),
            frame: pipeline.frame,
            window: (0, 0),
        }
    }
}

/// AI Upscale's passes on the GPU, built on a thread of their own the
/// first time a frame asks for them (plain Upscale never does): Direct3D
/// 12's compiler can take a while over them, and the window mustn't wait.
/// Until they're built, such frames go through Upscale's passes.
enum Networks {
    Unasked,
    Building(std::sync::Mutex<mpsc::Receiver<Option<ai::Passes>>>),
    Ready(std::sync::Arc<ai::Passes>),
    /// The GPU can't run them, couldn't build them, or reported an error
    /// running them.
    Unavailable,
}

impl Networks {
    fn ready(&self) -> Option<&ai::Passes> {
        match self {
            Self::Ready(passes) => Some(passes),
            _ => None,
        }
    }

    fn build(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let (send, built) = mpsc::channel();
        let (device, queue) = (device.clone(), queue.clone());
        let spawned = std::thread::Builder::new()
            .name("ai upscale passes".into())
            .spawn(move || {
                if send.send(ai::Passes::new(&device, &queue)).is_err() {
                    tracing::debug!("AI Upscale: its passes built after the window let go");
                }
            });
        match spawned {
            Ok(_) => Self::Building(std::sync::Mutex::new(built)),
            Err(error) => {
                tracing::warn!(%error, "AI Upscale: no thread to build its passes on");
                Self::Unavailable
            }
        }
    }
}

/// A size AI Upscale's network is being timed at, and what it cost once
/// timed.
type Timing = (
    (u32, u32),
    std::sync::Mutex<mpsc::Receiver<std::time::Duration>>,
);

/// The passes' pipelines, made once, and each source's textures by the
/// size it's drawn at.
pub struct Pipeline {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    deblock: wgpu::RenderPipeline,
    easu: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
    most: u32,
    slots: HashMap<(String, (u32, u32)), Slot>,
    /// AI Upscale's network, built the first time a frame asks for it, and
    /// what it cost the GPU over a frame of each size it was asked for.
    ai: Networks,
    costs: HashMap<(u32, u32), std::time::Duration>,
    /// The size being timed on a thread of its own, one at a time.
    timing: Option<Timing>,
    /// Tests: a size's timing waited for, as the window never does.
    #[cfg(test)]
    pub waits: bool,
    /// AI Smoothness's passes and its sources' frames.
    smoother: crate::smooth::gpu::Smoother,
    /// The frames drawn, counted at each one's end ([`shader::Pipeline::trim`]).
    frame: u64,
    /// The pictures drawn so far, of every source: no two have one number.
    turns: u64,
    /// The errors that didn't last ([`lasts`]), for how long Upscale
    /// pauses after the next.
    errors: u32,
    /// Tests: the next frame's passes report an error.
    #[cfg(test)]
    spoiled: bool,
}

impl Pipeline {
    /// Whether AI Upscale's network runs over frames of `size`: on a
    /// device with compute passes, within its buffers' limits, and within
    /// [`ai::BUDGET`], timed the first time each size is asked for, on a
    /// thread of its own, Upscale's passes meanwhile: timed in the window,
    /// waiting for the GPU held it up a tenth of a second or more at each
    /// new size, and a camera whose sender changes its size every few
    /// seconds jerked each time. The log says why not, once each.
    fn ai_runs(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, size: (u32, u32)) -> bool {
        if matches!(self.ai, Networks::Unasked) {
            self.ai = Networks::build(device, queue);
        }
        if let Networks::Building(built) = &self.ai {
            let built = built
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .try_recv();
            self.ai = match built {
                Ok(Some(passes)) => Networks::Ready(std::sync::Arc::new(passes)),
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => Networks::Unavailable,
                // Upscale's passes meanwhile.
                Err(mpsc::TryRecvError::Empty) => return false,
            };
        }
        let Networks::Ready(passes) = &self.ai else {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!("AI Upscale: the GPU runs none of its passes; Upscale instead");
            });
            return false;
        };
        if let Some(cost) = self.costs.get(&size) {
            return *cost <= ai::BUDGET;
        }
        if !ai::fits(size, &device.limits()) {
            tracing::warn!(
                ?size,
                "AI Upscale: a frame too large for the GPU's buffers; Upscale instead"
            );
            self.costs.insert(size, std::time::Duration::MAX);
            return false;
        }
        if let Some((timed, done)) = &self.timing {
            let done = done
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            #[cfg(test)]
            let cost = if self.waits {
                done.recv().map_err(|_| mpsc::TryRecvError::Disconnected)
            } else {
                done.try_recv()
            };
            #[cfg(not(test))]
            let cost = done.try_recv();
            let timed = *timed;
            drop(done);
            match cost {
                Err(mpsc::TryRecvError::Empty) => return false,
                Ok(cost) => {
                    self.timing = None;
                    self.timed(timed, cost);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.timing = None;
                    self.costs.insert(timed, std::time::Duration::MAX);
                }
            }
            return self
                .costs
                .get(&size)
                .is_some_and(|cost| *cost <= ai::BUDGET);
        }
        let (send, done) = mpsc::channel();
        let (device_, queue_, passes, sampler) = (
            device.clone(),
            queue.clone(),
            passes.clone(),
            self.sampler.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("ai upscale timing".into())
            .spawn(move || {
                let cost = passes.cost(&device_, &queue_, &sampler, size);
                if send.send(cost).is_err() {
                    tracing::debug!("AI Upscale: a size timed after the window let go");
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "AI Upscale: no thread to time a size on; Upscale instead");
            self.costs.insert(size, std::time::Duration::MAX);
            return false;
        }
        self.timing = Some((size, std::sync::Mutex::new(done)));
        #[cfg(test)]
        if self.waits {
            return self.ai_runs(device, queue, size);
        }
        false
    }

    /// Takes in what a picture at `size` was timed at, and says so.
    fn timed(&mut self, size: (u32, u32), cost: std::time::Duration) {
        if cost <= ai::BUDGET {
            tracing::info!(?size, ?cost, "AI Upscale: the network's cost over a frame");
        } else {
            tracing::warn!(
                ?size,
                ?cost,
                budget = ?ai::BUDGET,
                "AI Upscale: over its budget at this size; FidelityFX Super Resolution instead"
            );
        }
        self.costs.insert(size, cost);
    }

    /// AI Upscale's passes, once built.
    fn networks(&self) -> Option<&ai::Passes> {
        self.ai.ready()
    }

    /// Whether AI Upscale's passes have been asked for, and whether
    /// they're built and in use.
    #[cfg(test)]
    pub fn ai_asked(&self) -> bool {
        !matches!(self.ai, Networks::Unasked)
    }

    #[cfg(test)]
    pub fn ai_ready(&self) -> bool {
        self.networks().is_some()
    }

    /// Asks for AI Upscale's passes and waits until they're built: whether
    /// they were.
    #[cfg(test)]
    pub fn build_ai(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if matches!(self.ai, Networks::Unasked) {
            self.ai = Networks::build(device, queue);
        }
        if let Networks::Building(built) = &self.ai {
            let built = built
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .recv();
            self.ai = built
                .ok()
                .flatten()
                .map_or(Networks::Unavailable, |passes| {
                    Networks::Ready(std::sync::Arc::new(passes))
                });
        }
        matches!(self.ai, Networks::Ready(_))
    }

    /// [`shader::Pipeline::rest`]'s work, at `now`.
    pub fn rest_at(&mut self, now: Instant) -> bool {
        self.slots
            .retain(|_, slot| now.saturating_duration_since(slot.used) < KEPT);
        let waits = self.smoother.rest(now);
        waits || !self.slots.is_empty()
    }

    /// Lets go of what [`let_go`] asked for.
    fn let_go(&mut self) {
        let asked = std::mem::take(
            &mut *LET_GO
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        self.release(asked);
    }

    /// Lets go of each source's textures and frames, as asked.
    fn release(&mut self, asked: Vec<(String, bool, bool)>) {
        for (key, textures, frames) in asked {
            if textures {
                self.slots.retain(|(kept, _), _| *kept != key);
            }
            if frames {
                self.smoother.forget(&key);
            }
        }
    }

    /// AI Smoothness's, for tests.
    #[cfg(test)]
    pub fn smoother(&mut self) -> &mut crate::smooth::gpu::Smoother {
        &mut self.smoother
    }

    /// Whether the source `key` has textures kept, at any size.
    #[cfg(test)]
    pub fn keeps(&self, key: &str) -> bool {
        self.slots.keys().any(|(kept, _)| kept == key)
    }

    /// [`let_go`]'s work for the source `key`, without the window's
    /// queue other tests' pipelines share.
    #[cfg(test)]
    pub fn let_go_of(&mut self, key: &str, textures: bool, frames: bool) {
        self.release(vec![(key.to_owned(), textures, frames)]);
    }

    /// Has the next frame's passes report an error, as a GPU might.
    #[cfg(test)]
    pub fn spoil(&mut self) {
        self.spoiled = true;
    }

    /// What AI Upscale's network was timed at over a frame of `size`.
    #[cfg(test)]
    pub fn ai_cost(&self, size: (u32, u32)) -> Option<std::time::Duration> {
        self.costs.get(&size).copied()
    }
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        MADE.store(true, Ordering::Relaxed);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("upscale"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("upscale layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("upscale sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("upscale pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = |entry: &str, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let own = wgpu::TextureFormat::Rgba8Unorm;
        Self {
            deblock: pipeline("deblock", own, None),
            easu: pipeline("easu", own, None),
            present: pipeline(
                "present",
                format,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            most: device.limits().max_texture_dimension_2d.min(MOST_SIDE),
            layout,
            sampler,
            slots: HashMap::new(),
            ai: Networks::Unasked,
            costs: HashMap::new(),
            timing: None,
            #[cfg(test)]
            waits: true,
            smoother: crate::smooth::gpu::Smoother::default(),
            frame: 0,
            turns: 0,
            errors: 0,
            #[cfg(test)]
            spoiled: false,
        }
    }

    fn trim(&mut self) {
        self.let_go();
        self.frame = self.frame.wrapping_add(1);
        let now = Instant::now();
        self.slots
            .retain(|_, slot| now.saturating_duration_since(slot.used) < KEPT);
        self.smoother.trim();
    }

    /// The window was minimized: its videos' textures and frames, up to
    /// 256 MB each with AI Smoothness, would wait there for a frame to end.
    /// Another window's, drawn within [`KEPT`], stay.
    fn rest(&mut self) -> bool {
        self.rest_at(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_picture_is_grown_within_the_largest_side() {
        assert_eq!(easu_size((2560, 1440), 4096), (2560, 1440));
        assert_eq!(easu_size((8192, 4608), 4096), (4096, 2304));
        assert_eq!(easu_size((1000, 9000), 4096), (455, 4096));
    }

    /// A tile zoomed frame by frame keeps only the textures at its newest
    /// size; another window's, or another copy's in the same frame, stay.
    #[test]
    fn a_source_drawn_at_a_new_size_lets_go_of_its_window_s_last_one() {
        let now = Instant::now();
        let main = (1920, 1080);
        let popped = (800, 600);
        // This window's, drawn the frame before: it goes.
        assert!(!stays((4, main, now), 5, main, now));
        // Drawn in this frame, as a second copy of the source: it stays.
        assert!(stays((5, main, now), 5, main, now));
        // Another window's, drawn just now: it stays, until it's not drawn.
        assert!(stays((4, popped, now), 5, main, now));
        assert!(!stays((4, popped, now), 5, main, now + SHARED));
    }

    /// Out of memory pauses Upscale, longer each time; a validation error
    /// is the only one that turns it off.
    #[test]
    fn upscale_pauses_longer_after_each_error_that_passes() {
        assert_eq!(pause_for(0), PAUSE);
        assert_eq!(pause_for(1), PAUSE * 2);
        assert_eq!(pause_for(40), MOST_PAUSE);
        let out = wgpu::Error::OutOfMemory {
            source: Box::new(std::io::Error::other("out of memory")),
        };
        assert!(!lasts(&out));
    }
}
