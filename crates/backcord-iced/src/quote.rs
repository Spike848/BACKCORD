//! Quote as Image: a picture of a message, the author's avatar beside
//! their name and the text, drawn with the interface's font, ready to send.

use std::path::PathBuf;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use iced::Task;
use image::{Rgba, RgbaImage};

use crate::app::{App, Message};

const WIDTH: u32 = 900;
const PAD: f32 = 36.0;
const AVATAR: u32 = 112;
const NAME: f32 = 32.0;
const BODY: f32 = 28.0;
const LINE: f32 = 1.35;
const MOST_LINES: usize = 24;
const GROUND: [u8; 3] = [0x1e, 0x1f, 0x22];
const NAME_INK: [u8; 3] = [0xf2, 0xf3, 0xf5];
const BODY_INK: [u8; 3] = [0xdb, 0xde, 0xe1];

/// The message `item`'s picture, staged in the composer.
pub fn quote(app: &App, item: &str) -> Task<Message> {
    let state = app.client.state();
    let Some(message) = state.message(item) else {
        return Task::none();
    };
    let link = crate::theme::rgb(app.theme.mention);
    let text =
        crate::markdown::parse(&message.body, &message.mentions, link, item, |_| true).plain();
    let (author, color) = (message.author.clone(), message.color);
    let Some(room) = state.selected.clone() else {
        return Task::none();
    };
    let avatar = message
        .avatar
        .as_deref()
        .and_then(|url| state.pictures.get(url))
        .map(|picture| {
            let pixels = crate::pictures::straight_pixels(picture).into_owned();
            (picture.width, picture.height, pixels)
        });
    // Drawing and compressing a long message's takes several frames.
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || kept(&author, color, &text, avatar.as_ref()))
                .await
                .ok()
                .flatten()
        },
        move |path| Message::Quoted(room, path),
    )
}

/// The picture drawn, staged where the message was quoted, though another
/// conversation was opened meanwhile.
pub fn quoted(app: &mut App, room: String, path: Option<PathBuf>) -> Task<Message> {
    let Some(path) = path else {
        return Task::none();
    };
    app.client
        .dispatch(backcord_core::application::Action::StageIn {
            room,
            paths: vec![path],
        });
    app.sync()
}

/// The picture drawn and written to the temporary folder; its file.
fn kept(
    author: &str,
    color: Option<u32>,
    text: &str,
    avatar: Option<&(u32, u32, Vec<u8>)>,
) -> Option<PathBuf> {
    let Some(png) = picture(author, color, text, avatar) else {
        tracing::warn!("Quote as Image couldn't draw the message");
        return None;
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let folder = std::env::temp_dir().join("backcord-quote");
    let path = folder.join(format!("quote-{stamp}.png"));
    let written = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, png));
    if let Err(error) = written {
        tracing::warn!(%error, "Quote as Image couldn't keep its picture");
        return None;
    }
    Some(path)
}

/// The picture as a PNG: `avatar` as (width, height, RGBA), `color` the
/// name's as 0xRRGGBB.
pub fn picture(
    name: &str,
    color: Option<u32>,
    body: &str,
    avatar: Option<&(u32, u32, Vec<u8>)>,
) -> Option<Vec<u8>> {
    let font = FontRef::try_from_slice(backcord_iced_kit::fonts::dm_sans()).ok()?;
    let text_x = PAD + AVATAR as f32 + 28.0;
    let text_width = WIDTH as f32 - text_x - PAD;
    let lines = wrap(&font, BODY, body, text_width);
    let body_height = lines.len() as f32 * BODY * LINE;
    let height = (PAD * 2.0 + NAME * 1.6 + body_height)
        .max(PAD * 2.0 + AVATAR as f32)
        .ceil() as u32;
    let [r, g, b] = GROUND;
    let mut canvas = RgbaImage::from_pixel(WIDTH, height, Rgba([r, g, b, 255]));
    if let Some((width, tall, rgba)) = avatar {
        draw_avatar(&mut canvas, *width, *tall, rgba, PAD as u32);
    }
    let name_ink = color.map_or(NAME_INK, |rgb| {
        [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
    });
    draw_text(&mut canvas, &font, NAME, name, text_x, PAD + NAME, name_ink);
    let first = PAD + NAME * 1.6 + BODY;
    for (at, line) in lines.iter().enumerate() {
        let y = first + at as f32 * BODY * LINE;
        draw_text(&mut canvas, &font, BODY, line, text_x, y, BODY_INK);
    }
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(canvas)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

fn width_of(font: &FontRef<'_>, size: f32, text: &str) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    text.chars()
        .map(|c| scaled.h_advance(font.glyph_id(c)))
        .sum()
}

/// `text` in lines no wider than `width`, at most [`MOST_LINES`].
pub(crate) fn wrap(font: &FontRef<'_>, size: f32, text: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let tried = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if width_of(font, size, &tried) <= width {
                line = tried;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // A word wider than a line goes in pieces.
            for c in word.chars() {
                let mut longer = line.clone();
                longer.push(c);
                if width_of(font, size, &longer) > width && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if lines.len() > MOST_LINES {
        lines.truncate(MOST_LINES);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

/// `text` from `x` on the baseline `y`; characters the font lacks left out.
pub(crate) fn draw_text(
    canvas: &mut RgbaImage,
    font: &FontRef<'_>,
    size: f32,
    text: &str,
    x: f32,
    y: f32,
    ink: [u8; 3],
) {
    let scale = PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let mut pen = x;
    let mut before = None;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if id.0 == 0 && !c.is_whitespace() {
            continue;
        }
        if let Some(before) = before {
            pen += scaled.kern(before, id);
        }
        let glyph = id.with_scale_and_position(scale, point(pen, y));
        pen += scaled.h_advance(id);
        before = Some(id);
        let Some(outline) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outline.px_bounds();
        outline.draw(|gx, gy, cover| {
            let px = bounds.min.x as i64 + i64::from(gx);
            let py = bounds.min.y as i64 + i64::from(gy);
            if px < 0
                || py < 0
                || px >= i64::from(canvas.width())
                || py >= i64::from(canvas.height())
            {
                return;
            }
            let pixel = canvas.get_pixel_mut(px as u32, py as u32);
            for channel in 0..3 {
                let under = f32::from(pixel[channel]);
                let over = f32::from(ink[channel]);
                pixel[channel] = (under + (over - under) * cover.clamp(0.0, 1.0)).round() as u8;
            }
        });
    }
}

/// The avatar in a circle at (`at`, `at`), [`AVATAR`] across.
fn draw_avatar(canvas: &mut RgbaImage, width: u32, height: u32, rgba: &[u8], at: u32) {
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
        return;
    }
    let radius = AVATAR as f32 / 2.0;
    for y in 0..AVATAR {
        for x in 0..AVATAR {
            let (dx, dy) = (x as f32 + 0.5 - radius, y as f32 + 0.5 - radius);
            let inside = (radius - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            if inside <= 0.0 {
                continue;
            }
            let sx = (x * width / AVATAR).min(width - 1);
            let sy = (y * height / AVATAR).min(height - 1);
            let from = ((sy * width + sx) * 4) as usize;
            let alpha = f32::from(rgba[from + 3]) / 255.0 * inside;
            let pixel = canvas.get_pixel_mut(at + x, at + y);
            for channel in 0..3 {
                let under = f32::from(pixel[channel]);
                let over = f32::from(rgba[from + channel]);
                pixel[channel] = (under + (over - under) * alpha).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn draws_a_quote() {
        let avatar = (2, 2, vec![255; 16]);
        let png = super::picture(
            "Ada",
            Some(0x00ff_8800),
            "Hello there\nsecond line",
            Some(&avatar),
        )
        .expect("a picture");
        let decoded = image::load_from_memory(&png).expect("a PNG").to_rgba8();
        assert_eq!(decoded.width(), super::WIDTH);
    }
}
