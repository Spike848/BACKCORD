//! The colours a picture gives what's around it, as Discord does: the one
//! that stands out most, which a profile without a banner, accent or theme
//! tints its banner with ([`dominant`]), and the one most of it is, which
//! a call's tile without a camera takes from the person's avatar
//! ([`common`]). No toolkit in it: the window gives it pictures in either
//! byte order.

/// The order of a pixel's bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Rgba,
    /// tiny-skia's, which the window keeps pictures in on the CPU.
    Bgra,
}

/// The colour that stands out most in `pixels`, four bytes each, as
/// 0xRRGGBB: the average of its opaque pixels, each counted by how
/// saturated it is, so a vivid avatar on a grey background gives its vivid
/// colour. A grey picture gives its plain average. None for a picture with
/// no opaque pixel.
pub fn dominant(pixels: &[u8], order: Order) -> Option<u32> {
    // About 1000 samples are enough for an average.
    let step = (pixels.len() / 4 / 1024).max(1);
    let (mut total, mut sum, mut count) = (0.0f64, [0.0f64; 3], 0.0f64);
    for pixel in pixels.chunks_exact(4).step_by(step) {
        if pixel[3] < 128 {
            continue;
        }
        let [r, g, b] = match order {
            Order::Rgba => [pixel[0], pixel[1], pixel[2]],
            Order::Bgra => [pixel[2], pixel[1], pixel[0]],
        };
        let channels = [f64::from(r), f64::from(g), f64::from(b)];
        let high = channels.iter().copied().fold(0.0, f64::max);
        let low = channels.iter().copied().fold(255.0, f64::min);
        // Saturation, with a floor so that grey pictures still average.
        let weight = (high - low) / 255.0 + 0.02;
        for (at, channel) in channels.iter().enumerate() {
            sum[at] += channel * weight;
        }
        total += weight;
        count += 1.0;
    }
    if count == 0.0 {
        return None;
    }
    let mut color = 0u32;
    for sum in sum {
        color = (color << 8) | (sum / total).round().clamp(0.0, 255.0) as u32;
    }
    Some(color)
}

/// How light [`common`]'s colour may be, as HSL's lightness, as Phoenix's
/// tiles are measured beside it in the same call: a black avatar's tile
/// #212121, so it still shows on the black stage, and a white one's no
/// lighter than about #e5e5e5.
const TILE_LIGHTNESS: (f64, f64) = (0.13, 0.90);

/// The colour a call's tile without a camera takes from the person's avatar,
/// as Discord's Phoenix client paints it, four bytes each, as 0xRRGGBB: the
/// colour most of the avatar is. Its opaque pixels go into 64 boxes, four
/// steps of each of red, green and blue; the box holding the most gives its
/// pixels' average, made lighter or darker into [`TILE_LIGHTNESS`]. Side by
/// side with Phoenix in one call, a black and white avatar mostly black gave
/// its #212121 and a white one with a blue sign its near white, where the
/// plain average gave a mid grey and a mid blue. None for a picture with no
/// opaque pixel.
pub fn common(pixels: &[u8], order: Order) -> Option<u32> {
    // About 4000 samples: an avatar's 128 px by 128 come at a quarter.
    let step = (pixels.len() / 4 / 4096).max(1);
    let mut boxes = [(0u32, [0u32; 3]); 64];
    for pixel in pixels.chunks_exact(4).step_by(step) {
        // Its edge's half-seen pixels left out: tiny-skia's are darkened
        // by how see-through they are.
        if pixel[3] < 224 {
            continue;
        }
        let [r, g, b] = match order {
            Order::Rgba => [pixel[0], pixel[1], pixel[2]],
            Order::Bgra => [pixel[2], pixel[1], pixel[0]],
        };
        let at = usize::from(r >> 6) * 16 + usize::from(g >> 6) * 4 + usize::from(b >> 6);
        let (count, sum) = &mut boxes[at];
        *count += 1;
        for (sum, channel) in sum.iter_mut().zip([r, g, b]) {
            *sum += u32::from(channel);
        }
    }
    let (count, sum) = boxes.iter().max_by_key(|(count, _)| *count)?;
    if *count == 0 {
        return None;
    }
    let channels = sum.map(|sum| f64::from(sum) / f64::from(*count));
    Some(within(channels, TILE_LIGHTNESS))
}

/// `channels` as 0xRRGGBB, mixed toward white or black, which moves HSL's
/// lightness in a line, until it lies between `darkest` and `lightest`.
fn within(mut channels: [f64; 3], (darkest, lightest): (f64, f64)) -> u32 {
    let high = channels.iter().copied().fold(0.0, f64::max) / 255.0;
    let low = channels.iter().copied().fold(255.0, f64::min) / 255.0;
    let lightness = (high + low) / 2.0;
    if lightness < darkest {
        let toward = (darkest - lightness) / (1.0 - lightness);
        channels = channels.map(|channel| channel + (255.0 - channel) * toward);
    } else if lightness > lightest {
        let keep = lightest / lightness;
        channels = channels.map(|channel| channel * keep);
    }
    channels.iter().fold(0, |color, channel| {
        (color << 8) | channel.round().clamp(0.0, 255.0) as u32
    })
}

/// A profile theme's two colours as Phoenix runs them down a call's tile:
/// much darker than the profile shows them, measured beside Phoenix in one
/// call. Each keeps its hue; its saturation goes no higher than 81% and its
/// lightness becomes 2% plus half of it, at most 16.6%. The foot then takes
/// a tenth of the top, so a black second colour still ends in the first
/// one's shade: Phoenix runs a red #fe2600 on black from #4d1208 to #080100
/// and a purple #27132e on black from #190c1f to #04020b, which this gives
/// to within a few steps.
pub fn tile_theme(top: u32, foot: u32) -> (u32, u32) {
    let shaded = |colour: u32, lift: f64| {
        let (hue, saturation, lightness) = hsl(colour);
        rgb(
            hue,
            saturation.min(0.81),
            (lift + lightness * 0.5).min(0.166),
        )
    };
    let top = shaded(top, 0.02);
    let foot = shaded(foot, 0.02);
    let channel = |colour: u32, at: u32| f64::from((colour >> at) & 0xff);
    let foot = [16, 8, 0].iter().fold(0, |mixed, &at| {
        let value = channel(foot, at) * 0.9 + channel(top, at) * 0.1;
        (mixed << 8) | value.round().clamp(0.0, 255.0) as u32
    });
    (top, foot)
}

/// A colour lit as neon, as the ring of someone speaking in their profile
/// colours: its hue kept, saturated to at least 75% unless it is a grey,
/// its lightness between 55% and 70%, so a dark tile's colour or a profile
/// theme's near-black still glows, and the ring shows on the tile of the
/// same colour.
pub fn neon(colour: u32) -> u32 {
    let (hue, saturation, lightness) = hsl(colour);
    let saturation = if saturation < 0.05 {
        saturation
    } else {
        saturation.max(0.75)
    };
    rgb(hue, saturation, lightness.clamp(0.55, 0.7))
}

/// 0xRRGGBB as HSL: hue in degrees, saturation and lightness from 0 to 1.
pub(crate) fn hsl(colour: u32) -> (f64, f64, f64) {
    let [r, g, b] = [16, 8, 0].map(|at| f64::from((colour >> at) & 0xff) / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (high + low) / 2.0;
    let span = high - low;
    if span == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let saturation = span / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if high == r {
        60.0 * ((g - b) / span).rem_euclid(6.0)
    } else if high == g {
        60.0 * ((b - r) / span + 2.0)
    } else {
        60.0 * ((r - g) / span + 4.0)
    };
    (hue, saturation, lightness)
}

/// HSL back to 0xRRGGBB.
pub(crate) fn rgb(hue: f64, saturation: f64, lightness: f64) -> u32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let side = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
    let base = lightness - chroma / 2.0;
    let (r, g, b) = match (hue / 60.0) as u32 {
        0 => (chroma, side, 0.0),
        1 => (side, chroma, 0.0),
        2 => (0.0, chroma, side),
        3 => (0.0, side, chroma),
        4 => (side, 0.0, chroma),
        _ => (chroma, 0.0, side),
    };
    [r, g, b].iter().fold(0, |colour, channel| {
        (colour << 8) | ((channel + base) * 255.0).round().clamp(0.0, 255.0) as u32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(colours: &[([u8; 3], usize)]) -> Vec<u8> {
        colours
            .iter()
            .flat_map(|&([r, g, b], count)| std::iter::repeat_n([r, g, b, 255], count))
            .flatten()
            .collect()
    }

    /// A halo keeps its colour's hue, lit: a dark green glows green, a
    /// near-black red red, a grey stays grey, a bright red stays as it is
    /// but for a touch of light.
    #[test]
    fn a_neon_halo_keeps_the_hue_and_lights_it() {
        let channels = |colour: u32| [16, 8, 0].map(|at| (colour >> at) & 0xff);
        let [r, g, b] = channels(neon(0x003300));
        assert!(g > 200 && r < 80 && b < 80, "{r} {g} {b}");
        let [r, g, b] = channels(neon(0x060100));
        assert!(r > 200 && r > g + 100 && b < 60, "{r} {g} {b}");
        assert_eq!(neon(0x202020), 0x8c8c8c);
        assert_eq!(neon(0xff0000), 0xff1a1a);
    }

    /// The two avatars measured beside Phoenix: one mostly black with white
    /// gives its #212121, one mostly white with a blue sign a near white, in
    /// either byte order; a see-through one nothing.
    #[test]
    fn the_tile_colour_is_what_most_of_the_avatar_is() {
        let skull = picture(&[([0x0d; 3], 450), ([0xc7; 3], 180), ([0x3d; 3], 160)]);
        assert_eq!(common(&skull, Order::Rgba), Some(0x212121));
        let sign = picture(&[([0xfd, 0xfe, 0xfe], 430), ([0x08, 0x88, 0xfd], 340)]);
        let white = common(&sign, Order::Rgba).unwrap();
        assert!(white >> 16 > 0xd8 && white >> 16 < 0xec, "{white:06x}");
        let bgra: Vec<u8> = sign
            .chunks(4)
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
            .collect();
        assert_eq!(common(&bgra, Order::Bgra), Some(white));
        assert_eq!(common(&[0; 64], Order::Rgba), None, "see-through");
    }

    /// A profile theme on a tile, as measured beside Phoenix: a red on
    /// black and a dark purple on black.
    #[test]
    fn a_theme_runs_down_its_tile_darkened_as_phoenix_does() {
        let near = |got: u32, want: u32| {
            [16, 8, 0]
                .iter()
                .all(|&at| ((got >> at) & 0xff).abs_diff((want >> at) & 0xff) <= 6)
        };
        let (top, foot) = tile_theme(0xfe2600, 0x000000);
        assert!(near(top, 0x4d1208), "{top:06x}");
        assert!(near(foot, 0x080100), "{foot:06x}");
        let (top, foot) = tile_theme(0x27132e, 0x000002);
        assert!(near(top, 0x190c1f), "{top:06x}");
        assert!(near(foot, 0x04020b), "{foot:06x}");
    }

    #[test]
    fn a_vivid_colour_on_grey_wins_in_either_order() {
        let mut rgba = Vec::new();
        for at in 0..1024 {
            rgba.extend(if at % 8 == 0 {
                [200, 20, 20, 255]
            } else {
                [120, 120, 120, 255]
            });
        }
        let color = dominant(&rgba, Order::Rgba).unwrap();
        let (red, green) = ((color >> 16) & 0xff, (color >> 8) & 0xff);
        assert!(red > 150 && green < 90, "{color:06x}");
        let bgra: Vec<u8> = rgba
            .chunks(4)
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
            .collect();
        assert_eq!(dominant(&bgra, Order::Bgra), Some(color));
        assert_eq!(dominant(&[0; 64], Order::Rgba), None, "see-through");
    }
}
