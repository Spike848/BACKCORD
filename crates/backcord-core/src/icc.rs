//! The colour profile (ICC) inside a picture, turned into the screen's
//! sRGB. A phone's photo is in Display P3 and a camera's may be in Adobe
//! RGB: shown as they come, their colours are pale.
//!
//! Only profiles made of three primaries and their curves are read, which
//! are what photos and screenshots carry. One of another kind (CMYK, grey,
//! tables), or that doesn't read, leaves the picture as it is.

use std::sync::LazyLock;

/// From a profile's XYZ, whose white is D50, to linear sRGB.
const FROM_XYZ: [[f32; 3]; 3] = [
    [3.133_856, -1.616_867, -0.490_615],
    [-0.978_768, 1.916_142, 0.033_454],
    [0.071_945, -0.228_991, 1.405_243],
];

/// How far a colour may move, of 255, for a profile to count as sRGB.
const SAME: u8 = 2;

/// The steps [`ENCODED`] has: under one level apart in the darkest colours.
const STEPS: usize = 4096;

/// Linear light as sRGB writes it.
static ENCODED: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..STEPS)
        .map(|step| {
            let light = step as f32 / (STEPS - 1) as f32;
            let value = if light <= 0.003_130_8 {
                light * 12.92
            } else {
                1.055 * light.powf(1.0 / 2.4) - 0.055
            };
            (value * 255.0).round() as u8
        })
        .collect()
});

/// What turns a profile's colours into sRGB's.
pub(crate) struct ToSrgb {
    /// Each channel's levels as linear light.
    light: [[f32; 256]; 3],
    /// Then to linear sRGB, a row for each of its channels.
    matrix: [[f32; 3]; 3],
}

impl ToSrgb {
    /// Reads `icc`; none when it's sRGB already, or not one read here.
    pub(crate) fn read(icc: &[u8]) -> Option<Self> {
        if icc.get(16..20)? != b"RGB " || icc.get(20..24)? != b"XYZ " {
            return None;
        }
        let primaries = [
            xyz(tag(icc, b"rXYZ")?)?,
            xyz(tag(icc, b"gXYZ")?)?,
            xyz(tag(icc, b"bXYZ")?)?,
        ];
        let light = [
            levels(tag(icc, b"rTRC")?)?,
            levels(tag(icc, b"gTRC")?)?,
            levels(tag(icc, b"bTRC")?)?,
        ];
        let matrix = FROM_XYZ.map(|row| {
            primaries.map(|primary| row[0] * primary[0] + row[1] * primary[1] + row[2] * primary[2])
        });
        let read = Self { light, matrix };
        // A broken one would turn a picture black or tint it whole.
        let white = read.colour([255; 3]);
        if white.iter().any(|&channel| channel < 245) {
            return None;
        }
        let levels = [0u8, 64, 128, 192, 255];
        let same = levels.iter().all(|&red| {
            levels.iter().all(|&green| {
                levels.iter().all(|&blue| {
                    let colour = [red, green, blue];
                    let made = read.colour(colour);
                    (0..3).all(|channel| made[channel].abs_diff(colour[channel]) <= SAME)
                })
            })
        });
        (!same).then_some(read)
    }

    fn colour(&self, [red, green, blue]: [u8; 3]) -> [u8; 3] {
        let light = [
            self.light[0][usize::from(red)],
            self.light[1][usize::from(green)],
            self.light[2][usize::from(blue)],
        ];
        self.matrix.map(|row| {
            let sum = row[0] * light[0] + row[1] * light[1] + row[2] * light[2];
            // A colour sRGB hasn't got takes its nearest edge.
            ENCODED[(sum.clamp(0.0, 1.0) * (STEPS - 1) as f32).round() as usize]
        })
    }

    /// Turns RGBA pixels, whose alpha isn't multiplied in, into sRGB.
    pub(crate) fn apply(&self, rgba: &mut [u8]) {
        for pixel in rgba.chunks_exact_mut(4) {
            let made = self.colour([pixel[0], pixel[1], pixel[2]]);
            pixel[..3].copy_from_slice(&made);
        }
    }
}

/// The bytes of the profile's tag named `name`.
fn tag<'a>(icc: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    let count = word(icc, 128)?.min(100) as usize;
    let entry = (0..count)
        .map(|entry| 132 + entry * 12)
        .find(|&at| icc.get(at..at + 4) == Some(&name[..]))?;
    let from = word(icc, entry + 4)? as usize;
    let length = word(icc, entry + 8)? as usize;
    icc.get(from..from.checked_add(length)?)
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

/// The number at `at` in the profile's fixed point, 16 bits after the point.
fn fixed(data: &[u8], at: usize) -> Option<f32> {
    Some(word(data, at)? as i32 as f32 / 65536.0)
}

fn xyz(data: &[u8]) -> Option<[f32; 3]> {
    if data.get(..4)? != b"XYZ " {
        return None;
    }
    Some([fixed(data, 8)?, fixed(data, 12)?, fixed(data, 16)?])
}

/// A channel's 256 levels through its curve, as linear light.
fn levels(data: &[u8]) -> Option<[f32; 256]> {
    let mut light = [0.0; 256];
    match data.get(..4)? {
        b"curv" => {
            let count = word(data, 8)? as usize;
            let points: Vec<f32> = data
                .get(12..count.checked_mul(2)?.checked_add(12)?)?
                .chunks_exact(2)
                .map(|point| f32::from(u16::from_be_bytes([point[0], point[1]])))
                .collect();
            for (level, light) in light.iter_mut().enumerate() {
                let value = level as f32 / 255.0;
                *light = match points[..] {
                    [] => value,
                    // One alone is the power, 8 bits after the point.
                    [power] => value.powf(power / 256.0),
                    _ => {
                        let at = value * (points.len() - 1) as f32;
                        let under = at as usize;
                        let over = (under + 1).min(points.len() - 1);
                        let part = at - under as f32;
                        (points[under] * (1.0 - part) + points[over] * part) / 65535.0
                    }
                };
            }
        }
        b"para" => {
            let kind = u16::from_be_bytes([*data.get(8)?, *data.get(9)?]);
            let count = match kind {
                0 => 1,
                1 => 3,
                2 => 4,
                3 => 5,
                4 => 7,
                _ => return None,
            };
            // The power, then a to f as the specification names them; those
            // the kind leaves out do nothing.
            let mut given = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            for (place, value) in given.iter_mut().enumerate().take(count) {
                *value = fixed(data, 12 + place * 4)?;
            }
            let [power, a, b, c, d, e, f] = given;
            for (level, light) in light.iter_mut().enumerate() {
                let x = level as f32 / 255.0;
                let curve = (a * x + b).max(0.0).powf(power);
                *light = match kind {
                    0 => curve,
                    1 | 2 if a * x + b >= 0.0 => curve + c,
                    1 | 2 => c,
                    _ if x >= d => curve + e,
                    _ => c * x + f,
                };
            }
        }
        _ => return None,
    }
    for light in &mut light {
        if !light.is_finite() {
            return None;
        }
        *light = light.clamp(0.0, 1.0);
    }
    Some(light)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const DISPLAY_P3: [[f32; 3]; 3] = [
        [0.515_12, 0.241_2, -0.001_05],
        [0.291_98, 0.692_25, 0.041_89],
        [0.157_1, 0.066_57, 0.784_07],
    ];
    const SRGB: [[f32; 3]; 3] = [
        [0.436_07, 0.222_49, 0.013_92],
        [0.385_15, 0.716_87, 0.097_08],
        [0.143_07, 0.060_61, 0.714_1],
    ];

    /// A profile of these primaries with sRGB's curve.
    fn profile(primaries: [[f32; 3]; 3]) -> Vec<u8> {
        let number = |value: f32| ((value * 65536.0).round() as i32).to_be_bytes();
        let mut curve = b"para\0\0\0\0\0\x03\0\0".to_vec();
        for value in [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.040_45] {
            curve.extend(number(value));
        }
        let mut tags: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();
        for (name, primary) in [b"rXYZ", b"gXYZ", b"bXYZ"].into_iter().zip(primaries) {
            let mut data = b"XYZ \0\0\0\0".to_vec();
            for value in primary {
                data.extend(number(value));
            }
            tags.push((name, data));
        }
        for name in [b"rTRC", b"gTRC", b"bTRC"] {
            tags.push((name, curve.clone()));
        }
        let mut icc = vec![0; 128];
        icc[16..24].copy_from_slice(b"RGB XYZ ");
        icc.extend((tags.len() as u32).to_be_bytes());
        let mut at = icc.len() + tags.len() * 12;
        for (name, data) in &tags {
            icc.extend(*name);
            icc.extend((at as u32).to_be_bytes());
            icc.extend((data.len() as u32).to_be_bytes());
            at += data.len();
        }
        for (_, data) in tags {
            icc.extend(data);
        }
        icc
    }

    pub(crate) fn display_p3() -> Vec<u8> {
        profile(DISPLAY_P3)
    }

    /// sRGB's pure red is (234, 51, 35) in Display P3.
    #[test]
    fn display_p3_becomes_srgb() {
        let read = ToSrgb::read(&display_p3()).expect("a wide profile");
        let mut pixels = [234, 51, 35, 90, 128, 128, 128, 255, 255, 255, 255, 0];
        read.apply(&mut pixels);
        assert!(
            pixels[0] >= 253 && pixels[1] <= 8 && pixels[2] <= 8,
            "{pixels:?}"
        );
        assert_eq!(pixels[3], 90, "the alpha stays");
        assert!(pixels[4..7].iter().all(|grey| grey.abs_diff(128) <= 1));
        assert!(pixels[8..11].iter().all(|&white| white >= 254));
    }

    #[test]
    fn srgb_is_left_as_it_is() {
        assert!(ToSrgb::read(&profile(SRGB)).is_none());
    }

    /// Cut anywhere, or with its numbers broken, it reads as none rather
    /// than panic or turn the picture black.
    #[test]
    fn a_broken_profile_is_left_out() {
        let whole = display_p3();
        for end in 0..whole.len() {
            assert!(ToSrgb::read(&whole[..end]).is_none(), "cut at {end}");
        }
        assert!(ToSrgb::read(&profile([[0.0; 3]; 3])).is_none());
        let mut far = whole;
        // The first tag's place, past the end of any file.
        far[136..144].fill(0xFF);
        assert!(ToSrgb::read(&far).is_none());
    }
}
