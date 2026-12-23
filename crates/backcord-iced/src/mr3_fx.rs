//! Animated Background (`settings/pages/mr3_plugins.rs`): a shader pack
//! drawn by the GPU under the whole window, the window's grounds letting it
//! through. A frame that comes later than the time limit allows counts
//! against the pack: after a run of them it drops its detail, then half
//! its frames, and at the end stands still. With software rendering (the
//! CPU draws the window, where iced's shader widget draws nothing) a still
//! picture of the pack is drawn with plain shapes instead, or one that
//! moves once a second.

use std::{
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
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
    settings::mr3_plugins::{self as plugins, Mr3},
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
    plugins::is_on(prefs, Mr3::Background)
        && !crate::chatwin::is_child()
        && !crate::colour_theme::on(prefs)
}

/// How much of it shows through the grounds, from 0 to 1.
pub fn show(prefs: &Prefs) -> f32 {
    number(prefs, plugins::FX_SHOW, 40, 0, 95) as f32 / 100.0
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
    let moving = crate::pictures::plays(app);
    let speed = number(prefs, plugins::FX_SPEED, 100, 0, 400) as f32 / 100.0;
    let pack = pack(prefs);
    if backcord_iced_kit::renderer::gpu() {
        let fps = number(prefs, plugins::FX_FPS, 30, 1, 120);
        let limit = number(prefs, plugins::FX_BUDGET, 8, 1, 100);
        return Some(
            shader::Shader::new(Fx {
                pack: pack.index(),
                speed,
                frame: Duration::from_secs(1) / fps,
                limit: Duration::from_millis(u64::from(limit)),
                accent: colour(accent),
                base: colour(base),
                moving,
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
        base,
        accent,
    }))
}

// The GPU's.

/// The shader program: the pack, how fast, its frame and time limit.
struct Fx {
    pack: u8,
    speed: f32,
    frame: Duration,
    limit: Duration,
    accent: [f32; 4],
    base: [f32; 4],
    moving: bool,
}

#[derive(Default)]
struct FxState {
    start: Option<Instant>,
    due: Option<Instant>,
    seconds: f32,
    governor: Governor,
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
        let start = *state.start.get_or_insert(*now);
        if let Some(due) = state.due.take() {
            state
                .governor
                .frame(now.saturating_duration_since(due), self.limit);
        }
        let level = state.governor.level;
        LEVEL.store(level, Ordering::Relaxed);
        if !self.moving || level >= STILL {
            return None;
        }
        state.seconds = now.saturating_duration_since(start).as_secs_f32();
        let frame = if level >= FEWER_FRAMES {
            self.frame * 2
        } else {
            self.frame
        };
        let due = *now + backcord_iced_kit::widgets::paced(frame);
        state.due = Some(due);
        Some(shader::Action::request_redraw_at(due))
    }

    fn draw(&self, state: &FxState, _cursor: mouse::Cursor, _bounds: Rectangle) -> Frame {
        Frame {
            pack: f32::from(self.pack),
            seconds: state.seconds * self.speed,
            detail: if state.governor.level >= LESS_DETAIL {
                0.0
            } else {
                1.0
            },
            accent: self.accent,
            base: self.base,
        }
    }
}

/// One frame of the pack, as the GPU draws it.
#[derive(Debug)]
pub struct Frame {
    pack: f32,
    seconds: f32,
    detail: f32,
    accent: [f32; 4],
    base: [f32; 4],
}

impl Frame {
    /// Its uniforms, as `SHADER`'s `U` reads them: where it's drawn in
    /// the target's pixels, then the time, pack and detail, the accent and
    /// the ground.
    fn uniforms(&self, bounds: &Rectangle, scale: f32) -> [f32; 16] {
        [
            bounds.x * scale,
            bounds.y * scale,
            bounds.width * scale,
            bounds.height * scale,
            self.seconds,
            self.pack,
            self.detail,
            0.0,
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
        queue.write_buffer(&pipeline.uniforms, 0, &bytes);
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
    let uv = (position.xy - u.area.xy) / res.y;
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
    base: Color,
    accent: Color,
}

struct StillState {
    start: Instant,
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
            start: Instant::now(),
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
            state.seconds = now.saturating_duration_since(state.start).as_secs_f32();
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
            seconds: 3.5,
            detail: 1.0,
            accent: [1.0, 0.0, 0.0, 1.0],
            base: [0.0, 0.0, 0.0, 1.0],
        };
        let uniforms = frame.uniforms(&Rectangle::new(Point::ORIGIN, Size::new(800.0, 600.0)), 1.5);
        assert_eq!(&uniforms[..7], &[0.0, 0.0, 1200.0, 900.0, 3.5, 2.0, 1.0]);
        assert_eq!(std::mem::size_of_val(&uniforms), 64);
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
