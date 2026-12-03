//! Editing a saved clip, as Discord's Edit Clip: where it starts and
//! ends, which audio tracks it keeps, a crop, and text and pictures laid
//! over it, saved as a new file beside it.
//!
//! A clip without a crop or an overlay is cut and its tracks chosen
//! without decoding: its pictures start at the keyframe at or before the
//! start chosen, as they can't start anywhere else, and the file is
//! written again from the same frames. A crop or an overlay decodes every
//! picture from that keyframe, draws on it and encodes it again with x264
//! as H264 (light effort, a keyframe every 2 s), at the bitrate the part
//! had; then the cut is at the very frame. The clips BACKCORD writes are
//! what it opens: one picture track and Opus tracks of 20 ms frames.

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use backcord_discord::rtp::Codec;

use super::{Audio, Frame, Taken, mp4};

/// What the picture is cut to, around its middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Crop {
    /// As it is.
    #[default]
    Original,
    /// A shape of `width` to `height`: 16:9 or 9:16.
    Ratio(u32, u32),
}

/// A picture or text laid over the clip, in straight RGBA.
#[derive(Clone, Debug)]
pub struct Overlay {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    /// Where its middle lies, as shares of the cropped picture's size.
    pub x: f32,
    pub y: f32,
    /// How wide it is, as a share of the cropped picture's width.
    pub scale: f32,
}

/// What to make of a clip.
#[derive(Clone, Debug, Default)]
pub struct Edit {
    pub start_ms: u64,
    /// Where it ends; 0 or more than its length keeps it to the end.
    pub end_ms: u64,
    /// Which audio tracks stay, by their place in [`Clip::tracks`]; one
    /// not listed stays.
    pub muted: Vec<usize>,
    pub crop: Crop,
    pub overlays: Vec<Overlay>,
}

impl Edit {
    /// Whether the pictures have to be drawn again.
    pub fn redraws(&self) -> bool {
        self.crop != Crop::Original || !self.overlays.is_empty()
    }
}

/// A clip opened to edit.
#[derive(Debug)]
pub struct Clip {
    movie: mp4::Movie,
}

impl Clip {
    /// Opens the clip at `path`, which BACKCORD wrote.
    pub fn open(path: &Path) -> Result<Self> {
        let bytes =
            std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
        Ok(Self {
            movie: mp4::read(bytes)?,
        })
    }

    pub fn length_ms(&self) -> u64 {
        self.movie.length_ms()
    }

    /// The pictures' size.
    pub fn size(&self) -> (u32, u32) {
        (self.movie.shape.width, self.movie.shape.height)
    }

    /// The audio tracks' names, as Discord's editor names them.
    pub fn tracks(&self) -> Vec<&str> {
        self.movie
            .audio
            .iter()
            .map(|track| track.name.as_str())
            .collect()
    }

    /// Whether the pictures can be drawn on: not AV1, which this can't
    /// decode from a file.
    pub fn can_redraw(&self) -> bool {
        self.movie.shape.codec != Codec::Av1
    }

    /// The first picture that is shown at or after `ms`, and the
    /// keyframe at or before it.
    fn pictures_at(&self, ms: u64) -> (usize, usize) {
        let samples = &self.movie.samples;
        let shown = (0..samples.len())
            .find(|&index| self.movie.ms_at(index + 1) > ms)
            .unwrap_or(samples.len().saturating_sub(1));
        let key = (0..=shown)
            .rev()
            .find(|&index| samples[index].keyframe)
            .unwrap_or(0);
        (shown, key)
    }

    /// A picture of the clip at `ms` as the edit shows it (its crop and
    /// overlays), at most `widest` pixels wide, as RGBA.
    pub fn preview(&self, edit: &Edit, ms: u64, widest: u32) -> Result<(u32, u32, Vec<u8>)> {
        let (shown, key) = self.pictures_at(ms);
        let mut decoder = crate::decode::Decoder::with_threads(self.movie.shape.codec, 1)?;
        let (width, height) = self.size();
        let colours = crate::encode::Colours::of_stream(height);
        let (mut rgba, mut scratch) = (vec![0u8; width as usize * height as usize * 4], vec![]);
        let mut got = false;
        for index in key..=shown {
            let data = self.decodable(index)?;
            if let Some(picture) = decoder.decode(&data)? {
                picture
                    .i420()
                    .to_rgba_as(&mut scratch, &mut rgba, width, height, colours);
                got = true;
            }
        }
        if !got {
            bail!("The clip's picture didn't decode");
        }
        let (width, height, rgba) = cropped(&rgba, width, height, edit.crop);
        let (width, height, rgba) = if width > widest {
            let high = (u64::from(height) * u64::from(widest) / u64::from(width)).max(1) as u32;
            (widest, high, shrunk(&rgba, (width, height), (widest, high)))
        } else {
            (width, height, rgba)
        };
        let mut rgba = rgba;
        for overlay in &edit.overlays {
            lay(&mut rgba, width, height, overlay);
        }
        Ok((width, height, rgba))
    }

    /// A picture's bytes as a decoder takes them: Annex B units, not
    /// lengths.
    fn decodable(&self, index: usize) -> Result<Vec<u8>> {
        let sample = &self.movie.samples[index];
        let data = &self.movie.bytes[sample.at..sample.at + sample.size as usize];
        let length_size = match self.movie.shape.codec {
            Codec::H264 => usize::from(self.movie.config.get(12).map_or(3, |byte| byte & 3)) + 1,
            Codec::H265 => usize::from(self.movie.config.get(29).map_or(3, |byte| byte & 3)) + 1,
            Codec::Vp8 => return Ok(data.to_vec()),
            Codec::Av1 => bail!("BACKCORD can't draw on an AV1 clip"),
        };
        let mut out = Vec::with_capacity(data.len() + 16);
        let mut rest = data;
        while rest.len() > length_size {
            let length = rest[..length_size]
                .iter()
                .fold(0usize, |length, &byte| length << 8 | usize::from(byte));
            rest = &rest[length_size..];
            let Some(unit) = rest.get(..length) else {
                bail!("A picture of the clip is cut short");
            };
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(unit);
            rest = &rest[length..];
        }
        Ok(out)
    }

    /// Saves the clip as `edit` says, to `to`.
    pub fn export(&self, edit: &Edit, to: &Path) -> Result<()> {
        let end = if edit.end_ms == 0 {
            self.length_ms()
        } else {
            edit.end_ms.min(self.length_ms())
        };
        if end <= edit.start_ms {
            bail!("The clip ends before it starts");
        }
        let keep: Vec<usize> = (0..self.movie.audio.len())
            .filter(|index| !edit.muted.contains(index))
            .collect();
        let (_, key) = self.pictures_at(edit.start_ms);
        let stop = (key..self.movie.samples.len())
            .find(|&index| self.movie.ms_at(index) >= end)
            .unwrap_or(self.movie.samples.len());
        if stop <= key {
            bail!("The clip has nothing between its start and end");
        }
        let Some(folder) = to.parent() else {
            bail!("No folder to save in");
        };
        std::fs::create_dir_all(folder)
            .with_context(|| format!("could not make {}", folder.display()))?;
        let partial = to.with_extension("mp4.part");
        let file = std::fs::File::create(&partial)
            .with_context(|| format!("could not write {}", partial.display()))?;
        let mut out = std::io::BufWriter::new(file);
        let written = if edit.redraws() {
            self.redrawn(edit, (edit.start_ms, end), &keep)
                .and_then(|taken| super::mp4::write(&taken, &mut out))
        } else {
            self.movie.write_cut(key..stop, &keep, &mut out)
        }
        .and_then(|()| {
            use std::io::Write;
            out.flush()?;
            Ok(())
        });
        drop(out);
        if let Err(error) = written {
            let _ = std::fs::remove_file(&partial);
            return Err(error);
        }
        std::fs::rename(&partial, to).with_context(|| format!("could not write {}", to.display()))
    }

    /// The part from `start` to `end` (milliseconds), drawn as `edit`
    /// says and encoded again as H264.
    fn redrawn(&self, edit: &Edit, (start, end): (u64, u64), keep: &[usize]) -> Result<Taken> {
        use crate::encode::{Colours, Effort, Encoder};
        let (_, key) = self.pictures_at(start);
        let stop = (key..self.movie.samples.len())
            .find(|&index| self.movie.ms_at(index) >= end)
            .unwrap_or(self.movie.samples.len());
        let (width, height) = self.size();
        let (cropped_width, cropped_height, _) = cropped(&[], width, height, edit.crop);
        let (out_width, out_height) = (cropped_width & !1, cropped_height & !1);
        let part = &self.movie.samples[key..stop];
        let seconds = (self.movie.ms_at(stop) - self.movie.ms_at(key)).max(1) as f64 / 1000.0;
        let bytes: usize = part.iter().map(|sample| sample.size as usize).sum();
        let kbps = ((bytes as f64 * 8.0 / 1000.0 / seconds) as u32).max(300);
        let fps = (part.len() as f64 / seconds).round().clamp(1.0, 120.0) as u32;
        let mut decoder = crate::decode::Decoder::with_threads(self.movie.shape.codec, 1)?;
        let mut encoder = Encoder::new(
            Codec::H264,
            out_width,
            out_height,
            fps,
            kbps,
            Effort::Light,
            false,
            Colours::Bt601,
        )?;
        let colours = Colours::of_stream(height);
        let base = Instant::now();
        let at = |ms: u64| base + Duration::from_millis(ms);
        let (mut rgba, mut scratch) = (vec![0u8; width as usize * height as usize * 4], vec![]);
        let mut frames: Vec<Frame> = vec![];
        let mut last_key: Option<u64> = None;
        let mut first_shown = None;
        for index in key..stop {
            let shown_ms = self.movie.ms_at(index);
            let data = self.decodable(index)?;
            let Some(picture) = decoder.decode(&data)? else {
                continue;
            };
            // The pictures that ended before the start only feed the decoder.
            if self.movie.ms_at(index + 1) <= start {
                continue;
            }
            picture
                .i420()
                .to_rgba_as(&mut scratch, &mut rgba, width, height, colours);
            let (w, h, mut drawn) = cropped(&rgba, width, height, edit.crop);
            if (w, h) != (out_width, out_height) {
                drawn = trimmed(&drawn, (w, h), (out_width, out_height));
            }
            for overlay in &edit.overlays {
                lay(&mut drawn, out_width, out_height, overlay);
            }
            let first = *first_shown.get_or_insert(shown_ms);
            let elapsed = shown_ms - first;
            let keyframe = last_key.is_none_or(|last| elapsed >= last + 2000);
            let pts = elapsed * u64::from(super::mp4::VIDEO_CLOCK) / 1000;
            let Some(encoded) = encoder.encode(&drawn, pts, keyframe)? else {
                continue;
            };
            if frames.is_empty() && !encoded.keyframe {
                continue;
            }
            if encoded.keyframe {
                last_key = Some(elapsed);
            }
            frames.push(Frame {
                at: at(elapsed),
                rtp: pts as u32,
                keyframe: encoded.keyframe,
                data: encoded.data.into(),
            });
        }
        if frames.is_empty() {
            bail!("No picture of the clip could be encoded again");
        }
        // The sound from the first picture kept, in the slots it had.
        let first_ms = first_shown.unwrap_or(0);
        let from = (first_ms / 20) as usize;
        let audio = keep
            .iter()
            .filter_map(|&track| self.movie.audio.get(track))
            .map(|track| Audio {
                name: track.name.clone(),
                frames: track
                    .slots
                    .iter()
                    .enumerate()
                    .skip(from)
                    .filter_map(|(slot, &(place, size))| {
                        let packet = self.movie.bytes.get(place..place + size as usize)?;
                        (packet != super::mp4::SILENCE_PACKET)
                            .then(|| (at((slot - from) as u64 * 20), Arc::<[u8]>::from(packet)))
                    })
                    .collect(),
            })
            .collect();
        Ok(Taken {
            codec: Codec::H264,
            width: out_width,
            height: out_height,
            frames,
            audio,
        })
    }
}

/// `rgba`, `width` by `height`, cut around its middle to `crop`, to an even
/// size. With no pixels given, only the size comes back.
fn cropped(rgba: &[u8], width: u32, height: u32, crop: Crop) -> (u32, u32, Vec<u8>) {
    let (new_width, new_height) = match crop {
        Crop::Original => (width, height),
        Crop::Ratio(across, down) => {
            // Wider than the shape: cut the sides; taller: the top and bottom.
            if u64::from(width) * u64::from(down) > u64::from(height) * u64::from(across) {
                (
                    (u64::from(height) * u64::from(across) / u64::from(down)) as u32,
                    height,
                )
            } else {
                (
                    width,
                    (u64::from(width) * u64::from(down) / u64::from(across)) as u32,
                )
            }
        }
    };
    let (new_width, new_height) = ((new_width & !1).max(2), (new_height & !1).max(2));
    if rgba.is_empty() || (new_width, new_height) == (width, height) {
        return (new_width, new_height, rgba.to_vec());
    }
    (
        new_width,
        new_height,
        trimmed(rgba, (width, height), (new_width, new_height)),
    )
}

/// The middle `to` of `rgba`, `from` in size, cut without scaling.
fn trimmed(rgba: &[u8], (width, height): (u32, u32), (to_width, to_height): (u32, u32)) -> Vec<u8> {
    let (left, top) = (
        (width.saturating_sub(to_width) / 2) as usize,
        (height.saturating_sub(to_height) / 2) as usize,
    );
    let mut out = Vec::with_capacity(to_width as usize * to_height as usize * 4);
    for row in 0..to_height as usize {
        let start = ((top + row) * width as usize + left) * 4;
        out.extend_from_slice(&rgba[start..start + to_width as usize * 4]);
    }
    out
}

/// `rgba` made smaller to `to`, each new pixel the average of the ones it
/// covers.
fn shrunk(rgba: &[u8], (width, height): (u32, u32), (to_width, to_height): (u32, u32)) -> Vec<u8> {
    let mut out = vec![0u8; to_width as usize * to_height as usize * 4];
    for y in 0..to_height {
        let (y0, y1) = (
            (u64::from(y) * u64::from(height) / u64::from(to_height)) as u32,
            ((u64::from(y) + 1) * u64::from(height) / u64::from(to_height)).max(1) as u32,
        );
        for x in 0..to_width {
            let (x0, x1) = (
                (u64::from(x) * u64::from(width) / u64::from(to_width)) as u32,
                ((u64::from(x) + 1) * u64::from(width) / u64::from(to_width)).max(1) as u32,
            );
            let mut sum = [0u32; 4];
            let mut count = 0;
            for yy in y0..y1.max(y0 + 1).min(height) {
                for xx in x0..x1.max(x0 + 1).min(width) {
                    let at = (yy as usize * width as usize + xx as usize) * 4;
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += u32::from(rgba[at + channel]);
                    }
                    count += 1;
                }
            }
            let to = (y as usize * to_width as usize + x as usize) * 4;
            for (channel, total) in sum.iter().enumerate() {
                out[to + channel] = (total / count.max(1)) as u8;
            }
        }
    }
    out
}

/// Lays `overlay` over `rgba`, `width` by `height`, by its alpha.
fn lay(rgba: &mut [u8], width: u32, height: u32, overlay: &Overlay) {
    if overlay.width == 0
        || overlay.height == 0
        || overlay.rgba.len() < overlay.width as usize * overlay.height as usize * 4
    {
        return;
    }
    let shown_width = ((width as f32 * overlay.scale).round() as u32).clamp(1, width * 2);
    let shown_height = ((u64::from(shown_width) * u64::from(overlay.height)
        / u64::from(overlay.width))
    .max(1) as u32)
        .min(height * 2);
    let source: Arc<[u8]> = if overlay.width > shown_width * 2 {
        // Much larger than it shows: averaged down first, so it doesn't alias.
        let half = overlay.width.div_ceil(shown_width * 2).max(2);
        let (w, h) = (overlay.width / half, overlay.height / half);
        shrunk(
            &overlay.rgba,
            (overlay.width, overlay.height),
            (w.max(1), h.max(1)),
        )
        .into()
    } else {
        overlay.rgba.clone()
    };
    let (source_width, source_height) = if overlay.width > shown_width * 2 {
        let half = overlay.width.div_ceil(shown_width * 2).max(2);
        (
            (overlay.width / half).max(1),
            (overlay.height / half).max(1),
        )
    } else {
        (overlay.width, overlay.height)
    };
    let left = (overlay.x * width as f32 - shown_width as f32 / 2.0).round() as i64;
    let top = (overlay.y * height as f32 - shown_height as f32 / 2.0).round() as i64;
    for dy in 0..shown_height {
        let y = top + i64::from(dy);
        if y < 0 || y >= i64::from(height) {
            continue;
        }
        let sy = ((dy as f32 + 0.5) * source_height as f32 / shown_height as f32 - 0.5)
            .clamp(0.0, (source_height - 1) as f32);
        for dx in 0..shown_width {
            let x = left + i64::from(dx);
            if x < 0 || x >= i64::from(width) {
                continue;
            }
            let sx = ((dx as f32 + 0.5) * source_width as f32 / shown_width as f32 - 0.5)
                .clamp(0.0, (source_width - 1) as f32);
            let pixel = bilinear(&source, source_width, source_height, sx, sy);
            let alpha = pixel[3];
            if alpha <= 0.0 {
                continue;
            }
            let to = (y as usize * width as usize + x as usize) * 4;
            for channel in 0..3 {
                let under = f32::from(rgba[to + channel]);
                rgba[to + channel] = (pixel[channel] + under * (1.0 - alpha))
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
            rgba[to + 3] = 255;
        }
    }
}

/// The straight RGBA `source` at a fractional place, as premultiplied
/// colour (0 to 255) and alpha (0 to 1).
fn bilinear(source: &[u8], width: u32, height: u32, x: f32, y: f32) -> [f32; 4] {
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mut out = [0f32; 4];
    for (px, py, weight) in [
        (x0, y0, (1.0 - fx) * (1.0 - fy)),
        (x1, y0, fx * (1.0 - fy)),
        (x0, y1, (1.0 - fx) * fy),
        (x1, y1, fx * fy),
    ] {
        let at = (py as usize * width as usize + px as usize) * 4;
        let alpha = f32::from(source[at + 3]) / 255.0;
        for channel in 0..3 {
            out[channel] += f32::from(source[at + channel]) * alpha * weight;
        }
        out[3] += alpha * weight;
    }
    out
}

/// Turns a picture file's bytes (PNG, JPEG or WebP) into an overlay of
/// at most 1920 pixels across, in the middle of the picture.
pub fn image_overlay(data: &[u8]) -> Result<Overlay> {
    let image = image::load_from_memory(data).map_err(|error| anyhow::anyhow!("{error}"))?;
    let image = if image.width() > 1920 {
        image.resize(1920, u32::MAX, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    Ok(Overlay {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw().into(),
        x: 0.5,
        y: 0.5,
        scale: 0.25,
    })
}
