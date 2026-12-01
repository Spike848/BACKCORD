//! The colours a picture gives what's around it, as Discord does: the one
//! that stands out most, which a profile without a banner, accent or theme
//! tints its banner with ([`dominant`]), and the one it makes as a whole,
//! which a call's tile without a camera takes from the person's avatar
//! ([`average`]). No toolkit in it: the window gives it pictures in either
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

/// How light [`average`]'s colour may be, as HSL's lightness: no darker
/// than Phoenix's tile of a black avatar, so the tile still shows on the
/// black stage, and no lighter than its tile of a white one, so the white
/// avatar shows on it.
const AVERAGE_LIGHTNESS: (f64, f64) = (0.12, 0.72);

/// The colour `pixels` make as a whole, four bytes each, as 0xRRGGBB, as
/// Discord's Phoenix client tints a call's tile without a camera from the
/// person's avatar: the plain average of its opaque pixels, made lighter or
/// darker into [`AVERAGE_LIGHTNESS`]. So a beige figure on a dark ground
/// gives a warm brown, a red one on black a dark red: what the avatar looks
/// like from afar, neither the vivid colour [`dominant`] gives nor the
/// darkness of its background. None for a picture with no opaque pixel.
pub fn average(pixels: &[u8], order: Order) -> Option<u32> {
    // About 4000 samples: an avatar's 128 px by 128 come at a quarter.
    let step = (pixels.len() / 4 / 4096).max(1);
    let (mut count, mut sum) = (0u32, [0u32; 3]);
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
        count += 1;
        for (sum, channel) in sum.iter_mut().zip([r, g, b]) {
            *sum += u32::from(channel);
        }
    }
    if count == 0 {
        return None;
    }
    let mut channels = sum.map(|sum| f64::from(sum) / f64::from(count));
    let high = channels.iter().copied().fold(0.0, f64::max) / 255.0;
    let low = channels.iter().copied().fold(255.0, f64::min) / 255.0;
    let lightness = (high + low) / 2.0;
    let (darkest, lightest) = AVERAGE_LIGHTNESS;
    // Mixed toward white or black, which moves the lightness in a line.
    if lightness < darkest {
        let toward = (darkest - lightness) / (1.0 - lightness);
        channels = channels.map(|channel| channel + (255.0 - channel) * toward);
    } else if lightness > lightest {
        let keep = lightest / lightness;
        channels = channels.map(|channel| channel * keep);
    }
    Some(channels.iter().fold(0, |color, channel| {
        (color << 8) | channel.round().clamp(0.0, 255.0) as u32
    }))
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

    /// The avatar as a whole, as Phoenix's tiles take it: a beige figure on
    /// a dark ground gives the brown they make together, a red one on
    /// black a dark red rather than the black most of it is, in either
    /// byte order.
    #[test]
    fn the_average_colour_is_the_avatar_as_a_whole() {
        let rgba = picture(&[([0x9e, 0x86, 0x6e], 3000), ([0x10, 0x10, 0x10], 1000)]);
        assert_eq!(average(&rgba, Order::Rgba), Some(0x7b6957));
        let bgra: Vec<u8> = rgba
            .chunks(4)
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
            .collect();
        assert_eq!(average(&bgra, Order::Bgra), Some(0x7b6957));
        let fire = picture(&[([0xd8, 0x40, 0x10], 1000), ([0x08, 0x02, 0x02], 3000)]);
        let red = average(&fire, Order::Rgba).unwrap();
        let channels = [red >> 16, (red >> 8) & 0xff, red & 0xff];
        assert!(
            channels[0] > 3 * channels[1] && channels[0] > 0x30,
            "{red:06x}"
        );
        // A light grey avatar, as Phoenix's tile of one.
        let grey = picture(&[([0xb2, 0xb1, 0xac], 100)]);
        assert_eq!(average(&grey, Order::Rgba), Some(0xb2b1ac));
        assert_eq!(average(&[0; 64], Order::Rgba), None, "see-through");
    }

    /// A black avatar still makes a tile that shows on the black stage, a
    /// white one a tile it shows on.
    #[test]
    fn the_average_colour_stays_within_its_lightness() {
        let lightness = |color: u32| {
            let channels = [color >> 16, (color >> 8) & 0xff, color & 0xff];
            let high = channels.into_iter().max().unwrap_or(0) as f64 / 255.0;
            let low = channels.into_iter().min().unwrap_or(0) as f64 / 255.0;
            (high + low) / 2.0
        };
        let black = average(&picture(&[([0x10, 0x0e, 0x13], 100)]), Order::Rgba).unwrap();
        assert!((lightness(black) - 0.12).abs() < 0.01, "{black:06x}");
        assert!(black & 0xff > black >> 16, "keeps its hue: {black:06x}");
        let white = average(&picture(&[([255, 255, 255], 100)]), Order::Rgba).unwrap();
        assert!((lightness(white) - 0.72).abs() < 0.01, "{white:06x}");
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
