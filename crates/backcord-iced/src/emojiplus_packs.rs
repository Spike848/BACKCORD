//! Emoji Packs' font: the window draws every emoji from one font of the
//! family `fonts::TWEMOJI`, colour bitmaps at a strike of its own
//! (`emoji_font_tables.rs`), so another emoji set is shown by making that
//! font again of the set's pictures. A set that is a font (Noto Color Emoji,
//! OpenMoji, the system's, one of the person's) is drawn glyph by glyph
//! with swash, which draws colour bitmaps (CBDT, sbix) and coloured layers
//! (COLR version 0) and neither COLR version 1's gradients nor SVG; a set
//! of pictures is taken as it is. An emoji the set lacks keeps Twemoji's
//! picture, so nothing the window draws today goes missing.

use std::collections::{HashMap, HashSet};

use backcord_core::emoji::table as emojis;
use iced::advanced::graphics::text::cosmic_text;

use crate::{emoji_font_tables as tables, fonts::TWEMOJI};

/// A picture's side in the font, without its margin.
pub const SIDE: u32 = 72;
/// With the margin: the strike's bitmaps.
const CELL: u32 = SIDE + 2 * tables::TWEMOJI_MARGIN;
/// How wide a face such as 😀 is drawn from a font: Twemoji's fill their
/// 72 pixels.
const FACE: f32 = 70.0;

/// What a set comes as.
pub enum Source {
    /// A colour emoji font's bytes.
    Font(Vec<u8>),
    /// Each emoji with its picture, [`SIDE`] square, straight RGBA.
    Pictures(Vec<(String, Vec<u8>)>),
}

/// Every emoji the font is given a picture for: Unicode's, in each skin
/// tone, and the tones and flag letters alone, which Twemoji draws too.
fn every_emoji() -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for emoji in emojis::iter() {
        match emojis::skin_tones(emoji) {
            Some(tones) => all.extend(tones.map(|tone| tone.as_str().to_owned())),
            None => all.push(emoji.as_str().to_owned()),
        }
    }
    all.extend(('\u{1F3FB}'..='\u{1F3FF}').map(String::from));
    all.extend(('\u{1F1E6}'..='\u{1F1FF}').map(String::from));
    let mut seen = HashSet::new();
    all.retain(|emoji| seen.insert(emoji.clone()));
    all
}

fn unselected(emoji: &str) -> String {
    emoji.chars().filter(|c| *c != '\u{FE0F}').collect()
}

/// Draws emoji from the fonts of a font system of its own.
struct Drawer {
    system: cosmic_text::FontSystem,
    cache: cosmic_text::SwashCache,
}

impl Drawer {
    fn new(fonts: Vec<Vec<u8>>, twemoji: &'static [u8]) -> (Self, Option<String>) {
        let mut db = cosmic_text::fontdb::Database::new();
        let mut family = None;
        for font in fonts {
            let ids = db.load_font_source(cosmic_text::fontdb::Source::Binary(
                std::sync::Arc::new(font),
            ));
            if family.is_none() {
                family = ids
                    .first()
                    .and_then(|id| db.face(*id))
                    .and_then(|info| info.families.first())
                    .map(|(name, _)| name.clone());
            }
        }
        if !twemoji.is_empty() {
            db.load_font_source(cosmic_text::fontdb::Source::Binary(std::sync::Arc::new(
                twemoji,
            )));
        }
        let system = cosmic_text::FontSystem::new_with_locale_and_db("en-US".into(), db);
        (
            Self {
                system,
                cache: cosmic_text::SwashCache::new(),
            },
            family.filter(|family| family != TWEMOJI),
        )
    }

    /// `emoji` as `family` draws it at `size`, when it has one colour glyph
    /// for it: the picture's width and height and its straight RGBA.
    fn draw(&mut self, family: &str, emoji: &str, size: f32) -> Option<(u32, u32, Vec<u8>)> {
        let system = &mut self.system;
        let mut buffer = cosmic_text::Buffer::new(system, cosmic_text::Metrics::new(size, size));
        let attrs = cosmic_text::Attrs::new().family(cosmic_text::Family::Name(family));
        buffer.set_text(system, emoji, &attrs, cosmic_text::Shaping::Advanced, None);
        buffer.shape_until_scroll(system, false);
        let glyph = {
            let run = buffer.layout_runs().next()?;
            // Selectors and joiners shape to nothing; what's left is the
            // one glyph that draws the emoji.
            let mut drawn = run.glyphs.iter().filter(|glyph| glyph.w > 0.0);
            let glyph = drawn.next()?.clone();
            if drawn.next().is_some() || glyph.glyph_id == 0 {
                return None;
            }
            glyph
        };
        let own = system
            .db()
            .face(glyph.font_id)
            .is_some_and(|face| face.families.iter().any(|(name, _)| name == family));
        if !own {
            return None;
        }
        let image = self
            .cache
            .get_image_uncached(system, glyph.physical((0.0, 0.0), 1.0).cache_key)?;
        let (width, height) = (image.placement.width, image.placement.height);
        if width == 0 || height == 0 || !matches!(image.content, cosmic_text::SwashContent::Color) {
            return None;
        }
        (image.data.len() == (width * height * 4) as usize).then_some((width, height, image.data))
    }
}

/// The part of a picture that isn't clear: its left, top, width and height.
fn inked(width: u32, height: u32, rgba: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for y in 0..height {
        for x in 0..width {
            if rgba[((y * width + x) * 4 + 3) as usize] > 8 {
                left = left.min(x);
                right = right.max(x + 1);
                top = top.min(y);
                bottom = bottom.max(y + 1);
            }
        }
    }
    (right > left && bottom > top).then(|| (left, top, right - left, bottom - top))
}

/// A glyph's picture in the font's cell: what of it isn't clear, shrunk to
/// fit [`SIDE`] when larger, in the middle.
fn celled(width: u32, height: u32, rgba: Vec<u8>) -> Option<image::RgbaImage> {
    let (left, top, ink_width, ink_height) = inked(width, height, &rgba)?;
    let picture = image::RgbaImage::from_raw(width, height, rgba)?;
    let mut cut = image::imageops::crop_imm(&picture, left, top, ink_width, ink_height).to_image();
    if ink_width > SIDE || ink_height > SIDE {
        // Shrunk premultiplied, so clear pixels' colour doesn't rim it.
        for pixel in cut.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            for channel in 0..3 {
                pixel[channel] = ((u16::from(pixel[channel]) * alpha + 127) / 255) as u8;
            }
        }
        let scale = (SIDE as f32 / ink_width as f32).min(SIDE as f32 / ink_height as f32);
        let fit = |side: u32| ((side as f32 * scale).round() as u32).clamp(1, SIDE);
        cut = image::imageops::resize(
            &cut,
            fit(ink_width),
            fit(ink_height),
            image::imageops::FilterType::Triangle,
        );
        for pixel in cut.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            if alpha == 0 {
                pixel.0 = [0; 4];
                continue;
            }
            for channel in 0..3 {
                pixel[channel] =
                    ((u16::from(pixel[channel]) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    let mut cell = image::RgbaImage::new(CELL, CELL);
    image::imageops::replace(
        &mut cell,
        &cut,
        i64::from((CELL - cut.width()) / 2),
        i64::from((CELL - cut.height()) / 2),
    );
    Some(cell)
}

/// The 8-bit set's grid: 18 squares a side, 4 of the picture's pixels
/// each, so its 72 come out whole.
const PIXEL_GRID: u32 = 18;
/// Each colour channel's steps in the 8-bit set: 8, a 3-bit channel's.
const PIXEL_STEPS: u32 = 8;

/// A set built in, made of Twemoji's after a theme's era.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    /// 8-bit: squares of few colours (Terminal's).
    Pixel,
    /// Y2K: pastel pixel stickers with a violet outline.
    Y2k,
    /// Frutiger Aero: brighter, with a glossy shine over the top.
    Aero,
    /// Windows XP: a dark outline and a drop shadow, as 2001's icons.
    Xp,
    /// Windows 7: a halo of sky-blue glass and a softer shine.
    Seven,
}

impl Style {
    pub const ALL: [Style; 5] = [
        Style::Pixel,
        Style::Y2k,
        Style::Aero,
        Style::Xp,
        Style::Seven,
    ];

    /// Its key in Emoji Packs' choice and its font's file.
    pub fn key(self) -> &'static str {
        match self {
            Style::Pixel => "8bit",
            Style::Y2k => "y2k",
            Style::Aero => "aero",
            Style::Xp => "xp",
            Style::Seven => "seven",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Style::ALL.into_iter().find(|style| style.key() == key)
    }
}

/// A set built in: each of `twemoji`'s emoji redrawn in `style`, at
/// [`SIDE`] square.
pub fn styled(style: Style, twemoji: &'static [u8]) -> Vec<(String, Vec<u8>)> {
    let (mut drawer, _) = Drawer::new(Vec::new(), twemoji);
    let margin = tables::TWEMOJI_MARGIN;
    let mut out = Vec::new();
    for emoji in every_emoji() {
        let Some(cell) = drawer
            .draw(TWEMOJI, &emoji, f32::from(tables::TWEMOJI.ppem))
            .filter(|(width, height, _)| (*width, *height) == (CELL, CELL))
            .and_then(|(_, _, rgba)| image::RgbaImage::from_raw(CELL, CELL, rgba))
        else {
            continue;
        };
        let picture = image::imageops::crop_imm(&cell, margin, margin, SIDE, SIDE).to_image();
        out.push((emoji, restyle(style, &picture).into_raw()));
    }
    out
}

/// `picture` ([`SIDE`] square) in `style`.
fn restyle(style: Style, picture: &image::RgbaImage) -> image::RgbaImage {
    match style {
        Style::Pixel => pixelate(picture, PIXEL_GRID, PIXEL_STEPS),
        // A glitter sticker of 2000: pastel pixels with a holographic
        // sheen, cut out in white with a violet line, and a sparkle.
        Style::Y2k => {
            // A grid that divides the square, so no edge is cut off.
            let mut made = pixelate(&shrunk(picture, 54), 24, 12);
            tint(&mut made, |[r, g, b]| {
                // Pastel: a third of the way to white, a little pink.
                let pastel = |c: u8, lift: f32| (f32::from(c) * 0.7 + lift).min(255.0) as u8;
                [pastel(r, 84.0), pastel(g, 72.0), pastel(b, 88.0)]
            });
            iridescent(&mut made, 0.32);
            let made = outline(&made, 3, [0xff, 0xff, 0xff, 255], 128);
            let mut made = outline(&made, 2, [0x7a, 0x4b, 0xd8, 255], 128);
            sparkle(&mut made, (SIDE as f32 - 13.0, 12.0), 10.0);
            made
        }
        // Glossy and bright: colours pushed, lit from above, a wide shine
        // over the top half and a soft white glow.
        Style::Aero => {
            let mut made = shrunk(picture, 62);
            tint(&mut made, |rgb| saturated(rgb, 1.35));
            lit(&mut made, 0.18, 0.08);
            shine(&mut made, (36.0, 22.0), (29.0, 17.0), 0.8);
            over(&halo(&made, 4, [0xff, 0xff, 0xff], 0.6), &made)
        }
        // 2001's icons: rich colours lit from the top left, a dark navy
        // outline and a hard drop shadow.
        Style::Xp => {
            let mut made = shrunk(picture, 58);
            tint(&mut made, |rgb| saturated(rgb, 1.3));
            lit(&mut made, 0.25, 0.28);
            let made = outline(&made, 2, [0x0a, 0x24, 0x6a, 255], 110);
            over(&shadow(&made, (4, 4), 0.55), &made)
        }
        // Glass: a sheen across the top, a thin light rim and a wide
        // sky-blue glow.
        Style::Seven => {
            let mut made = shrunk(picture, 56);
            shine(&mut made, (36.0, 20.0), (30.0, 12.0), 0.55);
            let made = outline(&made, 1, [0xe8, 0xf6, 0xff, 200], 110);
            over(&halo(&made, 7, [0x6c, 0xbc, 0xff], 0.75), &made)
        }
    }
}

/// Lit from above: lighter by `top` at the drawing's top, darker by
/// `bottom` at its foot.
fn lit(picture: &mut image::RgbaImage, top: f32, bottom: f32) {
    let side = SIDE as f32;
    for (_, y, pixel) in picture.enumerate_pixels_mut() {
        if pixel[3] == 0 {
            continue;
        }
        let t = (y as f32 + 0.5) / side;
        for channel in 0..3 {
            let c = f32::from(pixel[channel]);
            let c = if t < 0.5 {
                c + (255.0 - c) * top * (0.5 - t) * 2.0
            } else {
                c * (1.0 - bottom * (t - 0.5) * 2.0)
            };
            pixel[channel] = c.round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// A holographic sheen: bands of pink, cyan and yellow running
/// diagonally over the drawing, `strength` at most.
fn iridescent(picture: &mut image::RgbaImage, strength: f32) {
    const BANDS: [[f32; 3]; 3] = [
        [255.0, 150.0, 230.0],
        [140.0, 240.0, 255.0],
        [255.0, 245.0, 160.0],
    ];
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        if pixel[3] == 0 {
            continue;
        }
        let along = (x as f32 + y as f32) / 18.0;
        let at = along.rem_euclid(3.0);
        let (from, to) = (at.floor() as usize % 3, (at.floor() as usize + 1) % 3);
        let t = at.fract();
        for channel in 0..3 {
            let band = BANDS[from][channel] + (BANDS[to][channel] - BANDS[from][channel]) * t;
            let c = f32::from(pixel[channel]);
            pixel[channel] = (c + (band - c) * strength).round() as u8;
        }
    }
}

/// A four-point white sparkle at `centre`, its arms `size` long.
fn sparkle(picture: &mut image::RgbaImage, centre: (f32, f32), size: f32) {
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 + 0.5 - centre.0, y as f32 + 0.5 - centre.1);
        let arm = |along: f32, across: f32| {
            (1.0 - along.abs() / size).max(0.0) * (1.0 - across.abs() / (size * 0.16)).max(0.0)
        };
        let core = (1.0 - (dx * dx + dy * dy).sqrt() / (size * 0.3)).max(0.0);
        let amount = arm(dx, dy).max(arm(dy, dx)).max(core).min(1.0);
        if amount <= 0.0 {
            continue;
        }
        let a = f32::from(pixel[3]) / 255.0;
        let alpha = amount + a * (1.0 - amount);
        for channel in 0..3 {
            let c = f32::from(pixel[channel]) * a * (1.0 - amount) + 255.0 * amount;
            pixel[channel] = (c / alpha.max(f32::EPSILON)).round().min(255.0) as u8;
        }
        pixel[3] = (alpha * 255.0).round() as u8;
    }
}

/// `picture` made `side` square in the middle of a [`SIDE`] one, shrunk
/// premultiplied so clear pixels' colour doesn't rim it.
fn shrunk(picture: &image::RgbaImage, side: u32) -> image::RgbaImage {
    let mut pre = picture.clone();
    for pixel in pre.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in 0..3 {
            pixel[channel] = ((u16::from(pixel[channel]) * alpha + 127) / 255) as u8;
        }
    }
    let mut small =
        image::imageops::resize(&pre, side, side, image::imageops::FilterType::Triangle);
    for pixel in small.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 {
            pixel.0 = [0; 4];
            continue;
        }
        for channel in 0..3 {
            pixel[channel] = ((u16::from(pixel[channel]) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
    let mut out = image::RgbaImage::new(SIDE, SIDE);
    let at = i64::from((SIDE - side) / 2);
    image::imageops::replace(&mut out, &small, at, at);
    out
}

/// Each drawn pixel's colour through `change`.
fn tint(picture: &mut image::RgbaImage, change: impl Fn([u8; 3]) -> [u8; 3]) {
    for pixel in picture.pixels_mut() {
        if pixel[3] > 0 {
            let [r, g, b] = change([pixel[0], pixel[1], pixel[2]]);
            pixel.0 = [r, g, b, pixel[3]];
        }
    }
}

/// A colour `by` times as far from its grey.
fn saturated([r, g, b]: [u8; 3], by: f32) -> [u8; 3] {
    let grey = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    let push = |c: u8| {
        (grey + (f32::from(c) - grey) * by)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [push(r), push(g), push(b)]
}

/// A glossy shine: white over the drawing in an ellipse at `centre` of
/// `radii`, strongest at its top, `strength` at most.
fn shine(picture: &mut image::RgbaImage, centre: (f32, f32), radii: (f32, f32), strength: f32) {
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        if pixel[3] == 0 {
            continue;
        }
        let dx = (x as f32 + 0.5 - centre.0) / radii.0;
        let dy = (y as f32 + 0.5 - centre.1) / radii.1;
        let inside = 1.0 - dx * dx - dy * dy;
        if inside <= 0.0 {
            continue;
        }
        // Brightest up top, gone by the ellipse's foot.
        let fall = ((1.0 - dy) / 2.0).clamp(0.0, 1.0);
        let amount = strength * inside.sqrt() * fall;
        for channel in 0..3 {
            let c = f32::from(pixel[channel]);
            pixel[channel] = (c + (255.0 - c) * amount).round() as u8;
        }
    }
}

/// `picture` with a line `width` pixels wide in `ink` round what's drawn
/// (alpha over `solid`).
fn outline(picture: &image::RgbaImage, width: u32, ink: [u8; 4], solid: u8) -> image::RgbaImage {
    let mut out = picture.clone();
    let drawn = |x: i64, y: i64| {
        x >= 0
            && y >= 0
            && x < i64::from(SIDE)
            && y < i64::from(SIDE)
            && picture.get_pixel(x as u32, y as u32)[3] > solid
    };
    let w = i64::from(width);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        if pixel[3] > solid {
            continue;
        }
        let (x, y) = (i64::from(x), i64::from(y));
        if drawn(x - w, y) || drawn(x + w, y) || drawn(x, y - w) || drawn(x, y + w) {
            *pixel = image::Rgba(ink);
        }
    }
    out
}

/// `picture`'s shape moved by `offset` and softened, in black at
/// `strength`.
fn shadow(picture: &image::RgbaImage, offset: (i64, i64), strength: f32) -> image::RgbaImage {
    let mut out = image::RgbaImage::new(SIDE, SIDE);
    let side = i64::from(SIDE);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let (mut sum, mut count) = (0u32, 0u32);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (sx, sy) = (i64::from(x) - offset.0 + dx, i64::from(y) - offset.1 + dy);
                count += 1;
                if sx >= 0 && sy >= 0 && sx < side && sy < side {
                    sum += u32::from(picture.get_pixel(sx as u32, sy as u32)[3]);
                }
            }
        }
        let alpha = (sum as f32 / count as f32 * strength).round() as u8;
        *pixel = image::Rgba([0, 0, 0, alpha]);
    }
    out
}

/// A halo `reach` pixels round `picture`'s shape in `ink`, fading out,
/// `strength` at its edge.
fn halo(picture: &image::RgbaImage, reach: i64, ink: [u8; 3], strength: f32) -> image::RgbaImage {
    let mut out = image::RgbaImage::new(SIDE, SIDE);
    let side = i64::from(SIDE);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let mut nearest = f32::MAX;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (sx, sy) = (i64::from(x) + dx, i64::from(y) + dy);
                if sx >= 0
                    && sy >= 0
                    && sx < side
                    && sy < side
                    && picture.get_pixel(sx as u32, sy as u32)[3] > 128
                {
                    nearest = nearest.min(((dx * dx + dy * dy) as f32).sqrt());
                }
            }
        }
        let fade = 1.0 - nearest / (reach as f32 + 1.0);
        if fade > 0.0 {
            let alpha = (strength * fade * 255.0).round() as u8;
            *pixel = image::Rgba([ink[0], ink[1], ink[2], alpha]);
        }
    }
    out
}

/// `top` over `under`, straight alpha.
fn over(under: &image::RgbaImage, top: &image::RgbaImage) -> image::RgbaImage {
    let mut out = under.clone();
    for (pixel, top) in out.pixels_mut().zip(top.pixels()) {
        let (ta, ua) = (f32::from(top[3]) / 255.0, f32::from(pixel[3]) / 255.0);
        let alpha = ta + ua * (1.0 - ta);
        if alpha <= 0.0 {
            pixel.0 = [0; 4];
            continue;
        }
        for channel in 0..3 {
            let mixed = (f32::from(top[channel]) * ta
                + f32::from(pixel[channel]) * ua * (1.0 - ta))
                / alpha;
            pixel[channel] = mixed.round().clamp(0.0, 255.0) as u8;
        }
        pixel[3] = (alpha * 255.0).round() as u8;
    }
    out
}

/// `picture` ([`SIDE`] square) as pixel art on a `grid` of squares: each
/// the average of its pixels, weighed by how covered each is, there whole
/// or not at all, its colour cut to `steps` a channel.
fn pixelate(picture: &image::RgbaImage, grid: u32, steps: u32) -> image::RgbaImage {
    let square = SIDE / grid;
    let step = 255.0 / (steps - 1) as f32;
    let mut out = image::RgbaImage::new(SIDE, SIDE);
    for gy in 0..grid {
        for gx in 0..grid {
            let (mut alpha, mut sums) = (0u32, [0u32; 3]);
            for y in gy * square..(gy + 1) * square {
                for x in gx * square..(gx + 1) * square {
                    let pixel = picture.get_pixel(x, y).0;
                    let a = u32::from(pixel[3]);
                    alpha += a;
                    for channel in 0..3 {
                        sums[channel] += u32::from(pixel[channel]) * a;
                    }
                }
            }
            // Half covered or more: a square of the drawing.
            if alpha * 2 < 255 * square * square {
                continue;
            }
            let mut colour = [0u8, 0, 0, 255];
            for channel in 0..3 {
                let mean = sums[channel] as f32 / alpha as f32;
                colour[channel] = ((mean / step).round() * step).round().clamp(0.0, 255.0) as u8;
            }
            for y in gy * square..(gy + 1) * square {
                for x in gx * square..(gx + 1) * square {
                    out.put_pixel(x, y, image::Rgba(colour));
                }
            }
        }
    }
    out
}

fn png(cell: &image::RgbaImage) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Default,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(cell.as_raw(), CELL, CELL, image::ExtendedColorType::Rgba8)
    .ok()?;
    Some(out)
}

/// The font the window draws emoji from, made of `source`'s pictures, with
/// `twemoji`'s (the font the binary carries) for the emoji it lacks. An
/// error when `source` draws too few emoji to be a set: a font that isn't
/// one of colour emoji, or in a format swash doesn't draw.
pub fn build(source: Source, twemoji: &'static [u8]) -> Result<Vec<u8>, String> {
    let (fonts, pictures) = match source {
        Source::Font(font) => (vec![font], HashMap::new()),
        Source::Pictures(pictures) => (
            Vec::new(),
            pictures
                .into_iter()
                .filter(|(_, rgba)| rgba.len() == (SIDE * SIDE * 4) as usize)
                .map(|(emoji, rgba)| (unselected(&emoji), rgba))
                .collect::<HashMap<String, Vec<u8>>>(),
        ),
    };
    let from_font = !fonts.is_empty();
    let (mut drawer, family) = Drawer::new(fonts, twemoji);
    // The size a font's faces come out as wide as Twemoji's at.
    let size = match &family {
        Some(family) => {
            const PROBE: f32 = 96.0;
            let (width, height, rgba) = drawer
                .draw(family, "😀", PROBE)
                .ok_or("This font has no colour emoji BACKCORD can draw.")?;
            let (_, _, ink, _) = inked(width, height, &rgba)
                .ok_or("This font has no colour emoji BACKCORD can draw.")?;
            (PROBE * FACE / ink as f32).clamp(24.0, 240.0)
        }
        None if from_font => return Err("This file isn't a font.".to_owned()),
        None => 0.0,
    };
    let mut glyphs: Vec<(char, Vec<u8>)> = Vec::new();
    let mut drawn: Vec<String> = Vec::new();
    let mut own = 0usize;
    for emoji in every_emoji() {
        let cell = match &family {
            Some(family) => drawer
                .draw(family, &emoji, size)
                .and_then(|(width, height, rgba)| celled(width, height, rgba)),
            None => pictures.get(&unselected(&emoji)).and_then(|rgba| {
                let picture = image::RgbaImage::from_raw(SIDE, SIDE, rgba.clone())?;
                let mut cell = image::RgbaImage::new(CELL, CELL);
                let margin = i64::from(tables::TWEMOJI_MARGIN);
                image::imageops::replace(&mut cell, &picture, margin, margin);
                Some(cell)
            }),
        };
        let cell = match cell {
            Some(cell) => {
                own += 1;
                Some(cell)
            }
            // Twemoji's own, at its strike, which swash copies out as it is.
            None => drawer
                .draw(TWEMOJI, &emoji, f32::from(tables::TWEMOJI.ppem))
                .filter(|(width, height, _)| (*width, *height) == (CELL, CELL))
                .and_then(|(_, _, rgba)| image::RgbaImage::from_raw(CELL, CELL, rgba)),
        };
        let Some(bytes) = cell.as_ref().and_then(png) else {
            continue;
        };
        let Some(glyph) = char::from_u32(tables::TWEMOJI_LAST - glyphs.len() as u32) else {
            break;
        };
        glyphs.push((glyph, bytes));
        drawn.push(emoji);
    }
    if own < 100 {
        return Err("This emoji pack has too few emoji BACKCORD can draw.".to_owned());
    }
    let (also, joins) = joined(&drawn, &glyphs);
    tracing::info!(own, all = glyphs.len(), "emoji pack's font");
    Ok(tables::build_joined(
        &tables::TWEMOJI,
        TWEMOJI,
        &glyphs,
        &also,
        &joins,
    ))
}

/// What has text draw the pictures: each emoji of one code point at its own
/// (with its selector or without), and each of several joined into its
/// picture, as typed in full and without selectors, as `build.rs` does for
/// Twemoji's.
fn joined(drawn: &[String], glyphs: &[(char, Vec<u8>)]) -> (Vec<(u32, char)>, tables::Joins) {
    let mut also = Vec::new();
    let mut sequences: Vec<(Vec<u32>, char)> = Vec::new();
    let mut own = HashSet::new();
    let mut listed = HashSet::new();
    for (emoji, (glyph, _)) in drawn.iter().zip(glyphs) {
        let points: Vec<u32> = emoji.chars().map(u32::from).collect();
        let bare: Vec<u32> = points.iter().copied().filter(|p| *p != 0xFE0F).collect();
        if let [point] = bare[..] {
            if own.insert(point) {
                also.push((point, *glyph));
            }
            continue;
        }
        for form in [points, bare] {
            if form.len() > 1 && listed.insert(form.clone()) {
                sequences.push((form, *glyph));
            }
        }
    }
    // Not a keycap's digit, `#` or `*`: text in this font's family would
    // draw those as nothing.
    let mut empty: Vec<u32> = sequences
        .iter()
        .flat_map(|(points, _)| points.iter().copied())
        .filter(|point| !own.contains(point))
        .filter(|point| !matches!(char::from_u32(*point), Some('0'..='9' | '#' | '*')))
        .collect();
    empty.extend([0xFE0E, 0xFE0F]);
    empty.sort_unstable();
    empty.dedup();
    (also, tables::Joins { empty, sequences })
}

/// The system's colour emoji font's file: Segoe UI Emoji on Windows, Apple
/// Color Emoji on a Mac, else what fontconfig gives for `emoji`.
pub fn system_font() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let found = std::env::var("WINDIR").ok().map(|windows| {
        std::path::PathBuf::from(windows)
            .join("Fonts")
            .join("seguiemj.ttf")
    });
    #[cfg(target_os = "macos")]
    let found = Some(std::path::PathBuf::from(
        "/System/Library/Fonts/Apple Color Emoji.ttc",
    ));
    #[cfg(not(any(windows, target_os = "macos")))]
    let found = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "emoji"])
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from);
    found.filter(|path| path.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colour in the middle of `emoji` as `font` draws it.
    fn middle(font: &[u8], emoji: &str) -> Option<[u8; 4]> {
        // Leaked: the drawer's fonts live as the program's own do.
        let font: &'static [u8] = Box::leak(font.to_vec().into_boxed_slice());
        let (mut drawer, _) = Drawer::new(Vec::new(), font);
        let (width, height, rgba) = drawer.draw(TWEMOJI, emoji, f32::from(tables::TWEMOJI.ppem))?;
        let at = ((height / 2 * width + width / 2) * 4) as usize;
        Some([rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]])
    }

    #[test]
    fn a_pack_of_pictures_becomes_the_emoji_font_and_twemoji_fills_in() {
        let twemoji = crate::tests::twemoji();
        let red = [200, 30, 30, 255];
        let picture: Vec<u8> = red.repeat((SIDE * SIDE) as usize);
        // Enough to count as a set: a picture for each of the first emoji,
        // named as a pack names them, with their selectors.
        let mut pictures: Vec<(String, Vec<u8>)> = every_emoji()
            .into_iter()
            .take(150)
            .map(|emoji| (emoji, picture.clone()))
            .collect();
        let family = "👨\u{200d}👩\u{200d}👧";
        pictures.push((family.to_owned(), picture.clone()));
        pictures.push(("❤\u{fe0f}".to_owned(), picture));
        assert!(pictures.iter().any(|(emoji, _)| emoji == "😀"));
        let before = middle(twemoji, "🦊").expect("Twemoji's fox");
        assert_ne!(before, red);

        let font = build(Source::Pictures(pictures), twemoji).expect("a font");
        assert_eq!(middle(&font, "😀"), Some(red), "the pack's picture");
        assert_eq!(middle(&font, family), Some(red), "a sequence joins");
        assert_eq!(middle(&font, "❤"), Some(red), "typed without its selector");
        assert_eq!(middle(&font, "❤\u{fe0f}"), Some(red));
        assert_eq!(
            middle(&font, "🦊"),
            Some(before),
            "Twemoji's where it lacks one"
        );
        assert_eq!(middle(&font, "🇮🇹"), middle(twemoji, "🇮🇹"));
        assert!(middle(&font, "🇮🇹").is_some(), "a flag joins");
    }

    #[test]
    fn the_8bit_set_is_twemoji_in_squares_of_few_colours() {
        let twemoji = crate::tests::twemoji();
        let set = styled(Style::Pixel, twemoji);
        assert!(set.len() > 3000, "every emoji Twemoji draws: {}", set.len());
        let levels: Vec<u8> = (0..PIXEL_STEPS)
            .map(|step| (step as f32 * 255.0 / (PIXEL_STEPS - 1) as f32).round() as u8)
            .collect();
        let square = SIDE / PIXEL_GRID;
        let (_, grin) = set.iter().find(|(emoji, _)| emoji == "😀").expect("😀");
        let grin = image::RgbaImage::from_raw(SIDE, SIDE, grin.clone()).expect("a picture");
        let mut drawn = 0;
        for (x, y, pixel) in grin.enumerate_pixels() {
            assert!(matches!(pixel[3], 0 | 255), "hard edges");
            assert_eq!(
                *pixel,
                *grin.get_pixel(x / square * square, y / square * square)
            );
            if pixel[3] == 255 {
                drawn += 1;
                assert!(pixel.0[..3].iter().all(|channel| levels.contains(channel)));
            }
        }
        assert!(drawn > (SIDE * SIDE) as usize / 3, "the face is there");
        // Its sheet, to look at: BACKCORD_PIXEL_SHEET names the file.
        if let Ok(path) = std::env::var("BACKCORD_PIXEL_SHEET") {
            let wanted = [
                "😀",
                "😂",
                "❤\u{fe0f}",
                "👍",
                "🔥",
                "🐧",
                "🎮",
                "🍕",
                "🚀",
                "🐱",
                "💀",
                "🌈",
            ];
            let mut sheet =
                image::RgbaImage::from_pixel(SIDE * 6, SIDE * 2, image::Rgba([17, 17, 17, 255]));
            for (at, emoji) in wanted.iter().enumerate() {
                if let Some((_, rgba)) = set.iter().find(|(made, _)| made == emoji) {
                    let picture =
                        image::RgbaImage::from_raw(SIDE, SIDE, rgba.clone()).expect("a picture");
                    let (x, y) = ((at as u32 % 6) * SIDE, (at as u32 / 6) * SIDE);
                    image::imageops::overlay(&mut sheet, &picture, i64::from(x), i64::from(y));
                }
            }
            sheet.save(path).expect("the sheet");
        }
        let font = build(Source::Pictures(set), twemoji).expect("a font");
        assert!(font.len() > 1024);
    }

    /// Each era's set draws 😀 its own way, inside its square, and makes a
    /// font. BACKCORD_STYLE_SHEET names a file to see them side by side.
    #[test]
    fn each_eras_set_draws_its_own_emoji() {
        let twemoji = crate::tests::twemoji();
        let (mut drawer, _) = Drawer::new(Vec::new(), twemoji);
        let margin = tables::TWEMOJI_MARGIN;
        let wanted = ["😀", "❤\u{fe0f}", "👍", "🔥", "🐧", "🌈"];
        let pictures: Vec<image::RgbaImage> = wanted
            .iter()
            .map(|emoji| {
                let (_, _, rgba) = drawer
                    .draw(TWEMOJI, emoji, f32::from(tables::TWEMOJI.ppem))
                    .expect("Twemoji's");
                let cell = image::RgbaImage::from_raw(CELL, CELL, rgba).expect("a cell");
                image::imageops::crop_imm(&cell, margin, margin, SIDE, SIDE).to_image()
            })
            .collect();
        let mut sheet = image::RgbaImage::from_pixel(
            SIDE * wanted.len() as u32,
            SIDE * (Style::ALL.len() as u32 + 1),
            image::Rgba([40, 40, 60, 255]),
        );
        let mut seen = Vec::new();
        for (row, style) in std::iter::once(None)
            .chain(Style::ALL.map(Some))
            .enumerate()
        {
            for (at, picture) in pictures.iter().enumerate() {
                let made = style.map_or_else(|| picture.clone(), |style| restyle(style, picture));
                assert_eq!(made.dimensions(), (SIDE, SIDE));
                if at == 0 {
                    assert!(!seen.contains(&made), "{style:?} draws its own");
                    seen.push(made.clone());
                }
                image::imageops::overlay(
                    &mut sheet,
                    &made,
                    i64::from(at as u32 * SIDE),
                    i64::from(row as u32 * SIDE),
                );
            }
        }
        if let Ok(path) = std::env::var("BACKCORD_STYLE_SHEET") {
            sheet.save(path).expect("the sheet");
        }
        assert_eq!(Style::from_key("aero"), Some(Style::Aero));
        let set = styled(Style::Seven, twemoji);
        assert!(build(Source::Pictures(set), twemoji).is_ok());
    }

    #[test]
    fn what_is_not_a_set_is_refused() {
        let twemoji = crate::tests::twemoji();
        assert!(build(Source::Font(b"not a font".to_vec()), twemoji).is_err());
        // A text font: it has no colour emoji.
        let sans = crate::fonts::dm_sans().to_vec();
        assert!(build(Source::Font(sans), twemoji).is_err());
        assert!(build(Source::Pictures(Vec::new()), twemoji).is_err());
    }

    #[test]
    fn a_large_glyph_is_shrunk_into_the_cell_and_a_small_one_centred() {
        let wide = celled(200, 100, [9, 9, 9, 255].repeat(200 * 100)).expect("a cell");
        assert_eq!(wide.dimensions(), (CELL, CELL));
        assert_eq!(wide.get_pixel(CELL / 2, CELL / 2).0, [9, 9, 9, 255]);
        assert_eq!(wide.get_pixel(tables::TWEMOJI_MARGIN, CELL / 2).0[3], 255);
        assert_eq!(wide.get_pixel(CELL / 2, 4).0[3], 0, "its shape kept");
        // Clear margins don't count: only what's inked is placed.
        let mut small = vec![0u8; 40 * 40 * 4];
        small[(20 * 40 + 30) * 4..(20 * 40 + 30) * 4 + 4].copy_from_slice(&[1, 2, 3, 255]);
        let small = celled(40, 40, small).expect("a cell");
        assert_eq!(
            small.get_pixel(CELL / 2 - 1, CELL / 2 - 1).0,
            [1, 2, 3, 255]
        );
        assert!(celled(4, 4, vec![0; 64]).is_none(), "nothing inked");
    }

    /// Makes the font of each real set kept in `BACKCORD_EMOJI_PACKS` (a
    /// folder of fonts) and writes a sheet of its emoji beside it: run by
    /// hand to look at them.
    #[test]
    #[ignore = "needs the packs downloaded; run by hand"]
    fn real_packs_sheet() {
        let Ok(folder) = std::env::var("BACKCORD_EMOJI_PACKS") else {
            return;
        };
        let twemoji = crate::tests::twemoji();
        for entry in std::fs::read_dir(&folder).expect("the folder").flatten() {
            let path = entry.path();
            let source = match path.extension().and_then(|e| e.to_str()) {
                Some("ttf" | "ttc") if !path.to_string_lossy().contains(".backcord.") => {
                    Source::Font(std::fs::read(&path).expect("the font"))
                }
                Some("tgz") => Source::Pictures(backcord_core::emojiplus_packs::pictures(
                    &std::fs::read(&path).expect("the archive"),
                    SIDE,
                )),
                _ => continue,
            };
            let started = std::time::Instant::now();
            let font = match build(source, twemoji) {
                Ok(font) => font,
                Err(why) => {
                    println!("{}: {why}", path.display());
                    continue;
                }
            };
            println!(
                "{}: {} bytes in {:?}",
                path.display(),
                font.len(),
                started.elapsed()
            );
            std::fs::write(path.with_extension("backcord.ttf"), &font).expect("the font kept");
            let font: &'static [u8] = Box::leak(font.into_boxed_slice());
            let (mut drawer, _) = Drawer::new(Vec::new(), font);
            let shown = [
                "😀",
                "😂",
                "❤",
                "👍",
                "👍🏽",
                "🇮🇹",
                "👨\u{200d}👩\u{200d}👧",
                "🔥",
                "🦊",
                "▪",
                "🏳\u{fe0f}\u{200d}🌈",
                "💧",
                "⬇",
                "🎉",
                "💀",
                "🫠",
            ];
            let mut sheet = image::RgbaImage::from_pixel(
                CELL * shown.len() as u32,
                CELL,
                image::Rgba([49, 51, 56, 255]),
            );
            for (index, emoji) in shown.iter().enumerate() {
                if let Some((width, height, rgba)) =
                    drawer.draw(TWEMOJI, emoji, f32::from(tables::TWEMOJI.ppem))
                    && let Some(picture) = image::RgbaImage::from_raw(width, height, rgba)
                {
                    image::imageops::overlay(
                        &mut sheet,
                        &picture,
                        i64::from(CELL) * index as i64,
                        0,
                    );
                }
            }
            sheet
                .save(path.with_extension("sheet.png"))
                .expect("the sheet");
        }
    }
}
