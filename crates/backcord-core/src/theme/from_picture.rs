//! A theme made from one picture: the few colours most of it is, and a whole
//! dark or light theme in the hue of one of them. The window moves its texts
//! till they read and shows it in the theme editor
//! (`settings/from_picture.rs` in the window's crate); see "From a picture"
//! in docs/themes.md.

use image::ImageDecoder as _;

use super::{Colour, DISCORD, DISCORD_LIGHT, Theme};
use crate::{
    decode_limits,
    dominant_colour::{hsl, rgb as from_hsl},
};

/// The most colours a picture gives to choose from.
pub const MOST_COLOURS: usize = 5;
/// The picture is looked at this small: enough for what most of it is.
const SIDE: u32 = 128;
/// The hues are told apart in this many steps round the wheel.
const HUES: usize = 24;
/// How far a pixel's channels lie apart, of 255, for it to have a hue: a
/// photo's greys are never quite grey.
const VIVID: f64 = 28.0;

/// The still picture in `bytes`; none when it isn't one, or claims more than
/// `limits` let it: `decode_limits::own` for a file of the person's own,
/// `sent` for one that may be anyone's.
pub fn open(bytes: &[u8], limits: image::Limits) -> Option<image::DynamicImage> {
    let most = limits.max_alloc.unwrap_or(u64::MAX);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    // The decoder's limits don't count the picture made from it.
    if decoder.total_bytes() > most {
        return None;
    }
    image::DynamicImage::from_decoder(decoder).ok()
}

/// The colours the picture in `bytes` mostly is, as 0xRRGGBB, the most of it
/// first and each of a hue of its own; empty for a grey picture. None when
/// it's no picture.
pub fn colours(bytes: &[u8]) -> Option<Vec<u32>> {
    let small = open(bytes, decode_limits::own())?
        .thumbnail(SIDE, SIDE)
        .into_rgba8();
    Some(main_colours(small.as_raw()))
}

/// [`colours`] of RGBA `pixels`: each pixel counts by how vivid it is
/// towards its hue, and a hue's colour is the average of its pixels.
fn main_colours(pixels: &[u8]) -> Vec<u32> {
    let mut hues = [(0.0f64, [0.0f64; 3]); HUES];
    let mut seen = 0.0;
    for pixel in pixels.chunks_exact(4).filter(|pixel| pixel[3] >= 128) {
        seen += 1.0;
        let channels = [pixel[0], pixel[1], pixel[2]].map(f64::from);
        let high = channels.iter().copied().fold(0.0, f64::max);
        let low = channels.iter().copied().fold(255.0, f64::min);
        if high - low < VIVID {
            continue;
        }
        let whole = (u32::from(pixel[0]) << 16) | (u32::from(pixel[1]) << 8) | u32::from(pixel[2]);
        let (hue, ..) = hsl(whole);
        let at = (hue / 360.0 * HUES as f64) as usize % HUES;
        let weight = (high - low) / 255.0;
        let (total, sum) = &mut hues[at];
        *total += weight;
        for (sum, channel) in sum.iter_mut().zip(channels) {
            *sum += channel * weight;
        }
    }
    let all: f64 = hues.iter().map(|(weight, _)| weight).sum();
    let mut found = Vec::new();
    // A few vivid pixels in a grey picture don't colour it.
    if all <= seen * 0.01 {
        return found;
    }
    while found.len() < MOST_COLOURS {
        let Some(at) = (0..HUES).max_by(|one, other| hues[*one].0.total_cmp(&hues[*other].0))
        else {
            break;
        };
        let (weight, sum) = hues[at];
        if weight < all * 0.04 {
            break;
        }
        found.push(sum.iter().fold(0, |colour, sum| {
            (colour << 8) | (sum / weight).round().clamp(0.0, 255.0) as u32
        }));
        // The hues beside it would give nearly the same colour again.
        for near in [at + HUES - 1, at, at + 1] {
            hues[near % HUES].0 = 0.0;
        }
    }
    found
}

/// A whole theme in the hue of `seed`, 0xRRGGBB: each ground as light as
/// Discord's dark or light theme has it, tinted, with the accent and the
/// links in the hue. Without `tint`, as for a grey picture, the grounds stay
/// Discord's greys and `seed` is the accent as it is.
pub fn theme(seed: u32, tint: bool, dark: bool) -> Theme {
    let mut theme = if dark { DISCORD } else { DISCORD_LIGHT };
    let (hue, saturation, _) = hsl(seed);
    let vivid = saturation.clamp(0.5, 0.85);
    let accent = match (tint, dark) {
        (false, _) => seed & 0xff_ffff,
        (true, true) => from_hsl(hue, vivid, 0.58),
        (true, false) => from_hsl(hue, vivid, 0.45),
    };
    let (_, full, lightness) = hsl(accent);
    theme.accent = Colour::rgb(accent);
    theme.accent_hover = Colour::rgb(from_hsl(hue, full, lightness * 0.85));
    theme.accent_soft = Colour::rgba((accent << 8) | if dark { 0x3d } else { 0x26 });
    if !tint {
        return theme;
    }
    theme.link = Colour::rgb(from_hsl(hue, vivid, if dark { 0.7 } else { 0.36 }));
    theme.mention = theme.link;
    let toned = |colour: &mut Colour, saturation: f64| {
        let toned = from_hsl(hue, saturation, hsl(colour.rgb_part()).2);
        *colour = Colour::rgba((toned << 8) | u32::from(colour.alpha()));
    };
    let deep = saturation.clamp(0.3, 1.0) * if dark { 0.35 } else { 0.5 };
    for ground in [
        &mut theme.rail,
        &mut theme.sidebar,
        &mut theme.panel,
        &mut theme.chat,
        &mut theme.stage,
        &mut theme.raised,
        &mut theme.field,
        &mut theme.sunken,
        &mut theme.hover,
        &mut theme.active,
        &mut theme.row_hover,
        &mut theme.line,
        &mut theme.edge,
        &mut theme.outline,
        &mut theme.outline_chat,
        &mut theme.outline_field,
        &mut theme.button_default,
        &mut theme.button_default_hover,
        &mut theme.reply_spine,
        &mut theme.tooltip,
        &mut theme.avatar,
    ] {
        toned(ground, deep);
    }
    for ink in [
        &mut theme.text,
        &mut theme.secondary,
        &mut theme.muted,
        &mut theme.faint,
    ] {
        toned(ink, 0.12);
    }
    theme
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG of stripes, each a colour and its share.
    fn png(stripes: &[([u8; 3], u32)]) -> Vec<u8> {
        let tall: u32 = stripes.iter().map(|(_, share)| share).sum();
        let mut rows = stripes
            .iter()
            .flat_map(|&([r, g, b], share)| std::iter::repeat_n([r, g, b, 255], share as usize));
        let mut picture = image::RgbaImage::new(32, tall);
        for y in 0..tall {
            let colour = rows.next().expect("a row");
            for x in 0..32 {
                picture.put_pixel(x, y, image::Rgba(colour));
            }
        }
        let mut bytes = Vec::new();
        picture
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("a PNG");
        bytes
    }

    #[test]
    fn a_picture_gives_the_hues_most_of_it_is_the_most_first() {
        let found = colours(&png(&[
            ([20, 60, 200], 60),
            ([210, 40, 30], 25),
            ([120, 120, 122], 40),
        ]))
        .expect("a picture");
        assert_eq!(found.len(), 2, "{found:06x?}");
        assert!(found[0] & 0xff > 150 && found[0] >> 16 < 80, "blue first");
        assert!(found[1] >> 16 > 150 && found[1] & 0xff < 80, "then red");
    }

    #[test]
    fn a_grey_picture_has_no_hue_and_a_file_that_is_none_is_refused() {
        let grey = png(&[([30, 30, 30], 20), ([200, 201, 203], 20)]);
        assert_eq!(colours(&grey), Some(Vec::new()));
        assert_eq!(colours(b"not a picture"), None);
        assert_eq!(colours(&grey[..40]), None, "cut short");
    }

    /// One's own may be larger than one anyone sent.
    #[test]
    fn a_picture_past_its_limits_is_refused() {
        let mut long = Vec::new();
        image::RgbaImage::new(decode_limits::SIDE + 1, 1)
            .write_to(
                &mut std::io::Cursor::new(&mut long),
                image::ImageFormat::Png,
            )
            .expect("a PNG");
        assert!(open(&long, decode_limits::own()).is_some());
        assert!(open(&long, decode_limits::sent()).is_none());
    }

    /// Every ground keeps how light it was, so what tells one from another
    /// stays; the hue is the picture's.
    #[test]
    fn a_theme_keeps_the_grounds_apart_and_takes_the_hue() {
        for (dark, base) in [(true, DISCORD), (false, DISCORD_LIGHT)] {
            let made = theme(0x14_3c_c8, true, dark);
            assert_eq!(made.dark, dark);
            for (now, before) in [
                (made.chat, base.chat),
                (made.rail, base.rail),
                (made.active, base.active),
            ] {
                let (now, before) = (hsl(now.rgb_part()), hsl(before.rgb_part()));
                assert!((now.2 - before.2).abs() < 0.01, "as light");
            }
            assert_ne!(made.chat, base.chat, "tinted");
            assert!((hsl(made.accent.rgb_part()).0 - 226.7).abs() < 4.0);
        }
        let grey = theme(0xff_7a_00, false, true);
        assert_eq!(grey.chat, DISCORD.chat);
        assert_eq!(grey.accent, Colour::rgb(0xff_7a_00));
    }
}
