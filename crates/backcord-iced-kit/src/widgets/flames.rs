//! Pixel-art flames round a button, as Themes' Flaming buttons draws the
//! call's dock and the account's buttons: a dark, cracked and worn ground
//! (thin branching cracks with embers glowing in them, a chipped rim, a
//! few stains, each button's own, drawn once), and round it a "Doom fire":
//! a small grid of heat a cell per 2 px round the button, the fire born on
//! the button's rim and rising, each cell taking the heat of the one under
//! it (or a neighbour of it, as the wind takes it) less a random cooling,
//! drawn in a red, orange and yellow ramp as one picture scaled up with
//! nearest-neighbour sampling, so its pixels stay big and crisp; sparks
//! break off the top and drift up. Each button burns from its own seed.
//! Hotter and taller under the pointer; golden for a button that's on,
//! crimson for one whose device is off or that stops what's live.
//!
//! The fire takes a step for each sixtieth of a second, and is drawn with
//! every frame of the screen, as far between its last two steps as the
//! frame's time is, so it burns as evenly at 60 as at 240 Hz; with no
//! message and no rebuild of the view, and only while it shows. With the
//! GPU the fire is a part of the window painted again alone ([`parts`]), no
//! widget updated or drawn for it; on the CPU iced draws the window's whole
//! widget tree on each redraw, and repaints only what changed. While it doesn't move it holds its last frame (a fire
//! warmed up from its seed, at first) and asks for none.

use std::{cell::RefCell, rc::Rc, sync::OnceLock, time::Instant};

use iced::{
    Color, Element, Point, Radians, Rectangle, Size,
    advanced::{
        Shell,
        image::{self as raster, Handle},
        renderer,
    },
};

use iced_wgpu::swap::Shape;

use super::{
    At, Hooks, Inner, Renderer, Wrap, each_part_frame,
    motion::draw_time,
    part_frame,
    parts::{self, Painted},
};

/// The most sparks a fire has in the air.
const SPARKS: usize = 8;
/// The fire's steps a second.
const STEPS_PER_SECOND: f32 = 60.0;
/// The side of one cell of fire, wear, or a spark.
const CELL: f32 = 2.0;
/// The most the fire reaches past the button at rest: its neighbours keep
/// at least this much room. Under the pointer it reaches half as far
/// again.
pub const REACH: f32 = 10.0;
/// The cells round the button the fire may fill.
const MARGIN: i32 = 8;
/// The cells round the button its wear's glow may fill.
const WEAR_MARGIN: i32 = 2;

/// What a button is, which the fire's colours say.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Tone {
    /// At rest: red, orange and yellow.
    #[default]
    Rest,
    /// What it starts is on: golden.
    On,
    /// Its device is off, or it stops what's live: crimson.
    Danger,
}

/// A button's fire: its colours, its corners, whether it moves, whether
/// the button can be pressed (dimmer when not) and the key its fire,
/// cracks and wear come from, the same wherever the button is.
#[derive(Clone, Copy, Debug)]
pub struct Flame {
    pub tone: Tone,
    pub moving: bool,
    pub radius: f32,
    pub enabled: bool,
    pub seed: u32,
}

impl Flame {
    pub fn new(tone: Tone, moving: bool) -> Self {
        Self {
            tone,
            moving,
            radius: 8.0,
            enabled: true,
            seed: 0,
        }
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Its own fire, cracks and wear, by a key of the button's.
    pub fn seed(mut self, key: u32) -> Self {
        self.seed = key;
        self
    }
}

use crate::style::hex as rgb;

/// The fire's colours, coolest first, as the reference's: embers, red,
/// orange, gold, yellow.
const RAMP: [(f32, u32); 6] = [
    (0.12, 0x5a0c06),
    (0.25, 0x9a1a0c),
    (0.42, 0xe8361c),
    (0.6, 0xff8a1e),
    (0.78, 0xffc23a),
    (0.92, 0xffe45c),
];

/// A tone's colours: the rim, the embers in the cracks and the glow, then
/// the ground inside, plain and lit.
struct Palette {
    rim: [Color; 3],
    ember: Color,
    glow: Color,
    ground: Color,
    lit_ground: Color,
}

fn palette(tone: Tone) -> Palette {
    match tone {
        Tone::Rest => Palette {
            rim: [rgb(0x9a1a0c), rgb(0xff8a1e), rgb(0xffe45c)],
            ember: rgb(0xb8260e),
            glow: rgb(0xc8240e),
            ground: rgb(0x1c0f0e),
            lit_ground: rgb(0x2a1512),
        },
        Tone::On => Palette {
            rim: [rgb(0xa8600c), rgb(0xffd23a), rgb(0xfff6c4)],
            ember: rgb(0xc8700e),
            glow: rgb(0xe07010),
            ground: rgb(0x3a2410),
            lit_ground: rgb(0x4a2e14),
        },
        Tone::Danger => Palette {
            rim: [rgb(0x8a0a14), rgb(0xff3b30), rgb(0xff8a6e)],
            ember: rgb(0xd0181c),
            glow: rgb(0xc0101a),
            ground: rgb(0x4a0e12),
            lit_ground: rgb(0x5c1216),
        },
    }
}

/// The ink of a flaming button's icon: light on the dark ground, white
/// while on, `danger` (the theme's) lightened while its device is off.
pub fn ink(tone: Tone, danger: Color) -> Color {
    match tone {
        Tone::Rest => rgb(0xeee4e2),
        Tone::On => Color::WHITE,
        Tone::Danger => crate::theme::mix(danger, Color::WHITE, 0.85),
    }
}

/// The ground inside a flaming button of `tone`, lit under the pointer.
pub fn ground(tone: Tone, lit: bool) -> Color {
    let palette = palette(tone);
    if lit {
        palette.lit_ground
    } else {
        palette.ground
    }
}

/// A colour as the renderers take a picture's pixels: premultiplied BGRA.
fn native(colour: Color) -> [u8; 4] {
    let a = colour.a.clamp(0.0, 1.0);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * a * 255.0).round() as u8;
    [
        byte(colour.b),
        byte(colour.g),
        byte(colour.r),
        (a * 255.0).round() as u8,
    ]
}

/// A fire's colour in a tone: golden, by more green from its red;
/// crimson, by less.
fn tinted(tone: Tone, colour: Color) -> Color {
    let Color { r, g, b, a } = colour;
    let (r, g, b) = match tone {
        Tone::Rest => (r, g, b),
        Tone::On => (r, (g * 0.5 + r * 0.6).min(1.0), b * 0.6 + 0.08),
        Tone::Danger => (r, g * 0.35, b * 0.6 + g * 0.15),
    };
    Color { r, g, b, a }
}

/// The colour of a cell this hot, if it shows.
fn fire_colour(heat: f32) -> Option<Color> {
    let (_, hex) = RAMP.iter().rev().find(|(from, _)| heat >= *from)?;
    // The coolest embers half see-through, as a glow.
    let alpha = if heat < RAMP[1].0 { 0.6 } else { 1.0 };
    Some(rgb(*hex).scale_alpha(alpha))
}

/// `child`, a button with no ground of its own, in its fire.
pub fn flames<'a, M: 'a>(child: impl Into<Element<'a, M>>, flame: Flame) -> Element<'a, M> {
    Wrap::new(child, Flames { flame }).into()
}

struct Flames {
    flame: Flame,
}

/// What a picture of a button's wear was made for.
#[derive(Clone, Copy, PartialEq, Debug)]
struct WearKey {
    seed: u32,
    columns: i32,
    rows: i32,
    tone: Tone,
    enabled: bool,
    radius: f32,
}

/// A button's wear, kept while it's drawn the same, and its fire, which is
/// painted between the window's whole frames too.
#[derive(Default)]
struct Kept {
    wear: RefCell<Option<(WearKey, Option<Handle>)>>,
    blaze: Rc<RefCell<Option<Blaze>>>,
    key: parts::Key,
    /// Whether the pointer is on it, as last drawn.
    lit: bool,
}

/// What a cell of the fire's grid is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// Inside the button: never burns.
    Inside,
    /// On its rim: where the fire is born, unless chipped.
    Rim,
    Chip,
    /// Round it: where the fire rises.
    Out,
}

/// A spark drifting up off the fire.
#[derive(Clone, Copy)]
struct Spark {
    x: f32,
    y: f32,
    /// Where it was a step before.
    from: Point,
    speed: f32,
    age: f32,
    life: f32,
}

/// One button's fire: its heat a cell, what each cell is, the sparks
/// flying, its dice and its clock.
struct Blaze {
    width: i32,
    height: i32,
    columns: i32,
    rows: i32,
    radius: f32,
    seed: u32,
    spots: Vec<Spot>,
    heat: Vec<f32>,
    /// The heat a step before, which the next step is written over.
    before: Vec<f32>,
    sparks: Vec<Spark>,
    roll: u32,
    /// Its steps so far, which its tongues sway by.
    steps: u32,
    /// The time of its last step.
    at: f32,
    /// How far on it's drawn from the step before to the last one, 0 to 1.
    part: f32,
    /// Its picture as last made, and of what: drawn again as it is until
    /// the fire has moved on, so a still fire uploads nothing more, and a
    /// moving one a small picture (a pixel a cell) for each frame shown.
    picture: Option<(PictureKey, Option<Handle>)>,
}

/// What a fire's picture shows: its steps, how far on from the one before
/// it is in [`PARTS`], its tone and its alpha's bits.
type PictureKey = (u32, u32, Tone, u32);

/// The parts of a step (at [`STEPS_PER_SECOND`]) its pictures tell apart:
/// one for each frame up to 240 Hz.
const PARTS: f32 = 4.0;

/// When the fire's clock started: every button's time counts from it.
fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// The fire's time `now`, in seconds, kept short so it stays precise.
fn seconds_at(now: Instant) -> f32 {
    (now.saturating_duration_since(epoch()).as_secs_f64() % 3600.0) as f32
}

impl Flames {
    /// Whether the pointer has it burn taller.
    fn lit(&self, at: At) -> bool {
        self.flame.enabled && at.cursor.is_over(at.bounds)
    }
}

impl<M> Hooks<M> for Flames {
    type State = Kept;

    fn update(
        &mut self,
        kept: &mut Kept,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if self.flame.moving && at.viewport.intersects(&at.bounds.expand(2.0 * REACH)) {
            each_part_frame(&kept.key, shell, event);
        }
        super::told_lit(&mut kept.lit, self.lit(at), event, shell);
        child.update(shell);
    }

    fn draw(
        &self,
        kept: &Kept,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let flame = self.flame;
        let lit = self.lit(at);
        let time = flame.moving.then(|| seconds_at(draw_time()));
        let fire = Fire::new(at.bounds, flame, lit);
        fire.ground(renderer);
        fire.wear(renderer, kept);
        child(renderer);
        let shapes = burning(&fire, &kept.blaze, time);
        parts::draw(&kept.key, renderer, shapes, || {
            let blaze = kept.blaze.clone();
            Rc::new(move |now| {
                let (time, due) = part_frame(now);
                Painted {
                    shapes: burning(&fire, &blaze, Some(seconds_at(time))),
                    due: Some(due),
                }
            })
        });
    }
}

/// What `fire` shows at `time`, or held where it was, its blaze kept.
fn burning(fire: &Fire, kept: &RefCell<Option<Blaze>>, time: Option<f32>) -> Vec<Shape> {
    let taken = kept.borrow_mut().take();
    let blaze = match taken {
        Some(blaze) if blaze.fits(fire) => blaze,
        _ => Blaze::new(fire, time.unwrap_or(0.0)),
    };
    let mut blaze = blaze_after(blaze, fire, time);
    let shapes = fire.burn(&mut blaze);
    *kept.borrow_mut() = Some(blaze);
    shapes
}

/// The fire stepped on to `time` while it moves; held while it doesn't.
fn blaze_after(mut blaze: Blaze, fire: &Fire, time: Option<f32>) -> Blaze {
    if let Some(time) = time {
        // A hair over, so a step due exactly isn't lost to rounding.
        let due = ((time - blaze.at) * STEPS_PER_SECOND + 1e-3).floor();
        if !(0.0..=8.0).contains(&due) {
            // Back after a while, or the clock went round: from now.
            blaze.at = time;
            blaze.step(fire);
        } else {
            for _ in 0..due as u32 {
                blaze.step(fire);
            }
            blaze.at += due / STEPS_PER_SECOND;
        }
        blaze.part = ((time - blaze.at) * STEPS_PER_SECOND).clamp(0.0, 1.0);
    }
    blaze
}

/// How many cells a button's side of `length` px takes: none for no
/// size (or one that's not a number), and at most [`MOST_CELLS`], so a
/// button stretched without end makes no grid too big to hold.
fn cells(length: f32) -> i32 {
    (length / CELL).ceil().clamp(0.0, MOST_CELLS as f32) as i32
}

/// The most cells a side of a button's fire takes: 4096 px.
const MOST_CELLS: i32 = 2048;

#[cfg(test)]
thread_local! {
    /// How many fire pictures a test made, on its own thread.
    static PICTURES_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A small integer hash, the same on every machine.
fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

fn hash3(a: i32, b: i32, c: u32) -> u32 {
    hash((a as u32).wrapping_mul(0x9e37_79b9) ^ hash((b as u32) ^ hash(c)))
}

/// 0..1 from a hash.
fn unit(h: u32) -> f32 {
    (h & 0xffff) as f32 / 65535.0
}

/// Smooth noise over `x` and `y`, 0..1.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let smooth = |f: f32| f * f * (3.0 - 2.0 * f);
    let (i, j) = (x.floor(), y.floor());
    let (fx, fy) = (smooth(x - i), smooth(y - j));
    let (i, j) = (i as i32, j as i32);
    let at = |di: i32, dj: i32| unit(hash3(i + di, j + dj, seed));
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    top + (bottom - top) * fy
}

/// The eight steps from a cell to its neighbours, round the compass.
const STEPS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// A button's cracks, from its `seed`: two or three thin ones from its
/// edge inwards, some branching, kept off the middle where its icon is.
/// Per cell of the button: 0 none, 1 a crack, 2 the shadow beside one.
fn cracks(columns: i32, rows: i32, seed: u32) -> Vec<u8> {
    let mut grid = vec![0u8; (columns.max(0) * rows.max(0)) as usize];
    if columns < 6 || rows < 6 {
        return grid;
    }
    let (cx, cy) = (columns as f32 / 2.0, rows as f32 / 2.0);
    let open = |i: i32, j: i32| {
        i >= 2
            && j >= 2
            && i < columns - 2
            && j < rows - 2
            && ((i as f32 + 0.5 - cx).abs() > 6.0 || (j as f32 + 0.5 - cy).abs() > 6.0)
    };
    let mut roll = hash(seed ^ 0x5eed);
    let mut next = || {
        roll = hash(roll.wrapping_add(0x9e37_79b9));
        roll
    };
    let count = if columns > 20 { 3 } else { 2 };
    for _ in 0..count {
        // From a point along one of the edges, heading inwards.
        let along = unit(next());
        let (mut i, mut j, mut way) = match next() % 4 {
            0 => (2 + (along * (columns - 4) as f32) as i32, 2, 2),
            1 => (2 + (along * (columns - 4) as f32) as i32, rows - 3, 6),
            2 => (2, 2 + (along * (rows - 4) as f32) as i32, 0),
            _ => (columns - 3, 2 + (along * (rows - 4) as f32) as i32, 4),
        };
        let length = 4 + next() % 6;
        let fork = 2 + next() % 3;
        let mut branch = None;
        for step in 0..length {
            if !open(i, j) {
                break;
            }
            grid[(j * columns + i) as usize] = 1;
            if step == fork && next() % 3 != 0 {
                let turn = if next() % 2 == 0 { 1 } else { 7 };
                branch = Some((i, j, (way + turn) % 8, 2 + next() % 3));
            }
            // Mostly on, now and then a step to one side.
            way = match next() % 6 {
                0 => (way + 1) % 8,
                1 => (way + 7) % 8,
                _ => way,
            };
            i += STEPS[way].0;
            j += STEPS[way].1;
        }
        if let Some((mut i, mut j, way, length)) = branch {
            for _ in 0..length {
                i += STEPS[way].0;
                j += STEPS[way].1;
                if !open(i, j) {
                    break;
                }
                grid[(j * columns + i) as usize] = 1;
            }
        }
    }
    // A shadow under and right of each crack, for its depth.
    for j in 0..rows {
        for i in 0..columns {
            if grid[(j * columns + i) as usize] == 1 {
                for (di, dj) in [(1, 0), (0, 1)] {
                    let (x, y) = (i + di, j + dj);
                    if x < columns && y < rows && grid[(y * columns + x) as usize] == 0 {
                        grid[(y * columns + x) as usize] = 2;
                    }
                }
            }
        }
    }
    grid
}

/// One button's look as it's drawn: where it is, its colours and its
/// grid of cells.
struct Fire {
    bounds: Rectangle,
    flame: Flame,
    /// The corners as Appearance's roundness draws them.
    radius: f32,
    palette: Palette,
    lit: bool,
    seed: u32,
    alpha: f32,
    columns: i32,
    rows: i32,
}

impl Fire {
    fn new(bounds: Rectangle, flame: Flame, lit: bool) -> Self {
        Self {
            bounds,
            flame,
            radius: crate::renderer::corner(flame.radius, bounds.width.min(bounds.height) / 2.0),
            palette: palette(flame.tone),
            lit,
            seed: hash(flame.seed.wrapping_add(7)),
            alpha: if flame.enabled { 1.0 } else { 0.5 },
            columns: cells(bounds.width),
            rows: cells(bounds.height),
        }
    }

    /// Whether the rim's cell at `i`, `j` is chipped: no fire is born
    /// there, the same every frame.
    fn chipped(&self, i: i32, j: i32) -> bool {
        unit(hash3(i, j, self.seed ^ 0xc41)) < 0.07
    }

    /// The wear's grid's corner, on whole pixels.
    fn origin(&self) -> Point {
        Point::new(self.bounds.x.floor(), self.bounds.y.floor())
    }

    /// How far outside the button's rounded edge `p` is; negative inside.
    fn distance(&self, p: Point) -> f32 {
        let b = self.bounds;
        let r = self.radius;
        let (cx, cy) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
        let qx = (p.x - cx).abs() - (b.width / 2.0 - r);
        let qy = (p.y - cy).abs() - (b.height / 2.0 - r);
        let outside = qx.max(0.0).hypot(qy.max(0.0));
        outside + qx.max(qy).min(0.0) - r
    }

    fn ground(&self, renderer: &mut Renderer) {
        use iced::advanced::Renderer as _;
        let ground = if self.lit {
            self.palette.lit_ground
        } else {
            self.palette.ground
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds: self.bounds,
                border: iced::Border::default().rounded(self.flame.radius),
                ..Default::default()
            },
            ground.scale_alpha(self.alpha),
        );
    }

    /// The cell's colour in the wear, if it has one: the glow past the
    /// edge, the rim and its chips, the worn edge, the cracks, the stains
    /// and a faint red reflection.
    fn wear_cell(&self, i: i32, j: i32, cracks: &[u8]) -> Option<Color> {
        let origin = self.origin();
        let p = Point::new(
            origin.x + (i as f32 + 0.5) * CELL,
            origin.y + (j as f32 + 0.5) * CELL,
        );
        let d = self.distance(p);
        let s = self.seed;
        let roll = unit(hash3(i, j, s));
        if d > 0.0 {
            return (d < 2.0 * CELL).then(|| self.palette.glow.scale_alpha(0.3 - 0.06 * d));
        }
        if d > -CELL {
            // The rim, red under the fire born on it, a chip out of it here
            // and there.
            if self.chipped(i, j) {
                return Some(rgb(0x070303));
            }
            return Some(self.palette.rim[0]);
        }
        let inside = i >= 0 && j >= 0 && i < self.columns && j < self.rows;
        match inside.then(|| cracks[(j * self.columns + i) as usize]) {
            Some(1) => return Some(self.palette.ember.scale_alpha(0.5 + 0.3 * roll)),
            Some(2) => return Some(Color::BLACK.scale_alpha(0.45)),
            _ => {}
        }
        // Worn just inside the edge, lighter here and there.
        if d > -2.0 * CELL && roll < 0.2 {
            return Some(rgb(0x6a4a40).scale_alpha(0.3));
        }
        // A few faint stains.
        let stain = noise(i as f32 * 0.35, j as f32 * 0.35, s ^ 8);
        if stain > 0.78 {
            return Some(Color::BLACK.scale_alpha(0.22));
        }
        if stain < 0.12 {
            return Some(Color::WHITE.scale_alpha(0.035));
        }
        // A faint red reflection just inside the rim.
        (d > -3.0 * CELL && roll > 0.55).then(|| self.palette.rim[0].scale_alpha(0.14))
    }

    /// The wear, a pixel a cell, scaled up without smoothing; made once a
    /// button and kept while it looks the same.
    fn wear(&self, renderer: &mut Renderer, kept: &Kept) {
        use iced::advanced::image::Renderer as _;
        let key = WearKey {
            seed: self.seed,
            columns: self.columns,
            rows: self.rows,
            tone: self.flame.tone,
            enabled: self.flame.enabled,
            radius: self.radius,
        };
        let mut wear = kept.wear.borrow_mut();
        if wear.as_ref().is_none_or(|(made, _)| *made != key) {
            *wear = Some((key, self.make_wear()));
        }
        let Some((_, Some(handle))) = wear.as_ref() else {
            return;
        };
        let origin = self.origin();
        let margin = WEAR_MARGIN as f32 * CELL;
        let bounds = Rectangle::new(
            Point::new(origin.x - margin, origin.y - margin),
            Size::new(
                (self.columns + 2 * WEAR_MARGIN) as f32 * CELL,
                (self.rows + 2 * WEAR_MARGIN) as f32 * CELL,
            ),
        );
        renderer.draw_image(
            raster::Image {
                handle: handle.clone(),
                filter_method: raster::FilterMethod::Nearest,
                rotation: Radians(0.0),
                border_radius: iced::border::Radius::default(),
                opacity: 1.0,
                snap: true,
            },
            bounds,
            bounds,
        );
    }

    fn make_wear(&self) -> Option<Handle> {
        let cracks = cracks(self.columns, self.rows, self.seed);
        let (width, height) = (self.columns + 2 * WEAR_MARGIN, self.rows + 2 * WEAR_MARGIN);
        if width <= 0 || height <= 0 {
            return None;
        }
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                if let Some(colour) = self.wear_cell(x - WEAR_MARGIN, y - WEAR_MARGIN, &cracks) {
                    let at = ((y * width + x) * 4) as usize;
                    pixels[at..at + 4].copy_from_slice(&native(colour.scale_alpha(self.alpha)));
                }
            }
        }
        // On the GPU the renderer wants straight RGBA, not BGRA.
        crate::canvas::finish(&mut pixels);
        Some(Handle::from_rgba(width as u32, height as u32, pixels))
    }
}

impl Blaze {
    /// A fire for `fire`'s button, warmed up from its seed (and, while it
    /// moves, from the moment, so two fires started apart differ).
    fn new(fire: &Fire, time: f32) -> Self {
        let (columns, rows) = (fire.columns, fire.rows);
        let (width, height) = (columns + 2 * MARGIN, rows + 2 * MARGIN);
        let origin = fire.origin();
        let spots = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| {
                let (i, j) = (x - MARGIN, y - MARGIN);
                let p = Point::new(
                    origin.x + (i as f32 + 0.5) * CELL,
                    origin.y + (j as f32 + 0.5) * CELL,
                );
                let d = fire.distance(p);
                if d <= -CELL {
                    Spot::Inside
                } else if d <= 0.0 && fire.chipped(i, j) {
                    Spot::Chip
                } else if d <= 0.0 {
                    Spot::Rim
                } else {
                    Spot::Out
                }
            })
            .collect();
        let size = (width * height) as usize;
        let mut blaze = Self {
            width,
            height,
            columns,
            rows,
            radius: fire.radius,
            seed: fire.seed,
            spots,
            heat: vec![0.0; size],
            before: vec![0.0; size],
            sparks: Vec::new(),
            roll: hash(fire.seed ^ (time * STEPS_PER_SECOND) as u32) | 1,
            steps: 0,
            picture: None,
            at: time,
            part: 1.0,
        };
        for _ in 0..40 {
            blaze.step(fire);
        }
        blaze
    }

    /// Whether it was made for this button as it is.
    fn fits(&self, fire: &Fire) -> bool {
        (self.columns, self.rows, self.seed) == (fire.columns, fire.rows, fire.seed)
            && self.radius == fire.radius
    }

    /// 0..1 from its dice.
    fn dice(&mut self) -> f32 {
        // xorshift: quick, and the same on every machine.
        self.roll ^= self.roll << 13;
        self.roll ^= self.roll >> 17;
        self.roll ^= self.roll << 5;
        unit(self.roll)
    }

    /// One step: the rim lit anew, each cell round it taking the heat of
    /// the one under it, or of a neighbour of that as the wind takes it,
    /// less a random cooling; sparks thrown off and moved on.
    fn step(&mut self, fire: &Fire) {
        let (width, height) = (self.width, self.height);
        // Hotter and slower to cool under the pointer, so taller.
        let (base, reach) = if fire.lit {
            (1.0, REACH * 1.5)
        } else {
            (0.92, REACH)
        };
        // So the last colour shows about `reach` past the rim.
        let cooling = (base - RAMP[0].0) / (reach / CELL);
        self.steps = self.steps.wrapping_add(1);
        let sway = self.steps as f32 / 24.0;
        for y in 0..height {
            for x in 0..width {
                let at = (y * width + x) as usize;
                self.before[at] = match self.spots[at] {
                    Spot::Inside | Spot::Chip => 0.0,
                    Spot::Rim => {
                        // Mostly red and orange, now and then a hot spot.
                        // Some stretches of the rim burn hotter for a
                        // while, so tongues rise there.
                        let swell = noise(x as f32 * 0.22, sway, self.seed);
                        let flick = self.dice();
                        if flick > 0.95 {
                            1.0
                        } else {
                            base * (0.72 + 0.28 * swell) * (0.88 + 0.12 * flick)
                        }
                    }
                    Spot::Out => {
                        let wind = match (self.dice() * 8.0) as i32 {
                            0 => -1,
                            7 => 1,
                            _ => 0,
                        };
                        let (from_x, from_y) = (x + wind, y + 1);
                        let from = if from_x < 0 || from_x >= width || from_y >= height {
                            0.0
                        } else {
                            let below = (from_y * width + from_x) as usize;
                            // The button's inside gives no heat.
                            if self.spots[below] == Spot::Inside {
                                0.0
                            } else {
                                self.heat[below]
                            }
                        };
                        // Cooling a little more or less than on average, so the
                        // tongues hold together and flicker.
                        (from - cooling * (0.4 + 1.2 * self.dice())).max(0.0)
                    }
                };
            }
        }
        std::mem::swap(&mut self.heat, &mut self.before);
        // Sparks off the top, drifting up and dying.
        let chance = if fire.lit { 0.12 } else { 0.05 };
        if self.sparks.len() < SPARKS && self.dice() < chance {
            let b = fire.bounds;
            let span = (b.width - 2.0 * fire.radius).max(CELL);
            let (x, speed, life) = (
                b.x + fire.radius + self.dice() * span,
                0.25 + 0.3 * self.dice(),
                0.5 + 0.5 * self.dice(),
            );
            let y = b.y - reach * 0.5;
            self.sparks.push(Spark {
                x,
                y,
                from: Point::new(x, y),
                speed,
                age: 0.0,
                life,
            });
        }
        let sway = self.dice() - 0.5;
        for spark in &mut self.sparks {
            spark.age += 1.0 / STEPS_PER_SECOND;
            spark.from = Point::new(spark.x, spark.y);
            spark.y -= spark.speed;
            spark.x += sway * 0.4;
        }
        self.sparks.retain(|spark| spark.age < spark.life);
    }

    /// The heat of the cell `at`, `part` of the way from the step before
    /// to the last.
    fn heat_at(&self, at: usize, part: f32) -> f32 {
        let before = self.before[at];
        before + (self.heat[at] - before) * part
    }
}

impl Fire {
    /// The fire's picture, a pixel a cell, straight RGBA on the GPU, BGRA
    /// on the CPU: made anew only once the fire has moved on, or changed
    /// its look; none while nothing burns.
    fn picture(&self, blaze: &mut Blaze) -> Option<Handle> {
        let part = (blaze.part * PARTS).round();
        let key = (
            blaze.steps,
            part as u32,
            self.flame.tone,
            self.alpha.to_bits(),
        );
        if let Some((made, picture)) = &blaze.picture
            && *made == key
        {
            return picture.clone();
        }
        let tone = self.flame.tone;
        let mut pixels = vec![0u8; blaze.heat.len() * 4];
        let mut any = false;
        for at in 0..blaze.heat.len() {
            if let Some(colour) = fire_colour(blaze.heat_at(at, part / PARTS)) {
                pixels[at * 4..at * 4 + 4]
                    .copy_from_slice(&native(tinted(tone, colour).scale_alpha(self.alpha)));
                any = true;
            }
        }
        let picture = any.then(|| {
            // On the GPU the renderer wants straight RGBA, not BGRA.
            crate::canvas::finish(&mut pixels);
            #[cfg(test)]
            PICTURES_MADE.with(|made| made.set(made.get() + 1));
            Handle::from_rgba(blaze.width as u32, blaze.height as u32, pixels)
        });
        blaze.picture = Some((key, picture.clone()));
        picture
    }

    /// The fire's picture scaled up without smoothing, and its sparks: one
    /// for each it may have, transparent while there's none, so a new spark
    /// takes the place of nothing and the window needn't be drawn whole.
    fn burn(&self, blaze: &mut Blaze) -> Vec<Shape> {
        let mut shapes = Vec::with_capacity(1 + SPARKS);
        let origin = self.origin();
        let margin = MARGIN as f32 * CELL;
        if let Some(handle) = self.picture(blaze) {
            let bounds = Rectangle::new(
                Point::new(origin.x - margin, origin.y - margin),
                Size::new(blaze.width as f32 * CELL, blaze.height as f32 * CELL),
            );
            shapes.push(Shape::Image(
                raster::Image {
                    handle,
                    filter_method: raster::FilterMethod::Nearest,
                    rotation: Radians(0.0),
                    border_radius: iced::border::Radius::default(),
                    opacity: 1.0,
                    snap: true,
                },
                bounds,
                bounds,
            ));
        }
        let spark = |at, colour: Color| {
            let quad = renderer::Quad {
                bounds: Rectangle::new(at, Size::new(CELL, CELL)),
                ..Default::default()
            };
            Shape::Quad(quad, colour.into())
        };
        let flying = shapes.len() + SPARKS;
        let [red, orange, yellow] = self.palette.rim;
        let top = self.bounds.y - 1.5 * REACH;
        for flown in &blaze.sparks {
            let age = flown.age - (1.0 - blaze.part) / STEPS_PER_SECOND;
            let cooled = (age / flown.life).max(0.0);
            let at = flown.from + (Point::new(flown.x, flown.y) - flown.from) * blaze.part;
            if at.y < top {
                continue;
            }
            let colour = if cooled < 0.35 {
                yellow
            } else if cooled < 0.7 {
                orange
            } else {
                red
            };
            shapes.push(spark(
                at,
                colour.scale_alpha(self.alpha * (1.0 - cooled * 0.7)),
            ));
        }
        shapes.resize(flying, spark(origin, Color::TRANSPARENT));
        shapes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fire(lit: bool) -> Fire {
        Fire::new(
            Rectangle::new(Point::new(10.0, 20.0), Size::new(56.0, 32.0)),
            Flame::new(Tone::Rest, true).seed(3),
            lit,
        )
    }

    /// The highest row of fire over the button, in cells above it.
    fn height(blaze: &Blaze) -> i32 {
        (0..MARGIN)
            .find(|&y| {
                (0..blaze.width)
                    .any(|x| fire_colour(blaze.heat[(y * blaze.width + x) as usize]).is_some())
            })
            .map_or(0, |y| MARGIN - y)
    }

    /// A button with no size, one not a number, or one stretched without
    /// end, has a fire and wear that fit, never a panic or a grid too big.
    #[test]
    fn a_button_of_any_size_burns_without_a_panic() {
        assert_eq!(cells(f32::NAN), 0);
        assert_eq!(cells(-12.0), 0);
        assert_eq!(cells(f32::INFINITY), MOST_CELLS);
        for (width, height) in [
            (0.0, 0.0),
            (f32::NAN, 32.0),
            (-5.0, 10.0),
            (1.0, 1.0),
            (f32::INFINITY, 2.0),
        ] {
            let fire = Fire::new(
                Rectangle::new(Point::ORIGIN, Size::new(width, height)),
                Flame::new(Tone::Rest, true).seed(1),
                true,
            );
            let blaze = blaze_after(Blaze::new(&fire, 0.0), &fire, Some(0.5));
            assert_eq!(blaze.heat.len(), (blaze.width * blaze.height) as usize);
            let _ = fire.make_wear();
        }
    }

    /// A still fire's picture is made once however often it's drawn, and a
    /// moving one's once for each frame shown, at 60 as at 240 Hz: each
    /// picture made is a new image the GPU uploads.
    #[test]
    fn a_fire_makes_a_picture_only_when_it_has_moved_on() {
        let fire = fire(true);
        let mut blaze = Blaze::new(&fire, 0.0);
        let made = || PICTURES_MADE.with(std::cell::Cell::get);
        let first = fire.picture(&mut blaze).expect("it burns");
        let before = made();
        for _ in 0..100 {
            let again = fire.picture(&mut blaze).expect("it burns");
            assert_eq!(again.id(), first.id(), "the same picture");
        }
        assert_eq!(made(), before, "none made while still");
        // A second of frames, each drawn twice: a picture for each, and as
        // many steps whatever the screen's rate.
        for rate in [60_u16, 240] {
            let mut ids = std::collections::HashSet::new();
            let (start, steps) = (blaze.at, blaze.steps);
            for frame in 1..=rate {
                let time = start + f32::from(frame) / f32::from(rate);
                blaze = blaze_after(blaze, &fire, Some(time));
                let picture = fire.picture(&mut blaze).expect("it burns");
                let again = fire.picture(&mut blaze).expect("it burns");
                assert_eq!(picture.id(), again.id(), "one for a frame");
                ids.insert(picture.id());
            }
            assert_eq!(ids.len(), usize::from(rate), "at {rate} Hz");
            assert_eq!(blaze.steps - steps, 60, "at {rate} Hz");
        }
    }

    /// Whatever flies off it, a fire is as many shapes of the same kinds, so
    /// each frame of it takes the last one's place; and one frame painted
    /// twice is the same, so it isn't presented again.
    #[test]
    fn a_fires_frames_take_each_others_place() {
        let kept = RefCell::default();
        let fire = fire(true);
        let mut shown = burning(&fire, &kept, Some(0.0));
        assert_eq!(shown.len(), 1 + SPARKS);
        let mut most = 0;
        for frame in 1..600_u16 {
            let time = Some(f32::from(frame) / 160.0);
            let next = burning(&fire, &kept, time);
            assert!(iced_wgpu::swap::alike(&shown, &next), "frame {frame}");
            assert_ne!(shown, next, "it moves at frame {frame}");
            assert_eq!(burning(&fire, &kept, time), next);
            most = most.max(kept.borrow().as_ref().expect("kept").sparks.len());
            shown = next;
        }
        assert!(most > 0, "some sparks flew");
    }

    /// Between two steps the fire and its sparks are drawn on the way from
    /// one to the other, never past either.
    #[test]
    fn a_fire_goes_evenly_from_one_step_to_the_next() {
        let fire = fire(true);
        let mut blaze = Blaze::new(&fire, 0.0);
        blaze = blaze_after(blaze, &fire, Some(1.5 / STEPS_PER_SECOND));
        assert!((blaze.part - 0.5).abs() < 1e-3, "{}", blaze.part);
        for at in 0..blaze.heat.len() {
            let (before, last) = (blaze.before[at], blaze.heat[at]);
            assert_eq!(blaze.heat_at(at, 0.0), before);
            let middle = blaze.heat_at(at, 0.5);
            assert!((middle - (before + last) / 2.0).abs() < 1e-5);
        }
        // Held, it stays where it was drawn.
        let part = blaze.part;
        assert_eq!(blaze_after(blaze, &fire, None).part, part);
    }

    #[test]
    fn the_fire_rises_from_the_rim_taller_under_the_pointer_and_moves() {
        let average = |lit| {
            let fire = fire(lit);
            let mut blaze = Blaze::new(&fire, 0.0);
            (0..120)
                .map(|_| {
                    blaze.step(&fire);
                    height(&blaze)
                })
                .sum::<i32>()
        };
        let (calm, hot) = (average(false), average(true));
        assert!(hot > calm, "taller when lit: {hot} {calm}");
        assert!(
            calm / 120 <= (REACH / CELL) as i32 + 1,
            "low at rest: {calm}"
        );
        let fire = fire(false);
        let mut blaze = Blaze::new(&fire, 0.0);
        let before = blaze.heat.clone();
        blaze.step(&fire);
        assert_ne!(before, blaze.heat, "it moves each step");
        // Nothing burns inside the button.
        let inside = blaze
            .spots
            .iter()
            .zip(&blaze.heat)
            .filter(|(spot, heat)| **spot == Spot::Inside && **heat > 0.0)
            .count();
        assert_eq!(inside, 0);
        // Its own fire from its seed, the same from the same.
        let again = Blaze::new(&fire, 0.0);
        assert_eq!(Blaze::new(&fire, 0.0).heat, again.heat);
        let other = Fire::new(fire.bounds, Flame::new(Tone::Rest, true).seed(4), false);
        assert_ne!(
            Blaze::new(&other, 0.0).heat,
            again.heat,
            "each button its own"
        );
    }

    #[test]
    fn steps_follow_the_clock_and_hold_without_it() {
        let fire = fire(false);
        let blaze = Blaze::new(&fire, 1.0);
        let held = blaze_after(blaze, &fire, None);
        let heat = held.heat.clone();
        let held = blaze_after(held, &fire, None);
        assert_eq!(heat, held.heat, "still without the clock");
        let moved = blaze_after(held, &fire, Some(1.0 + 3.0 / STEPS_PER_SECOND));
        assert_ne!(heat, moved.heat, "three steps on");
        assert!((moved.at - (1.0 + 3.0 / STEPS_PER_SECOND)).abs() < 1e-4);
    }

    #[test]
    fn each_button_has_its_own_cracks_kept_off_its_icon() {
        let (columns, rows) = (28, 16);
        let one = cracks(columns, rows, hash(1));
        let two = cracks(columns, rows, hash(2));
        assert_ne!(one, two, "each its own");
        assert_eq!(one, cracks(columns, rows, hash(1)), "the same every frame");
        assert!(
            one.iter().filter(|&&cell| cell == 1).count() >= 3,
            "some cracks"
        );
        for j in 0..rows {
            for i in 0..columns {
                let middle =
                    (i as f32 + 0.5 - 14.0).abs() <= 6.0 && (j as f32 + 0.5 - 8.0).abs() <= 6.0;
                assert!(
                    !(middle && one[(j * columns + i) as usize] == 1),
                    "off the icon"
                );
            }
        }
    }

    /// Its ground and its fire are drawn as the pointer comes and goes,
    /// whatever it's round: its frames alone don't tell.
    #[test]
    fn a_fire_asks_to_be_drawn_as_the_pointer_comes_and_goes() {
        let on = Some(Point::new(20.0, 20.0));
        let off = Some(Point::new(90.0, 90.0));
        let asks = |enabled| {
            let face = iced::widget::Space::new().width(40).height(40);
            let flame = Flame::new(Tone::Rest, true).enabled(enabled);
            let burning: Element<'_, ()> = flames(face, flame);
            crate::testing::moves(burning, Size::new(100.0, 100.0), &[on, off, on, None])
        };
        assert_eq!(asks(true), [true; 4]);
        assert_eq!(asks(false), [false; 4], "it looks the same");
    }

    #[test]
    fn the_tones_burn_in_colours_of_their_own() {
        assert!(ground(Tone::Danger, false).r > ground(Tone::Rest, false).r + 0.1);
        assert!(ground(Tone::On, false).g > ground(Tone::Rest, false).g + 0.05);
        let orange = rgb(0xff8a1e);
        let golden = tinted(Tone::On, orange);
        assert!(golden.g > 0.75 && golden.b < 0.4, "golden: {golden:?}");
        assert!(tinted(Tone::Danger, orange).g < 0.25, "crimson");
        assert!(fire_colour(0.0).is_none() && fire_colour(1.0).is_some());
    }
}
