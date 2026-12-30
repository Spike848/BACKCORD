//! Animated Background (`settings/pages/fun_extras_page.rs`): a shader pack
//! drawn by the GPU under the whole window, the window's grounds letting it
//! through. A frame that comes later than the time limit allows counts
//! against the pack: after a run of them it drops its detail, then half
//! its frames, and at the end stands still. With software rendering (the
//! CPU draws the window, where iced's shader widget draws nothing) a still
//! picture of the pack is drawn with plain shapes instead, or one that
//! moves once a second.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme as IcedTheme,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    widget::shader,
    window,
};

use crate::{
    app::{App, Message},
    layout::Prefs,
    settings::fun_extras_page::{self as plugins, FunExtras},
    swaps::{self, Step},
    theme::Theme,
};

type Renderer = iced::Renderer;

/// A shader pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pack {
    Silk,
    Aurora,
    Bokeh,
    Plasma,
    Starfield,
}

impl Pack {
    pub const ALL: [Pack; 5] = [
        Pack::Silk,
        Pack::Aurora,
        Pack::Bokeh,
        Pack::Plasma,
        Pack::Starfield,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Pack::Silk => "silk",
            Pack::Aurora => "aurora",
            Pack::Bokeh => "bokeh",
            Pack::Plasma => "plasma",
            Pack::Starfield => "starfield",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Pack::Silk => "Silk Waves",
            Pack::Aurora => "Aurora",
            Pack::Bokeh => "Bokeh",
            Pack::Plasma => "Plasma",
            Pack::Starfield => "Starfield",
        }
    }

    fn index(self) -> u8 {
        match self {
            Pack::Silk => 0,
            Pack::Aurora => 1,
            Pack::Bokeh => 2,
            Pack::Plasma => 3,
            Pack::Starfield => 4,
        }
    }
}

/// The pack chosen; Silk Waves unless one is.
pub fn pack(prefs: &Prefs) -> Pack {
    let key = plugins::text_of(prefs, plugins::FX_PACK).trim();
    Pack::ALL
        .into_iter()
        .find(|pack| pack.key() == key)
        .unwrap_or(Pack::Silk)
}

/// A number setting, `default` when empty or unreadable, within limits.
fn number(prefs: &Prefs, key: &str, default: u32, least: u32, most: u32) -> u32 {
    plugins::text_of(prefs, key)
        .trim()
        .parse()
        .unwrap_or(default)
        .clamp(least, most)
}

/// What the plug-in was asked: on, in this window (not a chat window), and
/// no color theme in its place.
pub fn on(prefs: &Prefs) -> bool {
    plugins::is_on(prefs, FunExtras::Background)
        && !crate::chatwin::is_child()
        && !crate::colour_theme::on(prefs)
}

/// How much of it shows through the grounds, from 0 to 1.
pub fn show(prefs: &Prefs) -> f32 {
    number(prefs, plugins::FX_SHOW, 40, 0, 95) as f32 / 100.0
}

/// Whether any of it does: at 0 the grounds are solid, and nobody would see it
/// move behind them.
pub fn seen(prefs: &Prefs) -> bool {
    show(prefs) > 0.0
}

/// Follow the music: the pack goes by the sound BACKCORD plays
/// (`backcord_core::music_level`) and stands still without any.
fn follows(prefs: &Prefs) -> bool {
    plugins::text_of(prefs, plugins::FX_MUSIC) == "on"
}

/// Whether the music is to be listened for now: only while a pack that
/// follows it shows and may move.
pub fn listens(app: &App) -> bool {
    let prefs = &app.layout.prefs;
    follows(prefs)
        && on(prefs)
        && !picture_shown(prefs)
        && app.window_shows()
        && crate::pictures::plays(app)
        && seen(prefs)
        && number(prefs, plugins::FX_SPEED, 100, 0, 400) > 0
        && (backcord_iced_kit::renderer::gpu()
            || plugins::text_of(prefs, plugins::FX_CPU) == "slow")
}

/// Each time music begins after a silence, for the window to be drawn once:
/// the pack goes on by itself from there.
pub fn began() -> impl iced::futures::Stream<Item = ()> {
    iced::futures::stream::unfold((), |()| async {
        backcord_core::music_level::began().await;
        Some(((), ()))
    })
}

/// Appearance's custom picture is shown, which it gives way to.
fn picture_shown(prefs: &Prefs) -> bool {
    prefs
        .backdrop
        .as_deref()
        .is_some_and(|file| !file.is_empty())
}

/// `theme` with grounds it shows through, while it's drawn.
pub fn see_through(app: &App, mut theme: Theme) -> Theme {
    let prefs = &app.layout.prefs;
    if !on(prefs) || picture_shown(prefs) {
        return theme;
    }
    let solid = 1.0 - show(prefs);
    for ground in [
        &mut theme.rail,
        &mut theme.sidebar,
        &mut theme.panel,
        &mut theme.chat,
        &mut theme.stage,
    ] {
        ground.a *= solid;
    }
    theme
}

// The time limit.

/// How far the pack has stepped down to keep to the time limit.
pub const FULL: u8 = 0;
pub const LESS_DETAIL: u8 = 1;
pub const FEWER_FRAMES: u8 = 2;
pub const STILL: u8 = 3;
/// Drawn by the CPU, still or slow.
const SOFTWARE: u8 = 4;
/// What the window last drew, for the dialog; 255 before it drew.
static LEVEL: AtomicU8 = AtomicU8::new(u8::MAX);
/// Whether the window's last view drew it: off, or under Appearance's
/// picture or a Theme Kit's backdrop, it isn't, whatever [`LEVEL`] says.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Late frames in a row that step it down, and frames in time in a row
/// that step it up again (never from standing still).
const LATE_RUN: u32 = 12;
const KEPT_RUN: u32 = 600;

/// Steps the pack down while its frames come late.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Governor {
    pub level: u8,
    late: u32,
    kept: u32,
}

impl Governor {
    /// A frame came `late` after it was due; the level after it.
    pub fn frame(&mut self, late: Duration, limit: Duration) -> u8 {
        if self.level >= STILL {
            return self.level;
        }
        if late > limit {
            self.late += 1;
            self.kept = 0;
            if self.late >= LATE_RUN {
                self.level += 1;
                self.late = 0;
            }
        } else {
            self.late = self.late.saturating_sub(1);
            if late < limit / 4 {
                self.kept += 1;
                if self.kept >= KEPT_RUN && self.level > FULL {
                    self.level -= 1;
                    self.kept = 0;
                }
            }
        }
        self.level
    }
}

/// What the dialog says of it.
pub fn status() -> &'static str {
    said(SHOWN.load(Ordering::Relaxed), LEVEL.load(Ordering::Relaxed))
}

/// What the dialog says of it, drawn (`shown`) at `level` or not.
fn said(shown: bool, level: u8) -> &'static str {
    if !shown {
        return "Not drawn now.";
    }
    match level {
        FULL => "Drawn by the GPU, in full.",
        LESS_DETAIL => "Drawn by the GPU, with less detail to keep to the time limit.",
        FEWER_FRAMES => "Drawn by the GPU, with half the frames to keep to the time limit.",
        STILL => "Standing still: its frames kept going past the time limit.",
        SOFTWARE => "Software rendering: drawn with plain shapes.",
        _ => "Not drawn now.",
    }
}

/// Another backdrop is drawn under the window in its place.
pub fn given_way() {
    SHOWN.store(false, Ordering::Relaxed);
}

/// Under the window, while it's on and no picture is.
pub fn backdrop(app: &App) -> Option<Element<'_, Message>> {
    let prefs = &app.layout.prefs;
    let shown = on(prefs) && !picture_shown(prefs);
    SHOWN.store(shown, Ordering::Relaxed);
    if !shown {
        return None;
    }
    let colour = |c: Color| [c.r, c.g, c.b, 1.0];
    let base = app.theme_solid.chat;
    let accent = app.theme.accent;
    let moving = crate::pictures::plays(app) && seen(prefs);
    let speed = number(prefs, plugins::FX_SPEED, 100, 0, 400) as f32 / 100.0;
    let pack = pack(prefs);
    if backcord_iced_kit::renderer::gpu() {
        // The screen's own frames unless fewer are asked for.
        let fps: Option<u32> = plugins::text_of(prefs, plugins::FX_FPS).trim().parse().ok();
        let limit = number(prefs, plugins::FX_BUDGET, 8, 1, 100);
        return Some(
            shader::Shader::new(Fx {
                pack: pack.index(),
                speed,
                frame: fps.map(|fps| Duration::from_secs(1) / fps.clamp(1, 120)),
                limit: Duration::from_millis(u64::from(limit)),
                accent: colour(accent),
                base: colour(base),
                // Held at no speed, or wholly hidden, it asks for no frames.
                moving: moving && speed > 0.0,
                music: follows(prefs),
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        );
    }
    LEVEL.store(SOFTWARE, Ordering::Relaxed);
    let slow = plugins::text_of(prefs, plugins::FX_CPU) == "slow" && moving;
    Some(Element::new(Still {
        pack,
        speed,
        slow,
        music: follows(prefs),
        base,
        accent,
    }))
}

// The GPU's.

/// The shader program: the pack, how fast, how far apart its frames are
/// (none for each of the screen's) and their time limit.
#[derive(Clone, Copy)]
struct Fx {
    pack: u8,
    speed: f32,
    frame: Option<Duration>,
    limit: Duration,
    accent: [f32; 4],
    base: [f32; 4],
    moving: bool,
    /// It goes as fast as the music is loud.
    music: bool,
}

/// When the pack's next frame is due.
#[derive(Debug, Default)]
struct Pace(Option<Instant>);

impl Pace {
    /// The window is drawn at `now`, the pack's frames `every` so far apart
    /// or, with none, each of the screen's, which shows one a `period`: how
    /// late the frame due came, when it did.
    ///
    /// Frames set further apart keep their own beat, whatever a frame took
    /// and whatever else has the window drawn between two. Such a frame
    /// shows on the screen's next after its time, so up to a period after
    /// isn't late.
    fn frame(
        &mut self,
        now: Instant,
        every: Option<Duration>,
        period: Duration,
    ) -> Option<Duration> {
        // Not drawn for about a second, it couldn't be seen
        // (`widgets::unseen`): it starts again, and none of it was late.
        let rested = backcord_iced_kit::widgets::unseen::UNSEEN * 9 / 10;
        let before = self
            .0
            .filter(|due| now.saturating_duration_since(*due) < rested);
        let Some(every) = every else {
            self.0 = Some(now + period);
            return before.map(|due| now.saturating_duration_since(due));
        };
        match before {
            Some(due) if now < due => None,
            Some(due) => {
                let next = due + every;
                self.0 = Some(if next > now { next } else { now + every });
                Some(now.duration_since(due).saturating_sub(period))
            }
            None => {
                self.0 = Some(now + every);
                None
            }
        }
    }
}

/// How far the pack has got: moved on between the window's whole frames
/// too, with no widget asked.
#[derive(Default)]
struct FxState(Rc<RefCell<Going>>);

#[derive(Default)]
struct Going {
    /// When it last moved; none at rest, so it goes on from where it was.
    last: Option<Instant>,
    seconds: f64,
    /// The music's level as it shows, a little behind what's heard.
    level: f32,
    pace: Pace,
    governor: Governor,
    moment: Arc<Moment>,
}

/// What a frame of the pack shows, read by the shader each time the window
/// is presented: the bits of its seconds, before its speed, its detail and
/// the music's level.
#[derive(Debug, Default)]
struct Moment {
    seconds: AtomicU32,
    detail: AtomicU32,
    level: AtomicU32,
}

impl Moment {
    fn put(place: &AtomicU32, value: f32) {
        place.store(value.to_bits(), Ordering::Relaxed);
    }

    /// Its seconds and its detail.
    fn read(&self) -> [f32; 2] {
        [&self.seconds, &self.detail].map(|bits| f32::from_bits(bits.load(Ordering::Relaxed)))
    }

    fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

/// How long the level shown takes to come near the music's.
const FOLLOWS: f32 = 0.12;

impl Going {
    /// Moves on to `now`, as fast as the clock or, with the `music` at a
    /// level, as loud as it is: from rest to twice the clock.
    fn forward(&mut self, now: Instant, music: Option<f32>) {
        let passed = self.last.replace(now).map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        let pace = match music {
            Some(level) => {
                self.level += (level - self.level) * (1.0 - (-passed / FOLLOWS).exp());
                self.level * 2.0
            }
            None => {
                self.level = 0.0;
                1.0
            }
        };
        self.seconds += f64::from(passed * pace);
        Moment::put(&self.moment.seconds, self.seconds as f32);
        Moment::put(&self.moment.level, self.level);
    }
}

impl Fx {
    /// How far apart its frames are now; none for each of the screen's.
    fn every(&self, level: u8) -> Option<Duration> {
        let screen = crate::video::screen_period();
        if backcord_iced_kit::widgets::game_mode() {
            Some(backcord_iced_kit::widgets::paced(
                self.frame.unwrap_or(screen),
            ))
        } else if backcord_iced_kit::widgets::sparing() {
            let times = if level >= FEWER_FRAMES { 2 } else { 1 };
            Some(backcord_iced_kit::widgets::spared(
                self.frame.unwrap_or(screen) * times,
            ))
        } else if level >= FEWER_FRAMES {
            Some(self.frame.unwrap_or(screen) * 2)
        } else {
            self.frame
        }
    }

    /// The window is drawn at `now`: the pack moves on to it. When its next
    /// frame is due; none while it stands still.
    fn go(&self, going: &mut Going, now: Instant) -> Option<window::RedrawRequest> {
        let music = self.music.then(backcord_core::music_level::level);
        self.go_with(going, now, music)
    }

    /// [`Fx::go`] by the `music`'s level, none within when nothing plays;
    /// none for a pack that goes by the clock.
    fn go_with(
        &self,
        going: &mut Going,
        now: Instant,
        music: Option<Option<f32>>,
    ) -> Option<window::RedrawRequest> {
        let silent = music == Some(None);
        let detail = |level: u8| if level >= LESS_DETAIL { 0.0 } else { 1.0 };
        Moment::put(&going.moment.detail, detail(going.governor.level));
        if !self.moving || silent || going.governor.level >= STILL {
            LEVEL.store(going.governor.level, Ordering::Relaxed);
            going.pace = Pace::default();
            going.last = None;
            return None;
        }
        let every = self.every(going.governor.level);
        // The window may be on another screen, slower than the main one: no
        // frame a 60 Hz one had it wait for is late.
        let period = crate::video::screen_period().max(Duration::from_micros(16_667));
        if let Some(late) = going.pace.frame(now, every, period) {
            going.governor.frame(late, self.limit);
        }
        LEVEL.store(going.governor.level, Ordering::Relaxed);
        Moment::put(&going.moment.detail, detail(going.governor.level));
        going.forward(now, music.flatten());
        Some(match (every, going.pace.0) {
            (Some(_), Some(due)) => window::RedrawRequest::At(due),
            _ => window::RedrawRequest::NextFrame,
        })
    }

    /// [`Fx::go`] with nothing else of the window drawn, once its frame is
    /// due; whether it moved.
    fn alone(&self, going: &mut Going, now: Instant) -> (Step, bool) {
        if going.governor.level < STILL
            && self.every(going.governor.level).is_some()
            && let Some(due) = going.pace.0
            && now < due
        {
            return (Step::Next(Some(due)), false);
        }
        match self.go(going, now) {
            Some(window::RedrawRequest::At(due)) => (Step::Next(Some(due)), true),
            Some(_) => (Step::Next(Some(now)), true),
            None => (Step::Whole, false),
        }
    }
}

impl shader::Program<Message> for Fx {
    type State = FxState;
    type Primitive = Frame;

    fn update(
        &self,
        state: &mut FxState,
        event: &iced::Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<shader::Action<Message>> {
        let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let request = self.go(&mut state.0.borrow_mut(), *now)?;
        let due = match request {
            window::RedrawRequest::At(due) => due,
            _ => *now,
        };
        // Its next frame alone, where it can be.
        swaps::asks(|| swaps::Name::Background, due).map(|due| match request {
            window::RedrawRequest::At(_) => shader::Action::request_redraw_at(due),
            _ => shader::Action::request_redraw(),
        })
    }

    fn draw(&self, state: &FxState, _cursor: mouse::Cursor, _bounds: Rectangle) -> Frame {
        let (fx, going) = (*self, state.0.clone());
        swaps::drew_shader(swaps::Name::Background, move |now| {
            fx.alone(&mut going.borrow_mut(), now)
        });
        Frame {
            pack: f32::from(self.pack),
            speed: self.speed,
            moment: state.0.borrow().moment.clone(),
            accent: self.accent,
            base: self.base,
        }
    }
}

/// One frame of the pack, as the GPU draws it.
#[derive(Debug)]
pub struct Frame {
    pack: f32,
    speed: f32,
    moment: Arc<Moment>,
    accent: [f32; 4],
    base: [f32; 4],
}

impl Frame {
    /// Its uniforms, as `SHADER`'s `U` reads them: where it's drawn in
    /// the target's pixels, then the time, pack, detail and music's level,
    /// the accent and the ground.
    fn uniforms(&self, bounds: &Rectangle, scale: f32) -> [f32; 16] {
        let [seconds, detail] = self.moment.read();
        [
            bounds.x * scale,
            bounds.y * scale,
            bounds.width * scale,
            bounds.height * scale,
            seconds * self.speed,
            self.pack,
            detail,
            self.moment.level(),
            self.accent[0],
            self.accent[1],
            self.accent[2],
            1.0,
            self.base[0],
            self.base[1],
            self.base[2],
            1.0,
        ]
    }
}

impl shader::Primitive for Frame {
    type Pipeline = Pipeline;

    /// The window's plain ground shows until its shader is compiled.
    fn can_wait(&self) -> bool {
        true
    }

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        _device: &iced::wgpu::Device,
        queue: &iced::wgpu::Queue,
        bounds: &Rectangle,
        viewport: &shader::Viewport,
    ) {
        let uniforms = self.uniforms(bounds, viewport.scale_factor());
        let bytes: Vec<u8> = uniforms
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        if pipeline.shows != bytes {
            queue.write_buffer(&pipeline.uniforms, 0, &bytes);
            pipeline.shows = bytes;
            pipeline.turn += 1;
        }
    }

    /// The same picture until it moves on: with fewer frames asked for than
    /// the screen's, what else moves between two has only its own place drawn.
    fn drawn(&self, pipeline: &Pipeline) -> Option<u64> {
        Some(pipeline.turn)
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut iced::wgpu::RenderPass<'_>) -> bool {
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &pipeline.bind, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

/// The packs' shader, made once.
pub struct Pipeline {
    pipeline: iced::wgpu::RenderPipeline,
    uniforms: iced::wgpu::Buffer,
    bind: iced::wgpu::BindGroup,
    /// What `uniforms` holds, all that its picture is made from, and how
    /// many times that became something else.
    shows: Vec<u8>,
    turn: u64,
}

impl shader::Pipeline for Pipeline {
    fn new(
        device: &iced::wgpu::Device,
        _queue: &iced::wgpu::Queue,
        format: iced::wgpu::TextureFormat,
    ) -> Self {
        use iced::wgpu;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mr3 background"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mr3 background uniforms"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mr3 background layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(64),
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mr3 background bind group"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mr3 background pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mr3 background pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        Self {
            pipeline,
            uniforms,
            bind,
            shows: Vec::new(),
            turn: 0,
        }
    }
}

/// The five packs in one fragment shader, over a triangle that covers the
/// area. Each mixes the theme's accent into its ground; less detail takes
/// fewer noise layers and stars.
const SHADER: &str = r#"
struct U {
    area: vec4<f32>,
    misc: vec4<f32>,
    accent: vec4<f32>,
    base: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2<f32>(1.0, 0.0));
    let c = hash(i + vec2<f32>(0.0, 1.0));
    let d = hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

fn fbm(p: vec2<f32>, octaves: i32) -> f32 {
    var value = 0.0;
    var amplitude = 0.5;
    var q = p;
    for (var k = 0; k < octaves; k = k + 1) {
        value = value + amplitude * noise(q);
        q = q * 2.03 + vec2<f32>(1.7, 9.2);
        amplitude = amplitude * 0.5;
    }
    return value;
}

fn hue(h: f32) -> vec3<f32> {
    let k = vec3<f32>(0.0, 2.0 / 3.0, 1.0 / 3.0);
    return clamp(abs(fract(vec3<f32>(h) + k) * 6.0 - 3.0) - 1.0, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn silk(uv: vec2<f32>, t: f32, octaves: i32) -> vec3<f32> {
    let warp = fbm(uv * 1.6 + vec2<f32>(t * 0.05, -t * 0.03), octaves);
    let wave = sin(uv.x * 3.0 + uv.y * 1.5 + t * 0.35 + warp * 4.0);
    let sheen = pow(0.5 + 0.5 * wave, 3.0);
    let deep = u.base.rgb * 0.55;
    return mix(deep, u.accent.rgb, 0.25 + 0.45 * (0.5 + 0.5 * wave)) + vec3<f32>(sheen * 0.18);
}

fn aurora(uv: vec2<f32>, t: f32, octaves: i32) -> vec3<f32> {
    var sky = mix(vec3<f32>(0.01, 0.02, 0.06), u.base.rgb * 0.5, 0.5);
    for (var band = 0; band < 3; band = band + 1) {
        let b = f32(band);
        let centre = 0.25 + 0.12 * b
            + 0.08 * sin(uv.x * (1.5 + b) + t * (0.15 + 0.05 * b))
            + 0.08 * fbm(vec2<f32>(uv.x * 2.0 + b * 3.0, t * 0.08), octaves);
        let glow = exp(-pow((uv.y - centre) * (7.0 + 2.0 * b), 2.0));
        let ripple = 0.6 + 0.4 * noise(vec2<f32>(uv.x * 14.0, t * 0.6 + b));
        let colour = mix(vec3<f32>(0.1, 0.95, 0.6), mix(vec3<f32>(0.5, 0.3, 1.0), u.accent.rgb, 0.4), b / 2.0);
        sky = sky + colour * glow * ripple * 0.55;
    }
    return sky;
}

fn bokeh(uv: vec2<f32>, t: f32, res: vec2<f32>, detail: f32) -> vec3<f32> {
    var colour = u.base.rgb * 0.6;
    let count = select(10, 22, detail > 0.5);
    let aspect = res.x / max(res.y, 1.0);
    for (var n = 0; n < count; n = n + 1) {
        let s = f32(n);
        let r = 0.04 + 0.1 * hash(vec2<f32>(s, 1.0));
        let x = fract(hash(vec2<f32>(s, 2.0)) + t * 0.01 * (0.5 + hash(vec2<f32>(s, 3.0)))) * (aspect + 0.4) - 0.2;
        let y = fract(hash(vec2<f32>(s, 4.0)) - t * 0.008 * (0.5 + hash(vec2<f32>(s, 5.0)))) * 1.4 - 0.2;
        let d = length(uv - vec2<f32>(x, y));
        let disc = smoothstep(r, r * 0.8, d) * (0.6 + 0.4 * smoothstep(r * 0.6, r, d));
        let tint = mix(u.accent.rgb, hue(hash(vec2<f32>(s, 6.0))), 0.45);
        colour = colour + tint * disc * 0.22;
    }
    return colour;
}

fn plasma(uv: vec2<f32>, t: f32) -> vec3<f32> {
    let p = uv * 3.0;
    var v = sin(p.x + t * 0.6);
    v = v + sin((p.y + t * 0.4) * 0.8);
    v = v + sin((p.x + p.y + t * 0.5) * 0.7);
    let c = p + vec2<f32>(sin(t * 0.33) * 1.5, cos(t * 0.27) * 1.5);
    v = v + sin(sqrt(c.x * c.x + c.y * c.y + 1.0) + t);
    let rainbow = hue(v * 0.12 + t * 0.02);
    return mix(u.base.rgb * 0.5, mix(rainbow, u.accent.rgb, 0.35), 0.75);
}

fn starfield(uv: vec2<f32>, t: f32, detail: f32) -> vec3<f32> {
    var colour = mix(vec3<f32>(0.0, 0.0, 0.02), u.base.rgb * 0.4, 0.5);
    let layers = select(2, 4, detail > 0.5);
    for (var layer = 0; layer < layers; layer = layer + 1) {
        let depth = f32(layer) + 1.0;
        let scale = 12.0 * depth;
        let p = (uv + vec2<f32>(t * 0.02 / depth, t * 0.005)) * scale;
        let cell = floor(p);
        let inside = fract(p) - 0.5;
        let h = hash(cell + vec2<f32>(depth * 17.0, 3.0));
        if (h > 0.82) {
            let offset = vec2<f32>(hash(cell + 1.3), hash(cell + 7.1)) - 0.5;
            let d = length(inside - offset * 0.6);
            let twinkle = 0.6 + 0.4 * sin(t * (1.0 + h * 4.0) + h * 40.0);
            let star = smoothstep(0.09 / depth + 0.02, 0.0, d) * twinkle;
            colour = colour + mix(vec3<f32>(1.0), u.accent.rgb, 0.3 * h) * star / depth;
        }
    }
    return colour;
}

@fragment
fn fs(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let res = max(u.area.zw, vec2<f32>(1.0));
    // Music brings it nearer and brighter, as loud as it is.
    let level = clamp(u.misc.w, 0.0, 1.0);
    let centre = vec2<f32>(res.x / res.y, 1.0) * 0.5;
    let uv = mix((position.xy - u.area.xy) / res.y, centre, 0.05 * level);
    let t = u.misc.x;
    let pack = i32(u.misc.y + 0.5);
    let detail = u.misc.z;
    let octaves = select(2, 5, detail > 0.5);
    var colour = u.base.rgb;
    switch pack {
        case 0: { colour = silk(uv, t, octaves); }
        case 1: { colour = aurora(vec2<f32>(uv.x, 1.0 - uv.y), t, octaves); }
        case 2: { colour = bokeh(uv, t, res, detail); }
        case 3: { colour = plasma(uv, t); }
        default: { colour = starfield(uv, t, detail); }
    }
    colour = colour * (1.0 + 0.3 * level);
    return vec4<f32>(clamp(colour, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

// The CPU's.

/// One round spot of the software picture: its centre and radius as parts
/// of the area's height, and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: Point,
    pub radius: f32,
    pub colour: Color,
}

fn hash(n: f32, salt: f32) -> f32 {
    ((n * 12.9898 + salt * 78.233).sin() * 43_758.547)
        .fract()
        .abs()
}

/// The software picture's spots for `pack`, `seconds` in, over an area
/// `size`: a handful of big soft blobs, bokeh's discs or the stars.
pub fn spots(pack: Pack, seconds: f32, size: Size, base: Color, accent: Color) -> Vec<Spot> {
    let mix = |a: Color, b: Color, by: f32| {
        Color::from_rgba(
            a.r + (b.r - a.r) * by,
            a.g + (b.g - a.g) * by,
            a.b + (b.b - a.b) * by,
            1.0,
        )
    };
    let aspect = size.width / size.height.max(1.0);
    let wander = |n: f32, speed: f32| {
        Point::new(
            ((hash(n, 1.0) + seconds * speed * (0.3 + hash(n, 2.0))) % 1.0) * aspect,
            (hash(n, 3.0) + (seconds * speed * 0.7 + n).sin() * 0.05).rem_euclid(1.0),
        )
    };
    match pack {
        Pack::Starfield => (0..70)
            .map(|n| {
                let n = n as f32;
                let twinkle = 0.5 + 0.5 * (seconds * (0.5 + hash(n, 4.0)) + n).sin();
                Spot {
                    at: wander(n, 0.004),
                    radius: 0.002 + 0.003 * hash(n, 5.0),
                    colour: Color {
                        a: 0.4 + 0.6 * twinkle,
                        ..mix(Color::WHITE, accent, 0.3 * hash(n, 6.0))
                    },
                }
            })
            .collect(),
        Pack::Bokeh => (0..14)
            .map(|n| {
                let n = n as f32;
                Spot {
                    at: wander(n, 0.01),
                    radius: 0.04 + 0.08 * hash(n, 7.0),
                    colour: Color {
                        a: 0.18,
                        ..mix(accent, Color::WHITE, 0.3 * hash(n, 8.0))
                    },
                }
            })
            .collect(),
        Pack::Silk | Pack::Aurora | Pack::Plasma => (0..6)
            .map(|n| {
                let n = n as f32;
                let tint = match pack {
                    Pack::Aurora => mix(Color::from_rgb(0.1, 0.9, 0.6), accent, n / 6.0),
                    Pack::Plasma => mix(accent, Color::from_rgb(1.0, 0.4, 0.8), hash(n, 9.0)),
                    _ => mix(base, accent, 0.5 + 0.1 * n),
                };
                Spot {
                    at: wander(n, 0.006),
                    radius: 0.25 + 0.15 * hash(n, 10.0),
                    colour: Color { a: 0.12, ..tint },
                }
            })
            .collect(),
    }
}

/// The software picture: the ground, darkened toward the bottom, and the
/// spots; moving once a second when slow.
struct Still {
    pack: Pack,
    speed: f32,
    slow: bool,
    /// It moves only while music plays.
    music: bool,
    base: Color,
    accent: Color,
}

struct StillState {
    /// When it last moved; none at rest.
    last: Option<Instant>,
    seconds: f32,
}

impl Widget<Message, IcedTheme, Renderer> for Still {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<StillState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(StillState {
            last: None,
            seconds: 0.0,
        })
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if !self.slow {
            return;
        }
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            let state = tree.state.downcast_mut::<StillState>();
            if self.music && backcord_core::music_level::level().is_none() {
                state.last = None;
                return;
            }
            let last = state.last.replace(*now).unwrap_or(*now);
            state.seconds += now.saturating_duration_since(last).as_secs_f32();
            shell.request_redraw_at(*now + Duration::from_secs(1));
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &IcedTheme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let seconds = tree.state.downcast_ref::<StillState>().seconds * self.speed;
        let deep = Color::from_rgb(self.base.r * 0.5, self.base.g * 0.5, self.base.b * 0.5);
        let ground = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
            .add_stop(0.0, self.base)
            .add_stop(1.0, deep);
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                ..Default::default()
            },
            iced::Background::Gradient(ground.into()),
        );
        let unit = bounds.height;
        for spot in spots(self.pack, seconds, bounds.size(), self.base, self.accent) {
            let radius = spot.radius * unit;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(
                            bounds.x + spot.at.x * unit - radius,
                            bounds.y + spot.at.y * unit - radius,
                        ),
                        Size::new(radius * 2.0, radius * 2.0),
                    ),
                    border: iced::Border::default().rounded(radius),
                    ..Default::default()
                },
                spot.colour,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dialog says it isn't drawn while another backdrop or none is,
    /// whatever level it last drew at.
    #[test]
    fn the_dialog_says_when_it_isnt_drawn() {
        assert_eq!(said(false, FULL), "Not drawn now.");
        assert_eq!(said(true, FULL), "Drawn by the GPU, in full.");
        assert_eq!(said(true, u8::MAX), "Not drawn now.");
    }

    #[test]
    fn late_frames_step_it_down_to_still_and_kept_ones_up() {
        let limit = Duration::from_millis(8);
        let mut governor = Governor::default();
        for _ in 0..LATE_RUN - 1 {
            assert_eq!(governor.frame(Duration::from_millis(20), limit), FULL);
        }
        assert_eq!(
            governor.frame(Duration::from_millis(20), limit),
            LESS_DETAIL
        );
        for _ in 0..KEPT_RUN {
            governor.frame(Duration::from_millis(1), limit);
        }
        assert_eq!(governor.level, FULL, "back up after a long run in time");
        for _ in 0..LATE_RUN * 3 {
            governor.frame(Duration::from_millis(50), limit);
        }
        assert_eq!(governor.level, STILL);
        for _ in 0..KEPT_RUN * 2 {
            governor.frame(Duration::ZERO, limit);
        }
        assert_eq!(governor.level, STILL, "still stays still");
    }

    /// At 30 a second on a 60 Hz screen, other things drawing every frame:
    /// each is due a thirtieth after the last, none counts as late, and one
    /// held up moves none after it.
    #[test]
    fn frames_set_apart_keep_their_beat() {
        let start = Instant::now();
        let screen = Duration::from_micros(16_667);
        let every = Duration::from_micros(33_333);
        let mut pace = Pace::default();
        assert_eq!(pace.frame(start, Some(every), screen), None);
        let mut frames = 0;
        for n in 1..=120 {
            if let Some(late) = pace.frame(start + screen * n, Some(every), screen) {
                assert_eq!(late, Duration::ZERO, "the screen's frame {n}");
                frames += 1;
            }
        }
        assert!((59..=60).contains(&frames), "{frames} in two seconds");
        let due = pace.0.expect("the next");
        let late = pace.frame(due + Duration::from_millis(30), Some(every), screen);
        assert_eq!(late, Some(Duration::from_millis(30) - screen));
        assert_eq!(pace.0, Some(due + every), "still on the beat");
    }

    /// Moved on with nothing else of the window drawn, it keeps its pace:
    /// not before its frame is due, whatever else is presented; then the
    /// shader reads the new time from the frame it drew. Standing still, only
    /// a whole redraw says so.
    #[test]
    fn it_moves_on_alone_at_its_own_pace() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut fx = Fx {
            pack: 0,
            speed: 2.0,
            frame: Some(ms(40)),
            limit: ms(8),
            accent: [0.0; 4],
            base: [0.0; 4],
            moving: true,
            music: false,
        };
        let mut going = Going::default();
        let shown = going.moment.clone();
        let next = |at| Step::Next(Some(start + ms(at)));
        assert!(fx.go(&mut going, start).is_some());
        assert_eq!(fx.alone(&mut going, start + ms(20)), (next(40), false));
        assert_eq!(shown.read(), [0.0, 1.0]);
        assert_eq!(fx.alone(&mut going, start + ms(40)), (next(80), true));
        assert!((shown.read()[0] - 0.04).abs() < 1e-4, "{:?}", shown.read());
        // With each of the screen's, at once again.
        fx.frame = None;
        assert_eq!(fx.alone(&mut going, start + ms(50)), (next(50), true));
        going.governor.level = STILL;
        let (step, moved) = fx.alone(&mut going, start + ms(60));
        assert!(step == Step::Whole && !moved);
    }

    /// Follow the music: silent it asks for no frame, and it goes on from
    /// where it stood, faster and brighter the louder it is.
    #[test]
    fn a_pack_that_follows_the_music_rests_in_silence() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let fx = Fx {
            pack: 0,
            speed: 1.0,
            frame: None,
            limit: ms(8),
            accent: [0.0; 4],
            base: [0.0; 4],
            moving: true,
            music: true,
        };
        let mut going = Going::default();
        let shown = going.moment.clone();
        assert!(fx.go_with(&mut going, start, Some(None)).is_none());
        assert_eq!((shown.read()[0], shown.level()), (0.0, 0.0));
        // Ten seconds later a song begins: no jump.
        let song = start + ms(10_000);
        let mut far = Vec::new();
        for level in [0.4, 1.0] {
            let before = shown.read()[0];
            for n in 0..60 {
                let now = song + ms(16 * n) + ms(if level == 1.0 { 960 } else { 0 });
                assert!(fx.go_with(&mut going, now, Some(Some(level))).is_some());
            }
            assert!((shown.level() - level).abs() < 0.01, "{}", shown.level());
            far.push(shown.read()[0] - before);
        }
        assert!(far[0] > 0.3 && far[0] < 1.0, "{far:?}");
        assert!(far[1] > far[0] * 1.8 && far[1] < 2.0, "{far:?}");
        // It ends: the frame stays, and none is asked for.
        let stood = shown.read()[0];
        let after = start + ms(20_000);
        assert!(fx.go_with(&mut going, after, Some(None)).is_none());
        assert_eq!(shown.read()[0], stood);
    }

    #[test]
    fn with_none_set_every_frame_of_the_screen_is_the_packs() {
        let start = Instant::now();
        let screen = Duration::from_micros(6_944);
        let mut pace = Pace::default();
        assert_eq!(pace.frame(start, None, screen), None);
        for n in 1..10 {
            let late = pace.frame(start + screen * n, None, screen);
            assert_eq!(late, Some(Duration::ZERO));
        }
        // Two of the screen's frames missed count as late.
        assert_eq!(
            pace.frame(start + screen * 12, None, screen),
            Some(screen * 2)
        );
    }

    /// Redrawn once a second while it can't be seen, it isn't late, or it
    /// would come back with less detail, or still.
    #[test]
    fn a_background_that_rested_unseen_is_not_late() {
        let start = Instant::now();
        let screen = Duration::from_micros(6_944);
        for every in [None, Some(Duration::from_micros(33_333))] {
            let mut pace = Pace::default();
            for second in 0..20 {
                let now = start + backcord_iced_kit::widgets::unseen::UNSEEN * second;
                assert_eq!(pace.frame(now, every, screen), None);
            }
        }
    }

    #[test]
    fn a_late_frame_now_and_then_is_forgiven() {
        let limit = Duration::from_millis(8);
        let mut governor = Governor::default();
        for n in 0..500 {
            let late = if n % 3 == 0 { 30 } else { 2 };
            governor.frame(Duration::from_millis(late), limit);
        }
        assert_eq!(governor.level, FULL);
    }

    #[test]
    fn the_software_picture_stays_in_the_area_and_moves() {
        let size = Size::new(1600.0, 900.0);
        let (base, accent) = (Color::BLACK, Color::from_rgb(0.9, 0.1, 0.1));
        for pack in Pack::ALL {
            let now = spots(pack, 12.0, size, base, accent);
            assert!(!now.is_empty());
            for spot in &now {
                assert!(spot.at.x >= 0.0 && spot.at.x <= size.width / size.height + 0.01);
                assert!((0.0..=1.0).contains(&spot.at.y));
                assert!(spot.radius > 0.0 && spot.radius < 0.5);
            }
            let later = spots(pack, 40.0, size, base, accent);
            assert_ne!(now, later, "{pack:?} moves");
        }
    }

    #[test]
    fn uniforms_put_the_area_in_pixels() {
        let frame = Frame {
            pack: 2.0,
            speed: 2.0,
            moment: Arc::new(Moment {
                seconds: AtomicU32::new(1.75_f32.to_bits()),
                detail: AtomicU32::new(1.0_f32.to_bits()),
                level: AtomicU32::default(),
            }),
            accent: [1.0, 0.0, 0.0, 1.0],
            base: [0.0, 0.0, 0.0, 1.0],
        };
        let uniforms = frame.uniforms(&Rectangle::new(Point::ORIGIN, Size::new(800.0, 600.0)), 1.5);
        assert_eq!(&uniforms[..7], &[0.0, 0.0, 1200.0, 900.0, 3.5, 2.0, 1.0]);
        assert_eq!(std::mem::size_of_val(&uniforms), 64);
    }

    /// The window leaves the pack as it is while this says it's the same
    /// picture: until it moves on, or is drawn in another place.
    #[test]
    fn a_pack_drawn_again_at_the_same_moment_is_the_same_picture() {
        use iced::wgpu;
        use shader::{Pipeline as _, Primitive as _};

        fn now<T>(future: impl Future<Output = T>) -> Option<T> {
            let mut context = std::task::Context::from_waker(std::task::Waker::noop());
            match std::pin::pin!(future).poll(&mut context) {
                std::task::Poll::Ready(value) => Some(value),
                std::task::Poll::Pending => None,
            }
        }
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env().unwrap_or_default(),
            ..Default::default()
        });
        let adapter = now(instance.request_adapter(&wgpu::RequestAdapterOptions::default()));
        let Some(Ok(adapter)) = adapter else {
            return;
        };
        let made = now(adapter.request_device(&wgpu::DeviceDescriptor::default()));
        let Some(Ok((device, queue))) = made else {
            return;
        };

        let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let moment = Arc::new(Moment::default());
        let frame = Frame {
            pack: 0.0,
            speed: 1.0,
            moment: moment.clone(),
            accent: [1.0, 0.0, 0.0, 1.0],
            base: [0.0, 0.0, 0.0, 1.0],
        };
        let viewport = shader::Viewport::with_physical_size(Size::new(800, 600), 1.0);
        let mut drawn = |width: f32| {
            let bounds = Rectangle::new(Point::ORIGIN, Size::new(width, 600.0));
            frame.prepare(&mut pipeline, &device, &queue, &bounds, &viewport);
            frame.drawn(&pipeline).expect("it always says")
        };
        let mut last = drawn(800.0);
        assert_eq!(drawn(800.0), last, "nothing moved");
        for (what, value) in [
            (&moment.seconds, 0.5),
            (&moment.detail, 1.0),
            (&moment.level, 0.25),
        ] {
            Moment::put(what, value);
            let now = drawn(800.0);
            assert_ne!(now, last);
            assert_eq!(drawn(800.0), now);
            last = now;
        }
        assert_ne!(drawn(700.0), last, "another box");
    }

    #[test]
    fn the_shader_parses() {
        let module = naga::front::wgsl::parse_str(SHADER).expect("valid WGSL");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        );
        validator.validate(&module).expect("it validates");
    }
}
