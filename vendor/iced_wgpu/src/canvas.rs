//! BACKCORD port: a window kept as it was last drawn, for the frames in which
//! only pictures or parts moved on ([`crate::swap`]). The screen's own
//! textures can't be drawn on in part: what one holds after it was shown is
//! nobody's word. So with this the frame is drawn on a texture the size of
//! the window that stays, only where it changed, and copied to the screen's
//! whole.
//!
//! It takes the window's size in the graphics card's memory, four bytes a
//! pixel, so it's there only while such frames follow one another, and goes
//! [`KEPT`] after the last, or as the window closes or is minimized. A
//! thread makes it and lets go of it: until it's there, and whenever it
//! can't be made or copied to the screen, the frame goes to the screen as
//! without it. So does one that changes over a [`WHOLE`]th of the window, or
//! draws it anew.
//!
//! A text field's caret changes less than any of these are for: one that
//! blinks in a window otherwise still ([`Pace::blinks`]) neither has it made
//! nor keeps it.
//!
//! The environment's `BACKCORD_CANVAS=0` has it off.

use crate::Renderer;
use crate::core::{Color, Rectangle, Size};
use crate::graphics::Viewport;

use std::cell::Cell;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

/// How many frames in a row have to change little before it's made: until
/// then nothing says that more come.
const FIRST: u32 = 3;

/// A frame that changes more than one part in this many of the window is
/// drawn whole.
const WHOLE: u64 = 3;

/// How long it stays after the last frame drawn on it.
const KEPT: Duration = Duration::from_secs(3);

/// How long after the last frame a caret's blink comes at least: each half a
/// second, with nothing else moving.
const APART: Duration = Duration::from_millis(400);

/// How much a caret's blink changes at most, in square units, the edge drawn
/// round it with it. The words of a clock are three times that.
const SPECK: f32 = 200.0;

/// How long none is asked for after one couldn't be made: the card may have
/// no memory left for it.
const REFUSED: Duration = Duration::from_secs(60);

/// How many places a frame is drawn in at most: each goes through every
/// layer that reaches it.
const PLACES: usize = 12;

/// What one more place costs, taken as this many pixels: two are drawn as
/// one when what lies between them is less.
const PLACE: u64 = 128 * 128;

/// Whether windows have one: unless the environment says no. Read once.
pub(crate) fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| {
        std::env::var_os("BACKCORD_CANVAS").is_none_or(|value| value != "0")
    })
}

/// What a frame was drawn for: another of any of these is another frame
/// everywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    size: Size<u32>,
    scale: f32,
    ground: [f32; 4],
    /// The device's errors by then: one may have spoiled what was drawn.
    errors: u32,
}

/// Where a frame is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// On the screen, whole.
    Screen,
    /// On the canvas, whole.
    Whole,
    /// On the canvas, where it changed.
    Changed,
}

/// Which way each frame goes.
#[derive(Debug, Default)]
struct Pace {
    /// How many frames that changed little followed one another.
    row: u32,
    /// The frame the canvas holds is the window's last.
    held: Option<Seen>,
    /// The next frame is drawn anew.
    fresh: bool,
    /// The last frame went on the canvas, and only moved on.
    warm: bool,
}

impl Pace {
    /// The window's layers aren't the last frame's any more.
    fn anew(&mut self) {
        self.row = 0;
        self.held = None;
        self.fresh = true;
    }

    /// The next frame comes this long after the last. Frames so far apart
    /// that a canvas would go between them don't ask for one: it would be
    /// made for each and used once.
    fn after(&mut self, wait: Duration) {
        if wait >= KEPT {
            self.row = 0;
        }
    }

    /// Whether the next frame, this long after the last, is but a caret's
    /// blink: it changes that many `pixels` at `scale`, and nothing else
    /// moves. One drawn anew isn't.
    fn blinks(&self, wait: Duration, pixels: u64, scale: f32) -> bool {
        !self.fresh && wait >= APART && pixels as f32 <= SPECK * scale * scale
    }

    /// The way of a caret's blink: on the `canvas` if there's one, but it
    /// doesn't count towards one.
    fn blink(&mut self, seen: Seen, canvas: bool) -> Way {
        if canvas {
            return self.next(seen, true, canvas);
        }
        self.held = None;
        self.warm = false;
        Way::Screen
    }

    /// The way of a frame that changes `little` of the last one, or not,
    /// with a `canvas` there or without.
    ///
    /// A window whose pictures move is still drawn anew now and then: that
    /// frame goes on the canvas too, for the next to be drawn where they
    /// change. Another after it doesn't: a list that scrolls has no use for
    /// a canvas.
    fn next(&mut self, seen: Seen, little: bool, canvas: bool) -> Way {
        let fresh = std::mem::take(&mut self.fresh);
        let warm = std::mem::take(&mut self.warm);
        if !little {
            self.row = 0;
            self.held = None;
            return Way::Screen;
        }
        self.row = self.row.saturating_add(1);
        if canvas && self.held == Some(seen) {
            self.warm = true;
            return Way::Changed;
        }
        let ready = if canvas {
            warm || !fresh
        } else {
            self.row >= FIRST
        };
        if !ready {
            self.held = None;
            return Way::Screen;
        }
        self.held = Some(seen);
        self.warm = !fresh;
        Way::Whole
    }
}

/// How many frames went each way, and how many of the window's pixels those
/// drawn where they changed drew.
#[derive(Clone, Copy, Debug, Default)]
struct Drawn {
    screen: u32,
    whole: u32,
    changed: u32,
    pixels: u64,
    of: u64,
}

thread_local! {
    /// Those of this thread's windows since they were last told.
    static DRAWN: Cell<Drawn> = Cell::default();
}

fn count(add: impl FnOnce(&mut Drawn)) {
    let mut drawn = DRAWN.get();
    add(&mut drawn);
    DRAWN.set(drawn);
}

/// What it was good for since this was last asked, for the performance
/// readout; none when it's off.
pub(crate) fn said() -> Option<String> {
    wanted().then(|| {
        let Drawn {
            screen,
            whole,
            changed,
            pixels,
            of,
        } = DRAWN.take();
        let part = pixels as f64 / of.max(1) as f64 * 100.0;
        format!(
            "canvas: {screen} frames on the screen, {whole} whole on it, \
             {changed} where they changed ({part:.1}% of the window)"
        )
    })
}

/// What the window and the thread beside it share.
#[derive(Default)]
struct Held {
    canvas: Option<wgpu::Texture>,
    /// When a frame was last drawn on it, or it was made.
    used: Option<Instant>,
    ground: Option<Arc<Ground>>,
    /// The size of the one being made.
    asked: Option<Size<u32>>,
    /// When one couldn't be.
    refused: Option<Instant>,
    /// A thread has it in hand.
    tended: bool,
    /// Which of the window's threads, one after another, does.
    turn: u32,
}

/// A window's canvas.
#[derive(Default)]
pub(crate) struct Canvas {
    pace: Pace,
    /// When the last frame came.
    last: Option<Instant>,
    held: Arc<Mutex<Held>>,
    /// Wakes the thread; let go of, it ends the thread, which holds the
    /// device: Direct3D 12 makes no new one on a card while a lost one is
    /// held.
    thread: Option<Sender<()>>,
}

fn lock(held: &Mutex<Held>) -> std::sync::MutexGuard<'_, Held> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Canvas {
    /// The window is drawn anew, or its last frame wasn't all there.
    pub(crate) fn anew(&mut self) {
        self.pace.anew();
    }

    /// Lets go of it, as the window shows no more.
    pub(crate) fn release(&mut self) {
        self.pace = Pace::default();
        self.thread = None;
        let mut held = lock(&self.held);
        held.canvas = None;
        held.asked = None;
        held.tended = false;
        held.turn += 1;
    }

    /// The way of the frame `seen`, which changes `little` of the last one
    /// or not, by `pixels`, and the canvas and what fills its ground unless
    /// it's the screen's.
    fn next(
        &mut self,
        engine: &crate::Engine,
        seen: Seen,
        little: bool,
        pixels: u64,
    ) -> Option<(Way, wgpu::Texture, Arc<Ground>)> {
        let now = Instant::now();
        let mut blinks = false;
        if let Some(last) = self.last.replace(now) {
            let wait = now.saturating_duration_since(last);
            self.pace.after(wait);
            blinks = little && self.pace.blinks(wait, pixels, seen.scale);
        }
        let mut held = lock(&self.held);
        let fits = |canvas: &wgpu::Texture| {
            (canvas.width(), canvas.height())
                == (seen.size.width, seen.size.height)
        };
        if held.canvas.as_ref().is_some_and(|canvas| !fits(canvas)) {
            held.canvas = None;
        }
        let canvas = held.canvas.is_some();
        let way = if blinks {
            self.pace.blink(seen, canvas)
        } else {
            self.pace.next(seen, little, canvas)
        };
        if way == Way::Screen {
            return None;
        }
        if let (Some(canvas), Some(ground)) = (&held.canvas, &held.ground) {
            let kept = (way, canvas.clone(), ground.clone());
            // What only a caret draws on goes as if nothing did.
            if !blinks {
                held.used = Some(Instant::now());
            }
            return Some(kept);
        }
        // It's made beside the window, whose frames go to the screen
        // meanwhile.
        self.pace.held = None;
        let refused = held.refused.is_some_and(|at| at.elapsed() < REFUSED);
        if refused || held.asked == Some(seen.size) {
            return None;
        }
        held.asked = Some(seen.size);
        if held.tended {
            if let Some(thread) = &self.thread {
                let _ = thread.send(());
            }
            return None;
        }
        held.tended = true;
        held.turn += 1;
        let turn = held.turn;
        drop(held);
        self.thread = tend(engine, Arc::downgrade(&self.held), turn);
        if self.thread.is_none() {
            let mut held = lock(&self.held);
            held.asked = None;
            held.tended = false;
            held.refused = Some(Instant::now());
        }
        None
    }
}

fn extent(size: Size<u32>) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: size.width,
        height: size.height,
        depth_or_array_layers: 1,
    }
}

/// A texture to draw a window of `size` on.
fn texture(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    size: Size<u32>,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("backcord canvas"),
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Starts the thread that has `held` in hand for its `turn`: what wakes it,
/// or none when it couldn't start.
fn tend(
    engine: &crate::Engine,
    held: Weak<Mutex<Held>>,
    turn: u32,
) -> Option<Sender<()>> {
    let (wake, woken) = channel();
    let (device, queue) = (engine.device.clone(), engine.queue.clone());
    let format = engine.format;
    std::thread::Builder::new()
        .name("backcord-gpu-canvas".to_owned())
        .spawn(move || {
            let mut after = 0;
            loop {
                let wait = match step(&device, format, &held, turn, after) {
                    Step::Again(wait) => {
                        after = 0;
                        wait
                    }
                    // NVIDIA's driver gives the memory back once commands
                    // come.
                    Step::GiveBack => {
                        let nothing = || crate::nothing(&device, &queue);
                        if crate::errors::beside(nothing).is_none() {
                            return;
                        }
                        after += 1;
                        crate::GiveBack::APART
                    }
                    Step::End => return,
                };
                let woke = woken.recv_timeout(wait);
                if woke == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
            }
        })
        .inspect_err(|error| {
            log::warn!("no thread to make the canvas on: {error}");
        })
        .ok()
        .map(|_| wake)
}

/// What the thread does next.
#[derive(Debug, PartialEq)]
enum Step {
    /// Looks again after this long, or once woken.
    Again(Duration),
    /// Nothing is in hand any more: sends commands that do nothing.
    GiveBack,
    /// It's done, or the window is done with it.
    End,
}

/// Makes what's asked for, or lets go of what wasn't used for [`KEPT`]: in a
/// still window no frame comes to look. `after` is how many times it gave
/// back since.
fn step(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    held: &Weak<Mutex<Held>>,
    turn: u32,
    after: u32,
) -> Step {
    let (asked, ground) = {
        let Some(held) = held.upgrade() else {
            return Step::End;
        };
        let mut held = lock(&held);
        if held.turn != turn || crate::errors::device_lost() {
            return Step::End;
        }
        let Some(asked) = held.asked else {
            let used = held.used.map_or(KEPT, |used| used.elapsed());
            let left = KEPT.saturating_sub(used);
            if held.canvas.is_some() && !left.is_zero() {
                return Step::Again(left);
            }
            held.canvas = None;
            if after < crate::GiveBack::AFTER {
                return Step::GiveBack;
            }
            held.tended = false;
            return Step::End;
        };
        (asked, held.ground.clone())
    };
    let made = crate::errors::tried(|| {
        let ground =
            ground.unwrap_or_else(|| Arc::new(Ground::new(device, format)));
        (texture(device, format, asked), ground)
    });

    let Some(held) = held.upgrade() else {
        return Step::End;
    };
    let mut held = lock(&held);
    if held.turn != turn {
        return Step::End;
    }
    // Resized since, the window asked for another.
    if held.asked != Some(asked) {
        return Step::Again(Duration::ZERO);
    }
    held.asked = None;
    if let Some((canvas, ground)) = made {
        held.canvas = Some(canvas);
        held.ground = Some(ground);
        held.used = Some(Instant::now());
        held.refused = None;
        Step::Again(KEPT)
    } else {
        held.refused = Some(Instant::now());
        Step::GiveBack
    }
}

/// The window's own colour in the place drawn anew, instead of what was
/// there: a render pass clears a whole texture or nothing of it.
pub(crate) struct Ground {
    pipeline: wgpu::RenderPipeline,
    colour: wgpu::Buffer,
    constants: wgpu::BindGroup,
}

impl Ground {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Self {
        let layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("backcord ground"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                    count: None,
                }],
            });
        let colour = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("backcord ground"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let constants = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backcord ground"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: colour.as_entire_binding(),
            }],
        });
        let shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("backcord ground"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("shader/ground.wgsl").into(),
                ),
            });
        let layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("backcord ground"),
                bind_group_layouts: &[&layout],
                push_constant_ranges: &[],
            });
        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("backcord ground"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
        Self {
            pipeline,
            colour,
            constants,
        }
    }

    pub(crate) fn set(&self, queue: &wgpu::Queue, colour: [f32; 4]) {
        queue.write_buffer(&self.colour, 0, bytemuck::cast_slice(&colour));
    }

    /// Fills the pass's viewport, as far as its scissor lets it.
    pub(crate) fn fill(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.constants, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Where a frame changed, in the window's pixels: few places, together all of
/// it.
#[derive(Debug)]
struct Damage {
    window: Rectangle,
    scale: f32,
    places: Vec<Rectangle<u32>>,
}

fn area(place: &Rectangle<u32>) -> u64 {
    u64::from(place.width) * u64::from(place.height)
}

/// The smallest place that has both.
fn union(a: &Rectangle<u32>, b: &Rectangle<u32>) -> Rectangle<u32> {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rectangle {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

/// What both have.
fn common(a: &Rectangle<u32>, b: &Rectangle<u32>) -> Option<Rectangle<u32>> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (right, bottom) = (
        (a.x + a.width).min(b.x + b.width),
        (a.y + a.height).min(b.y + b.height),
    );
    (right > x && bottom > y).then(|| Rectangle {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

impl Damage {
    fn new(viewport: &Viewport) -> Self {
        Self {
            window: Rectangle::with_size(viewport.physical_size()).into(),
            scale: viewport.scale_factor(),
            places: Vec::new(),
        }
    }

    /// What's drawn in `bounds`, in units, changed. The shaders put an edge
    /// on the nearest pixel's and draw a box half a pixel past it: a pixel
    /// round the ones it touches has it all.
    fn add(&mut self, bounds: Rectangle) {
        let bounds = bounds * self.scale;
        let (x, y) = (bounds.x.floor() - 1.0, bounds.y.floor() - 1.0);
        let grown = Rectangle {
            x,
            y,
            width: (bounds.x + bounds.width).ceil() + 1.0 - x,
            height: (bounds.y + bounds.height).ceil() + 1.0 - y,
        };
        if let Some(seen) = self
            .window
            .intersection(&grown)
            .filter(|seen| seen.width >= 1.0 && seen.height >= 1.0)
        {
            self.put(Rectangle {
                x: seen.x as u32,
                y: seen.y as u32,
                width: seen.width as u32,
                height: seen.height as u32,
            });
        }
    }

    fn put(&mut self, mut place: Rectangle<u32>) {
        let together = |a: &Rectangle<u32>, b: &Rectangle<u32>| {
            area(&union(a, b)).saturating_sub(area(a) + area(b))
        };
        while let Some(other) = self
            .places
            .iter()
            .position(|other| together(other, &place) <= PLACE)
        {
            place = union(&self.places.swap_remove(other), &place);
        }
        self.places.push(place);
        if self.places.len() <= PLACES {
            return;
        }
        let nearest = (0..self.places.len())
            .flat_map(|a| (0..a).map(move |b| (b, a)))
            .min_by_key(|&(a, b)| together(&self.places[a], &self.places[b]));
        if let Some((a, b)) = nearest {
            // The later first, so that the other keeps its place.
            let b = self.places.swap_remove(b);
            let a = self.places.swap_remove(a);
            self.put(union(&a, &b));
        }
    }

    fn pixels(&self) -> u64 {
        self.places.iter().map(area).sum()
    }

    /// It's little enough to be drawn by itself.
    fn little(&self) -> bool {
        let window = self.window.width as u64 * self.window.height as u64;
        self.pixels() * WHOLE <= window
    }
}

impl Renderer {
    /// Draws the frame prepared by way of the canvas; false when it goes to
    /// the `screen` as any other. `changed` is what moved on since the last,
    /// in units; none when the frame isn't the window's (a picture of it).
    pub(crate) fn render_on_canvas(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        screen: &wgpu::TextureView,
        clear_color: Option<Color>,
        viewport: &Viewport,
        changed: &[Rectangle],
    ) -> bool {
        let Some(canvas) = &mut self.canvas else {
            return false;
        };
        let size = viewport.physical_size();
        let shown = screen.texture();
        let copied = shown.usage().contains(wgpu::TextureUsages::COPY_DST)
            && shown.format() == self.engine.format
            && (shown.width(), shown.height()) == (size.width, size.height);
        let Some(ground) = clear_color.filter(|_| copied).map(crate::ground)
        else {
            canvas.anew();
            count(|drawn| drawn.screen += 1);
            return false;
        };

        let mut damage = Damage::new(viewport);
        for bounds in changed {
            damage.add(*bounds);
        }
        // A shader may draw anything new, in its own bounds.
        let mut meshes = false;
        for layer in self.layers.iter() {
            meshes |= !layer.triangles.is_empty();
            for instance in &layer.primitives {
                if let Some(seen) = instance.bounds.intersection(&layer.bounds)
                {
                    damage.add(seen);
                }
            }
        }

        let seen = Seen {
            size,
            scale: viewport.scale_factor(),
            ground,
            errors: crate::errors::count(),
        };
        // Meshes, which BACKCORD draws none of, are drawn through a texture
        // as large as the window.
        let little = !meshes && damage.little();
        let Some((way, texture, filling)) =
            canvas.next(&self.engine, seen, little, damage.pixels())
        else {
            count(|drawn| drawn.screen += 1);
            return false;
        };
        count(|drawn| {
            if way == Way::Changed {
                drawn.changed += 1;
                drawn.pixels += damage.pixels();
                drawn.of += u64::from(size.width) * u64::from(size.height);
            } else {
                drawn.whole += 1;
            }
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let done = way == Way::Changed
            && self.render_places(
                encoder,
                &view,
                &filling,
                viewport,
                &damage.places,
            );
        if !done {
            // The same ground everywhere as the places drawn after get.
            filling.set(&self.engine.queue, ground);
            filling.fill(&mut pass(
                encoder,
                &view,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            ));
            self.render(encoder, &view, None, viewport);
        }
        encoder.copy_texture_to_texture(
            texture.as_image_copy(),
            shown.as_image_copy(),
            extent(size),
        );
        true
    }

    /// Draws the layers anew in each of `places`, over the window's own
    /// colour, as `render` draws them everywhere. False when a shader there
    /// needs a pass of its own, which only `render` gives it.
    fn render_places(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        canvas: &wgpu::TextureView,
        ground: &Ground,
        viewport: &Viewport,
        places: &[Rectangle<u32>],
    ) -> bool {
        if places.is_empty() {
            return true;
        }
        let scale = viewport.scale_factor();
        let window = Rectangle::<f32>::from(Rectangle::with_size(
            viewport.physical_size(),
        ));
        let shown = crate::covered::shown(
            self.layers.iter(),
            viewport.physical_size(),
            scale,
        );
        let mut pass = pass(encoder, canvas, wgpu::LoadOp::Load);
        let scissor = |pass: &mut wgpu::RenderPass<'_>, at: Rectangle<u32>| {
            pass.set_scissor_rect(at.x, at.y, at.width, at.height);
        };

        for place in places {
            scissor(&mut pass, *place);
            ground.fill(&mut pass);

            // Those prepared are counted whether they reach the place or not.
            let (mut quads, mut texts) = (0, 0);
            #[cfg(any(feature = "svg", feature = "image"))]
            let mut images = 0;
            for (layer, shown) in self.layers.iter().zip(&shown) {
                let Some(bounds) = window.intersection(&(layer.bounds * scale))
                else {
                    continue;
                };
                let Some(seen) = bounds.snap() else {
                    continue;
                };
                // One that solid boxes hide is counted as one elsewhere.
                let seen = common(&seen, place).filter(|_| !shown.hidden);

                let boxes = layer.quads.borrow();
                if !boxes.is_empty() {
                    if let Some(seen) = seen {
                        self.quad.render(
                            &self.engine.quad_pipeline,
                            quads,
                            &[seen],
                            &[],
                            &boxes,
                            &mut pass,
                        );
                    }
                    quads += 1;
                }

                if !layer.primitives.is_empty() && seen.is_some() {
                    let storage = self
                        .engine
                        .primitive_storage
                        .read()
                        .expect("Read primitive storage");
                    for instance in &layer.primitives {
                        let at = instance.bounds * scale;
                        let Some(seen) = at
                            .intersection(&bounds)
                            .and_then(Rectangle::snap)
                            .and_then(|seen| common(&seen, place))
                        else {
                            continue;
                        };
                        pass.set_viewport(
                            at.x, at.y, at.width, at.height, 0.0, 1.0,
                        );
                        scissor(&mut pass, seen);
                        if !instance.primitive.draw(&storage, &mut pass) {
                            return false;
                        }
                    }
                    pass.set_viewport(
                        0.0,
                        0.0,
                        window.width,
                        window.height,
                        0.0,
                        1.0,
                    );
                }

                #[cfg(any(feature = "svg", feature = "image"))]
                if !layer.images.borrow().is_empty() {
                    if let Some(seen) = seen {
                        self.image.render(
                            &self.engine.image_pipeline,
                            images,
                            seen,
                            &mut pass,
                        );
                    }
                    images += 1;
                }

                let words = layer.text.borrow();
                if !words.is_empty() {
                    texts += match seen {
                        Some(seen) => self.text.render(
                            &self.engine.text_pipeline,
                            &self.text_viewport,
                            texts,
                            &words,
                            seen,
                            &mut pass,
                        ),
                        None => crate::text::groups(&words),
                    };
                }
            }
        }
        true
    }
}

fn pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("backcord canvas"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    })
}

#[cfg(test)]
mod tests;
