//! Color themes: a blend of one to five colours the window lays under
//! itself, over any theme. The ones BACKCORD comes with, one made at
//! random, and how `layout.json` keeps the one chosen. How the window
//! wears it is its own (`colour_theme.rs` in the window's crate); see
//! "Color themes" in docs/themes.md.

use super::{Colour, hex, parse};

/// The most colours a blend has.
pub const MOST: usize = 5;
/// How strongly a blend shows unless set, 0 to 100.
pub const AMOUNT: u8 = 75;
/// The way a blend runs unless set, in degrees: 0 up, 90 to the right.
pub const ANGLE: u16 = 135;

/// A color theme: one to [`MOST`] colours from one corner of the window to
/// the other, dark or light, how strongly they show and which way they run.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "Stored", into = "Stored")]
pub struct Blend {
    pub dark: bool,
    /// Opaque, never none.
    pub colours: Vec<Colour>,
    pub amount: u8,
    pub angle: u16,
}

/// A blend as `layout.json` and an exported theme have it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    dark: bool,
    colours: Vec<String>,
    #[serde(default = "amount")]
    intensity: u32,
    #[serde(default = "angle")]
    angle: u32,
}

fn amount() -> u32 {
    AMOUNT.into()
}

fn angle() -> u32 {
    ANGLE.into()
}

impl TryFrom<Stored> for Blend {
    type Error = &'static str;

    fn try_from(stored: Stored) -> Result<Self, Self::Error> {
        let colours: Vec<Colour> = stored
            .colours
            .iter()
            .filter_map(|text| Some(Colour::rgb(parse(text)?.rgb_part())))
            .take(MOST)
            .collect();
        if colours.is_empty() {
            return Err("a color theme needs a colour");
        }
        Ok(Self {
            dark: stored.dark,
            colours,
            amount: stored.intensity.min(100) as u8,
            angle: (stored.angle % 360) as u16,
        })
    }
}

impl From<Blend> for Stored {
    fn from(blend: Blend) -> Self {
        Self {
            dark: blend.dark,
            colours: blend.colours.iter().copied().map(hex).collect(),
            intensity: blend.amount.into(),
            angle: blend.angle.into(),
        }
    }
}

/// A blend BACKCORD comes with.
pub struct Ready {
    /// Its name (English; the window translates it).
    pub name: &'static str,
    pub dark: bool,
    pub colours: &'static [u32],
    pub angle: u16,
}

impl Ready {
    pub fn blend(&self) -> Blend {
        Blend {
            dark: self.dark,
            colours: self.colours.iter().copied().map(Colour::rgb).collect(),
            amount: AMOUNT,
            angle: self.angle,
        }
    }

    /// Whether `blend` is this one, as it came.
    pub fn is(&self, blend: &Blend) -> bool {
        self.dark == blend.dark
            && blend.amount == AMOUNT
            && self.angle == blend.angle
            && blend
                .colours
                .iter()
                .map(|colour| colour.rgb_part())
                .eq(self.colours.iter().copied())
    }
}

const fn light(name: &'static str, colours: &'static [u32], angle: u16) -> Ready {
    Ready {
        name,
        dark: false,
        colours,
        angle,
    }
}

const fn dark(name: &'static str, colours: &'static [u32], angle: u16) -> Ready {
    Ready {
        name,
        dark: true,
        colours,
        angle,
    }
}

/// The blends BACKCORD comes with, all its own: the light ones, then the
/// dark ones.
pub static READY: [Ready; 22] = [
    light("Lemon Linen", &[0xfff3b8, 0xf6dcc6], 135),
    light("Sea Glass", &[0xb5ead9, 0xc4dcf4], 120),
    light("Rose Paper", &[0xffd3da, 0xfbe9d7], 150),
    light("Lilac Mist", &[0xdccdf8, 0xf6d5ec], 135),
    light("Apricot Milk", &[0xffcfa6, 0xfff0dc], 180),
    light("Pistachio Cream", &[0xd3e8b0, 0xf4f0cd], 135),
    light("Harbour Fog", &[0xc9d3de, 0xe8ebee], 160),
    light("Blue Porcelain", &[0xb9d6ff, 0xe6f0ff, 0xc6e8ec], 135),
    light("Coral Shell", &[0xffbcae, 0xffd9e4, 0xf1d6ff], 145),
    light("Honey Oat", &[0xf3d38c, 0xe9dcc6], 135),
    light("Spring Rain", &[0xbfe6c4, 0xbfe0ee, 0xd5d2f4], 120),
    dark("Ember Bed", &[0x7a1f0c, 0xc2410c, 0x2a0a08], 145),
    dark("Molten Core", &[0xff7a18, 0xb3123a, 0x3a0a3c], 135),
    dark("Kelp Bed", &[0x0b5d4e, 0x0c2f45], 160),
    dark("Violet Hour", &[0x5a2ca0, 0xa23b83, 0x241046], 135),
    dark("Harbour Lights", &[0x123a7a, 0x1b7f9c, 0x0b1c3d], 120),
    dark("Pine Smoke", &[0x24523a, 0x3a4a44, 0x12241c], 150),
    dark("Copper Wire", &[0xa65a2a, 0x4a2a22, 0x1f5a5a], 135),
    dark("Black Cherry", &[0x7c1034, 0x2c0a1c], 140),
    dark("Cold Front", &[0x4a6fa5, 0x2a3350, 0x5b4b8a], 125),
    dark("Plum Static", &[0x6b2a6e, 0x2b3f9e], 135),
    dark("Moss and Rust", &[0x5b6b1f, 0x8a3f1a, 0x2a1a12], 135),
];

/// A blend made at random from `seed`, dark or light: two to four colours
/// a short way round the wheel from each other, so they go together.
pub fn surprise(seed: u64, dark: bool) -> Blend {
    let mut state = seed;
    // SplitMix64: any seed, the clock's too, gives well mixed numbers.
    let mut part = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) >> 40) as f32 / (1u32 << 24) as f32
    };
    let count = 2 + (part() * 3.0) as usize;
    let mut hue = part() * 360.0;
    let turn = if part() < 0.5 { -1.0 } else { 1.0 };
    let colours = (0..count)
        .map(|_| {
            let (saturation, value) = if dark {
                (0.55 + 0.4 * part(), 0.4 + 0.45 * part())
            } else {
                (0.16 + 0.24 * part(), 0.92 + 0.08 * part())
            };
            let colour = of_hue(hue, saturation, value);
            hue += turn * (25.0 + 45.0 * part());
            colour
        })
        .collect();
    Blend {
        dark,
        colours,
        amount: AMOUNT,
        angle: ((part() * 24.0) as u16 % 24) * 15,
    }
}

/// The colour of a hue in degrees, a saturation and a value (0 to 1).
fn of_hue(hue: f32, saturation: f32, value: f32) -> Colour {
    let channel = |shift: f32| {
        let at = (shift + hue.rem_euclid(360.0) / 60.0) % 6.0;
        let down = at.min(4.0 - at).clamp(0.0, 1.0);
        ((value - value * saturation * down) * 255.0).round() as u32
    };
    Colour::rgb((channel(5.0) << 16) | (channel(3.0) << 8) | channel(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blend_is_kept_and_read_back() {
        for ready in &READY {
            let blend = ready.blend();
            let kept = serde_json::to_string(&blend).expect("JSON");
            let read: Blend = serde_json::from_str(&kept).expect("a blend");
            assert_eq!(read, blend, "{}", ready.name);
            assert!(ready.is(&read), "{}", ready.name);
        }
    }

    /// A file written by hand is held to what a blend can be, and one with
    /// no colour isn't one.
    #[test]
    fn a_blend_from_a_file_is_held_to_its_limits() {
        let read = |text: &str| serde_json::from_str::<Blend>(text).ok();
        let blend = read(
            r##"{"dark": true, "intensity": 900, "angle": 400, "colours":
                ["#112233", "blue", "#44556677", "#fff", "#000", "#111", "#222"]}"##,
        )
        .expect("a blend");
        assert_eq!((blend.amount, blend.angle), (100, 40));
        assert_eq!(blend.colours.len(), MOST);
        assert_eq!(blend.colours[1], Colour::rgb(0x445566), "opaque");
        let short = read(r##"{"dark": false, "colours": ["#abcdef"]}"##).expect("a blend");
        assert_eq!((short.amount, short.angle), (AMOUNT, ANGLE));
        assert_eq!(read(r#"{"dark": true, "colours": []}"#), None);
        assert_eq!(read(r#"{"dark": true, "colours": ["red"]}"#), None);
    }

    #[test]
    fn the_blends_built_in_are_their_own() {
        let mut names: Vec<_> = READY.iter().map(|ready| ready.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), READY.len());
        assert!(READY.iter().any(|ready| ready.dark));
        assert!(READY.iter().any(|ready| !ready.dark));
        for ready in &READY {
            assert!((1..=MOST).contains(&ready.colours.len()), "{}", ready.name);
            assert!(ready.angle < 360, "{}", ready.name);
        }
    }

    #[test]
    fn a_surprise_is_a_blend_and_seldom_the_same() {
        let mut met = Vec::new();
        for seed in 0..200 {
            let blend = surprise(seed, seed % 2 == 0);
            assert!((2..=4).contains(&blend.colours.len()), "{blend:?}");
            assert!(blend.angle < 360, "{blend:?}");
            assert_eq!(blend.dark, seed % 2 == 0);
            assert_eq!(blend, surprise(seed, seed % 2 == 0), "by its seed");
            if !met.contains(&blend) {
                met.push(blend);
            }
        }
        assert!(met.len() > 190, "{}", met.len());
        assert_eq!(of_hue(0.0, 1.0, 1.0), Colour::rgb(0xff0000));
        assert_eq!(of_hue(120.0, 1.0, 1.0), Colour::rgb(0x00ff00));
        assert_eq!(of_hue(240.0, 1.0, 1.0), Colour::rgb(0x0000ff));
    }
}
