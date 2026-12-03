//! Pixel-art flames round a button, as Themes' Flaming buttons draws the
//! call's dock and the account's buttons: a dark ground with a red
//! reflection inside, a rim along the edge, tongues of fire licking up and
//! out in big square cells (yellow, orange, red, with a dim red glow past
//! them) and sparks rising off the top. Taller and livelier under the
//! pointer; golden for a button that's on, crimson for one whose device is
//! off or that stops what's live.
//!
//! The flames move inside their own widget on the window's redraws, a
//! frame every [`FRAME`] shared by every button, so they cost no message
//! and no rebuild of the view, and only their cells are drawn again. While
//! they don't move they hold one frame and ask for none.

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Point, Rectangle, Size,
    advanced::{Shell, renderer},
    window,
};

use super::{At, Hooks, Inner, Renderer, Wrap};

/// How often the flames take their next frame: pixel art's few a second.
pub const FRAME: Duration = Duration::from_millis(100);
/// The side of one cell of fire.
const CELL: f32 = 2.0;
/// The most the fire reaches past the button, sparks included: its
/// neighbours keep at least this much room.
pub const REACH: f32 = 10.0;

/// What a button is, which the fire's colours say.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone {
    /// At rest: red and orange, yellow at the heart.
    #[default]
    Rest,
    /// What it starts is on: golden, hotter.
    On,
    /// Its device is off, or it stops what's live: crimson.
    Danger,
}

/// A button's fire: its colours, its corners, whether it moves and
/// whether the button can be pressed (dimmer when not).
#[derive(Clone, Copy, Debug)]
pub struct Flame {
    pub tone: Tone,
    pub moving: bool,
    pub radius: f32,
    pub enabled: bool,
}

impl Flame {
    pub fn new(tone: Tone, moving: bool) -> Self {
        Self {
            tone,
            moving,
            radius: 8.0,
            enabled: true,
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
}

const fn rgb(hex: u32) -> Color {
    Color::from_rgb(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    )
}

/// A tone's colours, hottest first: the heart, the body, the edge, the
/// embers, then the glow past them and the ground inside.
struct Palette {
    fire: [Color; 4],
    glow: Color,
    ground: Color,
    lit_ground: Color,
}

fn palette(tone: Tone) -> Palette {
    match tone {
        Tone::Rest => Palette {
            fire: [rgb(0xffe45c), rgb(0xff8a1e), rgb(0xe8361c), rgb(0x9a1a0c)],
            glow: rgb(0xc8240e),
            ground: rgb(0x1c0f0e),
            lit_ground: rgb(0x2a1512),
        },
        Tone::On => Palette {
            fire: [rgb(0xfff6c4), rgb(0xffd23a), rgb(0xff8e1a), rgb(0xb84a0c)],
            glow: rgb(0xe07010),
            ground: rgb(0x3a2410),
            lit_ground: rgb(0x4a2e14),
        },
        Tone::Danger => Palette {
            fire: [rgb(0xff8a6e), rgb(0xff3b30), rgb(0xc8141e), rgb(0x700a14)],
            glow: rgb(0xc0101a),
            ground: rgb(0x4a0e12),
            lit_ground: rgb(0x5c1216),
        },
    }
}

/// The ink of a flaming button's icon: light on the dark ground, white
/// while on, `danger` (the theme's) while its device is off.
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

/// `child`, a button with no ground of its own, in its fire.
pub fn flames<'a, M: 'a>(child: impl Into<Element<'a, M>>, flame: Flame) -> Element<'a, M> {
    Wrap::new(child, Flames { flame }).into()
}

struct Flames {
    flame: Flame,
}

/// When the flames' clock started: every button's frames count from it,
/// so they all ask for the same redraw.
fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// The frame due `now`.
fn frame_at(now: Instant) -> u32 {
    (now.saturating_duration_since(epoch()).as_millis() / FRAME.as_millis()) as u32
}

impl<M> Hooks<M> for Flames {
    type State = ();

    fn update(
        &mut self,
        _: &mut (),
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if self.flame.moving
            && let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && at.viewport.intersects(&at.bounds.expand(REACH))
        {
            shell.request_redraw_at(epoch() + FRAME * (frame_at(*now) + 1));
        }
        child.update(shell);
    }

    fn draw(&self, _: &(), renderer: &mut Renderer, at: At, child: &mut dyn FnMut(&mut Renderer)) {
        let flame = self.flame;
        let lit = flame.enabled && at.cursor.is_over(at.bounds);
        let frame = if flame.moving {
            frame_at(Instant::now())
        } else {
            0
        };
        let fire = Fire::new(at.bounds, flame, lit, frame);
        fire.paint(renderer, Pass::Under);
        child(renderer);
        fire.paint(renderer, Pass::Over);
    }
}

/// Which cells a pass paints: the glow, the ground and its reflection
/// under the button's icon; the rim, the tongues and the sparks over it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Under,
    Over,
}

/// One frame of one button's fire.
struct Fire {
    bounds: Rectangle,
    /// The corners asked for, and as Appearance's roundness draws them.
    asked: f32,
    radius: f32,
    palette: Palette,
    lit: bool,
    frame: u32,
    seed: u32,
    alpha: f32,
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

/// Smooth noise along `x`, moving with `t`, 0..1.
fn noise(x: f32, t: u32, seed: u32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let f = f * f * (3.0 - 2.0 * f);
    let a = unit(hash3(i as i32, t as i32, seed));
    let b = unit(hash3(i as i32 + 1, t as i32, seed));
    a + (b - a) * f
}

impl Fire {
    fn new(bounds: Rectangle, flame: Flame, lit: bool, frame: u32) -> Self {
        // Each button its own fire, from where it is.
        let seed = hash3(bounds.x.round() as i32, bounds.y.round() as i32, 7);
        Self {
            bounds,
            asked: flame.radius,
            radius: crate::renderer::corner(flame.radius, bounds.width.min(bounds.height) / 2.0),
            palette: palette(flame.tone),
            lit,
            frame,
            seed,
            alpha: if flame.enabled { 1.0 } else { 0.5 },
        }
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

    /// How hot the cell at column `i`, row `j` (from the grid's origin,
    /// its centre at `p`) burns: above 0 it's fire, a little below its
    /// glow.
    fn heat(&self, i: i32, j: i32, p: Point) -> f32 {
        let d = self.distance(p);
        let b = self.bounds;
        let t = self.frame;
        let s = self.seed;
        if d <= 0.0 {
            // The rim, a cell thick, flickering between red and orange.
            if d <= -CELL {
                return -1.0;
            }
            // Mostly red and orange, now and then a yellow spot.
            let flicker = unit(hash3(i, j, t.wrapping_mul(3) ^ s));
            return if flicker > 0.93 {
                0.85
            } else {
                0.32 + 0.36 * flicker
            };
        }
        let lit = if self.lit { 1.0 } else { 0.0 };
        // Up the top the tongues, short at the bottom, between on the sides.
        let reach = if p.y < b.y + self.radius * 0.5 {
            let tongue = noise(i as f32 * 0.42, t, s);
            (7.0 + 4.0 * lit) * (0.35 + 0.65 * tongue)
        } else if p.y > b.y + b.height - self.radius * 0.5 {
            (2.0 + 1.0 * lit) * (0.5 + 0.5 * noise(i as f32 * 0.5, t, s ^ 1))
        } else {
            (3.0 + 1.5 * lit) * (0.4 + 0.6 * noise(j as f32 * 0.5, t, s ^ 2))
        };
        // Full-bodied near the edge, thinning to the tips.
        let mut heat = 1.0 - (d / reach.max(0.5)).powf(1.4);
        // Gaps that rise a cell a frame, so the fire breaks and climbs.
        if heat > 0.0 && unit(hash3(i, j + t as i32, s ^ 3)) < 0.16 {
            heat -= 0.45;
        }
        heat
    }

    fn colour(&self, heat: f32) -> Option<Color> {
        let [heart, body, edge, ember] = self.palette.fire;
        let colour = if heat > 0.8 {
            heart
        } else if heat > 0.55 {
            body
        } else if heat > 0.3 {
            edge
        } else if heat > 0.08 {
            ember
        } else if heat > -0.5 {
            // The glow past the fire, in cells too.
            Color {
                a: 0.22 + 0.3 * (heat + 0.5),
                ..self.palette.glow
            }
        } else {
            return None;
        };
        Some(Color {
            a: colour.a * self.alpha,
            ..colour
        })
    }

    fn paint(&self, renderer: &mut Renderer, pass: Pass) {
        use iced::advanced::Renderer as _;
        let b = self.bounds;
        if pass == Pass::Under {
            let ground = if self.lit {
                self.palette.lit_ground
            } else {
                self.palette.ground
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: b,
                    border: iced::Border::default().rounded(self.asked),
                    ..Default::default()
                },
                Color {
                    a: self.alpha,
                    ..ground
                },
            );
        }
        // The grid, on whole pixels, a margin of cells round the button.
        let margin = (REACH / CELL).ceil() as i32;
        let (ox, oy) = (b.x.floor(), b.y.floor());
        let columns = (b.width / CELL).ceil() as i32;
        let rows = (b.height / CELL).ceil() as i32;
        for j in -margin..rows + margin {
            let y = oy + j as f32 * CELL;
            // Runs of one colour along the row, as one quad.
            let mut run: Option<(i32, Color)> = None;
            let end_run = |renderer: &mut Renderer, run: &mut Option<(i32, Color)>, to: i32| {
                if let Some((from, colour)) = run.take() {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle::new(
                                Point::new(ox + from as f32 * CELL, y),
                                Size::new((to - from) as f32 * CELL, CELL),
                            ),
                            ..Default::default()
                        },
                        colour,
                    );
                }
            };
            for i in -margin..columns + margin {
                let p = Point::new(ox + (i as f32 + 0.5) * CELL, y + CELL / 2.0);
                let colour = self.cell(i, j, p, pass);
                match (&run, colour) {
                    (Some((_, now)), Some(colour)) if *now == colour => {}
                    (_, colour) => {
                        end_run(renderer, &mut run, i);
                        run = colour.map(|colour| (i, colour));
                    }
                }
            }
            end_run(renderer, &mut run, columns + margin);
        }
        if pass == Pass::Over {
            self.sparks(renderer);
        }
    }

    /// The cell's colour in this pass, if it has one.
    fn cell(&self, i: i32, j: i32, p: Point, pass: Pass) -> Option<Color> {
        let d = self.distance(p);
        match pass {
            Pass::Under if d < -CELL => {
                // A faint red reflection just inside the rim.
                (d > -3.0 * CELL && unit(hash3(i, j, self.frame ^ self.seed ^ 5)) < 0.5).then(
                    || Color {
                        a: 0.16 * self.alpha,
                        ..self.palette.fire[2]
                    },
                )
            }
            Pass::Under => {
                let heat = self.heat(i, j, p);
                (heat <= 0.08 && d > 0.0)
                    .then(|| self.colour(heat))
                    .flatten()
            }
            Pass::Over => {
                if d < -CELL {
                    return None;
                }
                let heat = self.heat(i, j, p);
                (heat > 0.08).then(|| self.colour(heat)).flatten()
            }
        }
    }

    /// Sparks rising off the top, a cell a frame, cooling as they go.
    fn sparks(&self, renderer: &mut Renderer) {
        use iced::advanced::Renderer as _;
        const LIFE: u32 = 5;
        let b = self.bounds;
        let count = if self.lit { 4 } else { 2 };
        let [heart, body, edge, _] = self.palette.fire;
        for k in 0..count {
            let offset = hash3(k, 11, self.seed) % LIFE;
            let age = (self.frame + offset) % LIFE;
            let life = (self.frame + offset) / LIFE;
            let pick = hash3(k, life as i32, self.seed ^ 9);
            // Some lives make no spark.
            if unit(pick) < 0.3 {
                continue;
            }
            let x = b.x + self.radius + unit(hash(pick)) * (b.width - 2.0 * self.radius);
            let x = x.floor() + if hash(pick ^ age) & 1 == 0 { 0.0 } else { CELL };
            let y = (b.y - CELL * (1.0 + age as f32)).floor();
            let colour = match age {
                0 | 1 => heart,
                2 | 3 => body,
                _ => edge,
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(Point::new(x, y), Size::new(CELL, CELL)),
                    ..Default::default()
                },
                Color {
                    a: self.alpha * (1.0 - age as f32 * 0.12),
                    ..colour
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fire(tone: Tone, lit: bool, frame: u32) -> Fire {
        Fire::new(
            Rectangle::new(Point::new(10.0, 20.0), Size::new(56.0, 32.0)),
            Flame::new(tone, true),
            lit,
            frame,
        )
    }

    /// The highest row of fire over the button, in cells.
    fn height(fire: &Fire) -> i32 {
        let margin = (REACH / CELL).ceil() as i32;
        (-margin..0)
            .find(|&j| {
                (0..28).any(|i| {
                    let p = Point::new(
                        10.0 + (i as f32 + 0.5) * CELL,
                        20.0 + (j as f32 + 0.5) * CELL,
                    );
                    fire.heat(i, j, p) > 0.08
                })
            })
            .map_or(0, |j| -j)
    }

    #[test]
    fn flames_burn_taller_under_the_pointer_and_change_frame_to_frame() {
        let average = |lit| {
            (0..20)
                .map(|frame| height(&fire(Tone::Rest, lit, frame)))
                .sum::<i32>()
        };
        assert!(average(true) > average(false), "taller when lit");
        assert!(height(&fire(Tone::Rest, false, 0)) * CELL as i32 <= REACH as i32);
        let cells = |frame| {
            let fire = fire(Tone::Rest, false, frame);
            (0..28)
                .map(|i| fire.heat(i, -2, Point::new(10.0 + (i as f32 + 0.5) * CELL, 17.0)))
                .collect::<Vec<_>>()
        };
        assert_ne!(cells(0), cells(1), "the fire moves");
        assert_eq!(cells(3), cells(3), "and the same frame is the same");
    }

    #[test]
    fn the_tones_burn_in_colours_of_their_own() {
        let heart = |tone| palette(tone).fire[0];
        assert_ne!(heart(Tone::Rest), heart(Tone::On));
        assert_ne!(heart(Tone::Rest), heart(Tone::Danger));
        assert!(ground(Tone::Danger, false).r > ground(Tone::Rest, false).r + 0.1);
        assert!(ground(Tone::On, false).g > ground(Tone::Rest, false).g + 0.05);
    }
}
