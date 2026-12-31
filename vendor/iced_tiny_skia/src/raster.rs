use crate::core::image as raster;
use crate::core::{Rectangle, Size};
use crate::graphics;

use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::collections::hash_map;

#[derive(Debug)]
pub struct Pipeline {
    cache: RefCell<Cache>,
    opaque: RefCell<Opaque>,
    resized: RefCell<Resized>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            cache: RefCell::new(Cache::default()),
            opaque: RefCell::new(Opaque::default()),
            resized: RefCell::new(Resized::default()),
        }
    }

    pub fn load(
        &self,
        handle: &raster::Handle,
    ) -> Result<raster::Allocation, raster::Error> {
        // BACKCORD port: see `native`.
        if let Some(image) = native(handle) {
            #[allow(unsafe_code)]
            return Ok(unsafe {
                raster::allocate(handle, Size::new(image.width(), image.height()))
            });
        }

        let mut cache = self.cache.borrow_mut();
        let image = cache.allocate(handle)?;

        #[allow(unsafe_code)]
        Ok(unsafe {
            raster::allocate(handle, Size::new(image.width(), image.height()))
        })
    }

    pub fn dimensions(&self, handle: &raster::Handle) -> Option<Size<u32>> {
        if let Some(image) = native(handle) {
            return Some(Size::new(image.width(), image.height()));
        }

        let mut cache = self.cache.borrow_mut();
        let image = cache.allocate(handle).ok()?;

        Some(Size::new(image.width(), image.height()))
    }

    pub fn draw(
        &mut self,
        handle: &raster::Handle,
        filter_method: raster::FilterMethod,
        bounds: Rectangle,
        opacity: f32,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        transform: tiny_skia::Transform,
        clip_bounds: Rectangle,
        border_radius: [f32; 4],
    ) {
        let mut cache = self.cache.borrow_mut();

        let image = match native(handle) {
            Some(image) => image,
            None => match cache.allocate(handle) {
                Ok(image) => image,
                Err(_) => return,
            },
        };

        // BACKCORD port (patch 13): a video frame the app draws itself,
        // copied or scaled into the frame inside the clip, at any scale
        // factor; see video.rs.
        if unrotated(transform)
            && crate::video::draw(
                image.data(),
                image.width(),
                image.height(),
                Rectangle {
                    x: bounds.x * transform.sx + transform.tx,
                    y: bounds.y * transform.sy + transform.ty,
                    width: bounds.width * transform.sx,
                    height: bounds.height * transform.sy,
                },
                clip_bounds,
                pixels,
            )
        {
            return;
        }

        // BACKCORD port: a picture drawn unrotated is put on whole pixels and
        // copied in with source-over, its corners cut to `border_radius`
        // (which tiny-skia's path ignores): at its own size as it is, else
        // scaled to the pixels it covers (patch 24), as at a zoom other
        // than 100%. tiny-skia's pattern pipeline costs several times more
        // per pixel. Round 3: partly transparent ones too (faded offline
        // avatars, nameplates).
        if unrotated(transform) {
            // Patch 19: whether it's opaque is found once, not row by row
            // for every frame it's drawn in.
            let opaque = self.opaque.borrow_mut().of(handle.id(), image.data());
            let (left, top, right, bottom) = whole_span(bounds, transform);
            let opacity = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
            // `border_radius` comes in the frame's pixels already
            // (`Engine::draw_image`), as the scaled path below takes it.
            let radius = border_radius;
            if (right - left, bottom - top) == (image.width() as i32, image.height() as i32) {
                crate::blit::blit(
                    image.data(),
                    image.width(),
                    image.height(),
                    left,
                    top,
                    clip_bounds,
                    radius,
                    opacity,
                    opaque,
                    pixels,
                );
            } else if right > left && bottom > top {
                let (width, height) = ((right - left) as u32, (bottom - top) as u32);
                let nearest = filter_method == raster::FilterMethod::Nearest;
                let shown = (handle.id(), width, height, nearest);
                let x0 = left.max(clip_bounds.x.round() as i32).max(0);
                let y0 = top.max(clip_bounds.y.round() as i32).max(0);
                let x1 = right
                    .min((clip_bounds.x + clip_bounds.width).round() as i32)
                    .min(pixels.width() as i32);
                let y1 = bottom
                    .min((clip_bounds.y + clip_bounds.height).round() as i32)
                    .min(pixels.height() as i32);
                // Patch 36: a picture zoomed far past the frame, or past
                // the part of it that shows, has only the part inside the
                // clip scaled, and none of it kept.
                let frame = u64::from(pixels.width()) * u64::from(pixels.height());
                let whole = u64::from(width) * u64::from(height);
                let seen = (x1 - x0).max(0) as u64 * (y1 - y0).max(0) as u64;
                let far = whole > MOST_KEPT * frame
                    || whole > frame
                        && whole > MOST_KEPT * seen
                        && !self.resized.borrow().copies.contains_key(&shown);
                if radius == [0.0; 4] && far {
                    if x0 < x1 && y0 < y1 {
                        let part = crate::blit::resized_part(
                            image.data(),
                            image.width(),
                            image.height(),
                            width,
                            height,
                            nearest,
                            (
                                (x0 - left) as u32..(x1 - left) as u32,
                                (y0 - top) as u32..(y1 - top) as u32,
                            ),
                        );
                        crate::blit::blit(
                            &part,
                            (x1 - x0) as u32,
                            (y1 - y0) as u32,
                            x0,
                            y0,
                            clip_bounds,
                            radius,
                            opacity,
                            opaque,
                            pixels,
                        );
                    }
                    return;
                }
                let mut resized = self.resized.borrow_mut();
                let copy = resized.of(shown, image);
                crate::blit::blit(
                    copy, width, height, left, top, clip_bounds, radius, opacity, opaque,
                    pixels,
                );
            }
            return;
        }

        let width_scale = bounds.width / image.width() as f32;
        let height_scale = bounds.height / image.height() as f32;

        let quality = match filter_method {
            raster::FilterMethod::Linear => tiny_skia::FilterQuality::Bilinear,
            raster::FilterMethod::Nearest => tiny_skia::FilterQuality::Nearest,
        };

        // BACKCORD port (patch 10): a scaled picture with round corners
        // (any scale factor but 1, as 125% and 150% on Windows) is filled
        // as its rounded rectangle with the picture as the pattern. Stock,
        // `draw_pixmap` fills the whole rectangle: square avatars.
        if border_radius.iter().any(|radius| *radius > 0.0) {
            let scale = transform.sx.abs().max(f32::EPSILON);
            let path = crate::engine::rounded_rectangle(
                bounds,
                border_radius.map(|radius| radius / scale),
            );
            let pattern = tiny_skia::Pattern::new(
                image,
                tiny_skia::SpreadMode::Pad,
                quality,
                opacity,
                tiny_skia::Transform::from_row(
                    width_scale,
                    0.0,
                    0.0,
                    height_scale,
                    bounds.x,
                    bounds.y,
                ),
            );
            pixels.fill_path(
                &path,
                &tiny_skia::Paint {
                    shader: pattern,
                    anti_alias: true,
                    ..Default::default()
                },
                tiny_skia::FillRule::Winding,
                transform,
                None,
            );
            return;
        }

        let transform = transform.pre_scale(width_scale, height_scale);

        pixels.draw_pixmap(
            (bounds.x / width_scale) as i32,
            (bounds.y / height_scale) as i32,
            image,
            &tiny_skia::PixmapPaint {
                quality,
                opacity,
                ..Default::default()
            },
            transform,
            None,
        );
    }

    /// Whether `handle`'s picture is opaque all over, as far as that's known
    /// without decoding it.
    pub fn opaque(&self, handle: &raster::Handle) -> bool {
        native(handle).is_some_and(|image| {
            self.opaque.borrow_mut().of(handle.id(), image.data())
        })
    }

    /// After a frame: `shown` are the pictures in its layers, each by its
    /// handle and the size it's drawn at ([`shown_at`]).
    pub fn trim_cache(&mut self, shown: &FxHashSet<Shown>) {
        self.cache.borrow_mut().trim();
        self.opaque.borrow_mut().trim(shown);
        self.resized.borrow_mut().trim(shown);
    }
}

/// BACKCORD port: an `Rgba` handle's pixels are taken to be in tiny-skia's
/// own format already, premultiplied BGRA as this renderer stores them, and
/// drawn from the handle's bytes: no converted copy in the cache, nothing to
/// convert again after a frame whose damage missed the image (the cache
/// keeps only images drawn in the last frame). Only the BACKCORD port makes
/// `Rgba` handles, and it makes them in this format (`pictures::handle`,
/// `pictures::shared`, its fitter's copies, video frames). A handle of
/// straight RGBA bytes made anywhere else would draw with red and blue
/// swapped and nothing would say so.
fn native(handle: &raster::Handle) -> Option<tiny_skia::PixmapRef<'_>> {
    match handle {
        raster::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } => tiny_skia::PixmapRef::from_bytes(pixels, *width, *height),
        _ => None,
    }
}

#[derive(Debug, Default)]
struct Cache {
    entries: FxHashMap<raster::Id, Option<Entry>>,
    hits: FxHashSet<raster::Id>,
}

/// BACKCORD port (patch 19): whether each picture drawn in this frame or in
/// its layers is opaque all over, and those drawn in this one.
#[derive(Debug, Default)]
struct Opaque {
    known: FxHashMap<raster::Id, bool>,
    hits: FxHashSet<raster::Id>,
}

impl Opaque {
    /// Whether the picture `id`, of premultiplied `pixels`, is opaque all
    /// over: looked at once while it's drawn frame after frame.
    fn of(&mut self, id: raster::Id, pixels: &[u8]) -> bool {
        let _ = self.hits.insert(id);
        *self
            .known
            .entry(id)
            .or_insert_with(|| opaque(pixels))
    }

    /// Forgets the pictures the frame neither drew nor holds in its layers
    /// (`shown`), as [`Resized::trim`] does: a frame that redraws a moving
    /// GIF alone keeps what it knows of the pictures round it, which the
    /// next scroll draws without looking at their pixels again.
    fn trim(&mut self, shown: &FxHashSet<Shown>) {
        let in_layers: FxHashSet<raster::Id> =
            shown.iter().map(|shown| shown.0).collect();
        self.known.retain(|key, _| {
            self.hits.contains(key) || in_layers.contains(key)
        });
        self.hits.clear();
    }
}

/// Whether every one of these pixels is opaque, many looked at at once: a
/// video's picture is a new one each frame.
fn opaque(pixels: &[u8]) -> bool {
    pixels.chunks(1024).all(|some| {
        let all = some.chunks_exact(4).fold(u32::MAX, |all, pixel| {
            all & u32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]])
        });
        all >> 24 == 255
    })
}

/// BACKCORD port (patch 24): pictures drawn at a size other than their own
/// (all of them at a zoom other than 100%), each scaled once to the whole
/// pixels it covers and copied in from then on, kept while it's in the
/// frame's layers at that size. Scaling them through tiny-skia's pattern pipeline on every
/// frame made a scrolled frame of a picture-heavy channel at 110% cost
/// 17 ms rather than 1. A picture drawn at its own size has no copy.
#[derive(Debug, Default)]
struct Resized {
    copies: FxHashMap<Shown, Vec<u8>>,
    hits: FxHashSet<Shown>,
}

/// BACKCORD port (patch 36): how many times the frame's pixels a picture may
/// cover and still have a copy of all of it kept. The picture viewer's, at
/// eight times its fitted size, took hundreds of megabytes at each step. One
/// larger than the frame keeps none either while it covers as many times
/// what shows of it: a GIF zoomed in a small box is new on every frame.
const MOST_KEPT: u64 = 4;

/// BACKCORD port (patch 24): a picture as drawn: its handle, the whole
/// pixels it covers across and down, and whether it's sampled nearest.
pub type Shown = (raster::Id, u32, u32, bool);

/// Whether `transform` neither turns nor mirrors: a picture is then copied
/// in on whole pixels, inside the clip; any other is drawn all over the
/// target it's handed (`engine::clipped`).
pub fn unrotated(transform: tiny_skia::Transform) -> bool {
    transform.kx == 0.0 && transform.ky == 0.0 && transform.sx > 0.0 && transform.sy > 0.0
}

/// The whole pixels (left, top, right, bottom) a picture at `bounds`
/// covers under `transform` (unrotated): its corner on the nearest pixel,
/// its size rounded. Its size doesn't change with where it is, so a list
/// scrolled by fractions of a pixel (any at 110%) neither scales it anew
/// nor has its edges flicker by a pixel.
pub fn whole_span(bounds: Rectangle, transform: tiny_skia::Transform) -> (i32, i32, i32, i32) {
    let left = (bounds.x * transform.sx + transform.tx).round() as i32;
    let top = (bounds.y * transform.sy + transform.ty).round() as i32;
    (
        left,
        top,
        left + (bounds.width * transform.sx).round() as i32,
        top + (bounds.height * transform.sy).round() as i32,
    )
}

/// BACKCORD port (patch 24): a picture at `bounds` in a frame at `scale`, as
/// [`Resized`] keeps its copy.
pub fn shown_at(image: &raster::Image, bounds: Rectangle, scale: f32) -> Shown {
    let (left, top, right, bottom) =
        whole_span(bounds, tiny_skia::Transform::from_scale(scale, scale));
    (
        image.handle.id(),
        (right - left).max(0) as u32,
        (bottom - top).max(0) as u32,
        image.filter_method == raster::FilterMethod::Nearest,
    )
}

impl Resized {
    /// `image`'s pixels as `shown`, scaled the first time.
    fn of(&mut self, shown: Shown, image: tiny_skia::PixmapRef<'_>) -> &[u8] {
        let _ = self.hits.insert(shown);
        let (_, width, height, nearest) = shown;
        self.copies.entry(shown).or_insert_with(|| {
            crate::blit::resized(
                image.data(),
                image.width(),
                image.height(),
                width,
                height,
                nearest,
            )
        })
    }

    /// Lets go of the copies of pictures the frame doesn't show as they
    /// were made: drawn in it, or in its layers outside what it drew (a
    /// frame that redraws a moving GIF alone keeps the copies round it).
    fn trim(&mut self, shown: &FxHashSet<Shown>) {
        self.copies
            .retain(|key, _| self.hits.contains(key) || shown.contains(key));
        self.hits.clear();
    }
}

impl Cache {
    pub fn allocate(
        &mut self,
        handle: &raster::Handle,
    ) -> Result<tiny_skia::PixmapRef<'_>, raster::Error> {
        let id = handle.id();

        if let hash_map::Entry::Vacant(entry) = self.entries.entry(id) {
            let image = match graphics::image::load(handle) {
                Ok(image) => image,
                Err(error) => {
                    let _ = entry.insert(None);

                    return Err(error);
                }
            };

            if image.width() == 0 || image.height() == 0 {
                return Err(raster::Error::Empty);
            }

            let mut buffer =
                vec![0u32; image.width() as usize * image.height() as usize];

            for (i, pixel) in image.pixels().enumerate() {
                let [r, g, b, a] = pixel.0;

                buffer[i] = bytemuck::cast(
                    tiny_skia::ColorU8::from_rgba(b, g, r, a).premultiply(),
                );
            }

            let _ = entry.insert(Some(Entry {
                width: image.width(),
                height: image.height(),
                pixels: buffer,
            }));
        }

        let _ = self.hits.insert(id);

        Ok(self
            .entries
            .get(&id)
            .unwrap()
            .as_ref()
            .map(|entry| {
                tiny_skia::PixmapRef::from_bytes(
                    bytemuck::cast_slice(&entry.pixels),
                    entry.width,
                    entry.height,
                )
                .expect("Build pixmap from image bytes")
            })
            .expect("Image should be allocated"))
    }

    fn trim(&mut self) {
        self.entries.retain(|key, _| self.hits.contains(key));
        self.hits.clear();
    }
}

#[derive(Debug)]
struct Entry {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_see_through_pixel_anywhere_is_found() {
        let mut pixels = [7, 8, 9, 255].repeat(700);
        assert!(super::opaque(&pixels) && super::opaque(&[]));
        for at in [0, 1, 255, 256, 511, 512, 698, 699] {
            pixels[at * 4 + 3] = 254;
            assert!(!super::opaque(&pixels), "at {at}");
            pixels[at * 4 + 3] = 255;
        }
    }

    #[test]
    fn a_picture_left_out_of_the_damage_but_in_the_layers_stays_known() {
        let pixels = [0, 0, 0, 255];
        let handle = || raster::Handle::from_rgba(1, 1, pixels.to_vec()).id();
        let (drawn, around, gone) = (handle(), handle(), handle());
        let mut opaque = Opaque::default();
        for id in [drawn, around, gone] {
            assert!(opaque.of(id, &pixels));
        }
        opaque.trim(&FxHashSet::default());
        // The next frame redraws one picture alone; another is still in its
        // layers, and the third has left them.
        let _ = opaque.of(drawn, &pixels);
        let shown = FxHashSet::from_iter([(around, 1, 1, false)]);
        opaque.trim(&shown);
        assert!(opaque.known.contains_key(&drawn));
        assert!(opaque.known.contains_key(&around));
        assert!(!opaque.known.contains_key(&gone));
    }

    /// BACKCORD port (patch 36): a picture zoomed far past the frame draws
    /// what its whole copy would, with no such copy made.
    #[test]
    fn a_picture_zoomed_past_the_frame_is_scaled_only_where_it_shows() {
        let source: Vec<u8> = (0..16 * 16_u32)
            .flat_map(|at| (0xff00_0000 | (at * 0x0003_0507)).to_le_bytes())
            .collect();
        let handle = raster::Handle::from_rgba(16, 16, source.clone());
        let clip = Rectangle {
            x: 10.0,
            y: 20.0,
            width: 60.0,
            height: 50.0,
        };
        let framed = |draw: &mut dyn FnMut(&mut tiny_skia::PixmapMut<'_>)| {
            let mut frame = vec![0xff20_1d1c_u32; 100 * 100];
            let mut pixels = tiny_skia::PixmapMut::from_bytes(
                bytemuck::cast_slice_mut(&mut frame),
                100,
                100,
            )
            .expect("pixmap");
            draw(&mut pixels);
            frame
        };
        let mut pipeline = Pipeline::new();
        let mut drawn = |side: u16| {
            let frame = framed(&mut |pixels| {
                pipeline.draw(
                    &handle,
                    raster::FilterMethod::Linear,
                    Rectangle {
                        x: -50.0,
                        y: -30.0,
                        width: f32::from(side),
                        height: f32::from(side),
                    },
                    1.0,
                    pixels,
                    tiny_skia::Transform::identity(),
                    clip,
                    [0.0; 4],
                );
            });
            (frame, pipeline.resized.borrow().copies.len())
        };
        // Far past the frame, and past it and what the clip shows.
        for side in [1200_u16, 150] {
            let (zoomed, kept) = drawn(side);
            assert_eq!(kept, 0, "{side}");
            let across = u32::from(side);
            let whole = crate::blit::resized(&source, 16, 16, across, across, false);
            let expected = framed(&mut |pixels| {
                crate::blit::blit(
                    &whole, across, across, -50, -30, clip, [0.0; 4], 256, true, pixels,
                );
            });
            assert!(zoomed == expected, "other pixels than the whole copy's");
        }
        // One no larger than the frame is scaled once and kept.
        assert_eq!(drawn(90).1, 1);
    }
}
