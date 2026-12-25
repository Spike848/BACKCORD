use crate::core::alignment;
use crate::core::text::{Alignment, Shaping};
use crate::core::{Color, Font, Pixels, Point, Rectangle, Transformation};
use crate::graphics::text::cache::{self, Cache};
use crate::graphics::text::editor;
use crate::graphics::text::font_system;
use crate::graphics::text::paragraph;

use rustc_hash::{FxHashMap, FxHashSet};
use std::borrow::Cow;
use std::cell::RefCell;
use std::hash::Hash;

#[derive(Debug)]
pub struct Pipeline {
    glyph_cache: GlyphCache,
    cache: RefCell<Cache>,
    /// BACKCORD port (patch 33): the texts drawn from `cache` since it was
    /// trimmed last.
    laid_out: FxHashSet<cache::KeyHash>,
    // BACKCORD port (patch 16): one scaler context for every glyph drawn,
    // so its fonts and hinting instances stay between draws; see `draw`.
    swash: cosmic_text::SwashCache,
}

impl Pipeline {
    pub fn new() -> Self {
        Pipeline {
            glyph_cache: GlyphCache::new(),
            cache: RefCell::new(Cache::new()),
            laid_out: FxHashSet::default(),
            swash: cosmic_text::SwashCache::new(),
        }
    }

    // TODO: Shared engine
    #[allow(dead_code)]
    pub fn load_font(&mut self, bytes: Cow<'static, [u8]>) {
        font_system()
            .write()
            .expect("Write font system")
            .load_font(bytes);

        self.cache = RefCell::new(Cache::new());
    }

    pub fn draw_paragraph(
        &mut self,
        paragraph: &paragraph::Weak,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let Some(paragraph) = paragraph.upgrade() else {
            return;
        };

        let mut font_system = font_system().write().expect("Write font system");

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            &mut self.swash,
            paragraph.buffer(),
            position,
            color,
            pixels,
            clip_bounds,
            transformation,
        );
    }

    pub fn draw_editor(
        &mut self,
        editor: &editor::Weak,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let Some(editor) = editor.upgrade() else {
            return;
        };

        let mut font_system = font_system().write().expect("Write font system");

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            &mut self.swash,
            editor.buffer(),
            position,
            color,
            pixels,
            clip_bounds,
            transformation,
        );
    }

    pub fn draw_cached(
        &mut self,
        content: &str,
        bounds: Rectangle,
        color: Color,
        size: Pixels,
        line_height: Pixels,
        font: Font,
        align_x: Alignment,
        align_y: alignment::Vertical,
        shaping: Shaping,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let line_height = f32::from(line_height);

        let mut font_system = font_system().write().expect("Write font system");
        let font_system = font_system.raw();

        let key = cache::Key {
            bounds: bounds.size(),
            content,
            font,
            size: size.into(),
            line_height,
            shaping,
            align_x,
        };

        let (hash, entry) = self.cache.get_mut().allocate(font_system, key);
        let _ = self.laid_out.insert(hash);

        let width = entry.min_bounds.width;
        let height = entry.min_bounds.height;

        let x = match align_x {
            Alignment::Default | Alignment::Left | Alignment::Justified => {
                bounds.x
            }
            Alignment::Center => bounds.x - width / 2.0,
            Alignment::Right => bounds.x - width,
        };

        let y = match align_y {
            alignment::Vertical::Top => bounds.y,
            alignment::Vertical::Center => bounds.y - height / 2.0,
            alignment::Vertical::Bottom => bounds.y - height,
        };

        draw(
            font_system,
            &mut self.glyph_cache,
            &mut self.swash,
            &entry.buffer,
            Point::new(x, y),
            color,
            pixels,
            clip_bounds,
            transformation,
        );
    }

    pub fn draw_raw(
        &mut self,
        buffer: &cosmic_text::Buffer,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let mut font_system = font_system().write().expect("Write font system");

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            &mut self.swash,
            buffer,
            position,
            color,
            pixels,
            clip_bounds,
            transformation,
        );
    }

    pub fn trim_cache(&mut self) {
        // BACKCORD port (patch 33): once this many were drawn, those not
        // among them go. Stock let go of every text a frame didn't draw, so
        // a frame that drew one small moving part had all the others laid
        // out again by the next that showed them.
        if self.laid_out.len() > TEXTS_KEPT {
            self.cache.get_mut().trim();
            self.laid_out.clear();
        }
        self.glyph_cache.trim();
    }
}

/// How many different texts are drawn before the ones not among them go.
const TEXTS_KEPT: usize = 256;

/// BACKCORD port: a text's place without what the arithmetic lost: at 125%
/// or 150% a list's rows come out a hair under the whole pixel or over it as
/// it scrolls, and a glyph, put on the pixel its place is in, would jump one
/// up and back. As in iced_wgpu's `text.rs`.
fn settled(place: f32) -> f32 {
    (place * 64.0).round() / 64.0
}

/// BACKCORD port: a place above the frame's top as whole pixels up: glyphs
/// have their place's fraction cut off, which there would take them a pixel
/// down against the same text further down.
fn whole_down(place: f32) -> f32 {
    if place < 0.0 { place.floor() } else { place }
}

fn draw(
    font_system: &mut cosmic_text::FontSystem,
    glyph_cache: &mut GlyphCache,
    swash: &mut cosmic_text::SwashCache,
    buffer: &cosmic_text::Buffer,
    position: Point,
    color: Color,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    clip_bounds: Rectangle,
    transformation: Transformation,
) {
    // BACKCORD port: on the pixel it belongs on; see `settled`.
    let position = position * transformation;
    let position =
        Point::new(settled(position.x), whole_down(settled(position.y)));
    let scale = transformation.scale_factor();
    // BACKCORD port (patch 29): the colour once, not for each glyph.
    let [r, g, b, _] = color.into_rgba8();
    let (top, bottom) = (clip_bounds.y, clip_bounds.y + clip_bounds.height);

    // BACKCORD port (patch 16): the pipeline's scaler context. Stock made a
    // new one for each text drawn, so each glyph not yet in the glyph cache
    // set up its font's hinting anew (running the font's programs), which
    // cost several times the glyph's own rasterizing.

    for run in buffer.layout_runs() {
        // BACKCORD port (patch 29): a line clear of the clip draws nothing,
        // so none of its glyphs is looked up. Stock looked up every glyph of
        // a text any part of which was drawn again: all of a long message's
        // for the strip a scroll shows or a cursor blinks in. A glyph may
        // rise or hang past its line, by as much as its own size here.
        let line_top = position.y + run.line_top * scale;
        let line_bottom = line_top + run.line_height * scale;
        if line_bottom <= top || line_top >= bottom {
            let past = run
                .glyphs
                .iter()
                .map(|glyph| glyph.font_size)
                .fold(run.line_height, f32::max)
                * scale;
            if line_bottom + past <= top || line_top - past >= bottom {
                continue;
            }
        }

        for glyph in run.glyphs {
            let physical_glyph =
                glyph.physical((position.x, position.y), scale);

            if let Some((buffer, placement)) = glyph_cache.allocate(
                physical_glyph.cache_key,
                glyph
                    .color_opt
                    .map_or([r, g, b], |own| [own.r(), own.g(), own.b()]),
                font_system,
                swash,
            ) {
                let opacity = color.a
                    * glyph
                        .color_opt
                        .map(|c| c.a() as f32 / 255.0)
                        .unwrap_or(1.0);

                // BACKCORD port: copied in directly; see `crate::blit`.
                crate::blit::blit(
                    buffer,
                    placement.width,
                    placement.height,
                    physical_glyph.x + placement.left,
                    physical_glyph.y - placement.top
                        + (run.line_y * scale).round() as i32,
                    clip_bounds,
                    [0.0; 4],
                    (opacity.clamp(0.0, 1.0) * 256.0) as u32,
                    false,
                    pixels,
                );
            }
        }
    }
}

/// BACKCORD port (patch 33): things made once and kept while they're drawn:
/// once `ROOM` more have been made than were kept last time, those not drawn
/// since then go. Nothing goes while nothing new is made. Stock counted
/// frames: 300 of a small moving part, a second or two, and every glyph on
/// the screen outside it went, all rasterized again by the next scroll. So
/// does `ROOM_BYTES` more: a few thousand emoji take tens of megabytes.
#[derive(Debug, Clone)]
struct Kept<K, V> {
    entries: FxHashMap<K, Used<V>>,
    /// The trims so far that let something go or could have.
    trims: usize,
    /// How many were kept by the last one.
    stayed: usize,
    /// What they all take, and what those kept by the last one did.
    bytes: usize,
    stayed_bytes: usize,
}

/// BACKCORD port (patch 33): what a thing kept takes besides itself.
trait Bytes {
    fn bytes(&self) -> usize;
}

impl Bytes for Glyph {
    fn bytes(&self) -> usize {
        std::mem::size_of_val(self.pixels.as_slice())
    }
}

impl Bytes for Shape {
    fn bytes(&self) -> usize {
        self.coverage.len()
    }
}

/// BACKCORD port (patch 29): each says itself when it was last drawn, so
/// drawing one asks the map once. Stock asked three times: for its place,
/// for its pixels, and a set of those drawn since the last trim.
#[derive(Debug, Clone)]
struct Used<V> {
    value: V,
    /// The trim it was last drawn before.
    at: usize,
}

impl<K: Eq + Hash, V: Bytes> Kept<K, V> {
    const ROOM: usize = 4 * 1024;
    const ROOM_BYTES: usize = 8 * 1024 * 1024;

    fn new() -> Self {
        Self {
            entries: FxHashMap::default(),
            trims: 0,
            stayed: 0,
            bytes: 0,
            stayed_bytes: 0,
        }
    }

    /// The one kept as `key`, or `make`'s, kept from now on.
    fn of(&mut self, key: K, make: impl FnOnce() -> V) -> &V {
        let trims = self.trims;
        let bytes = &mut self.bytes;
        let used = self.entries.entry(key).or_insert_with(|| {
            let value = make();
            *bytes += value.bytes();
            Used { value, at: trims }
        });
        used.at = trims;
        &used.value
    }

    fn trim(&mut self) {
        if self.entries.len() <= self.stayed + Self::ROOM
            && self.bytes <= self.stayed_bytes + Self::ROOM_BYTES
        {
            return;
        }
        let trims = self.trims;
        self.entries.retain(|_, used| used.at == trims);
        self.stayed = self.entries.len();
        self.bytes =
            self.entries.values().map(|used| used.value.bytes()).sum();
        self.stayed_bytes = self.bytes;
        self.entries.shrink_to(self.stayed + Self::ROOM);
        self.trims += 1;
    }
}

/// A glyph's pixels in a colour, and where they go.
#[derive(Debug, Clone)]
struct Glyph {
    pixels: Vec<u32>,
    placement: cosmic_text::Placement,
}

/// How much of each pixel a glyph covers, whatever its colour.
#[derive(Debug, Clone)]
struct Shape {
    coverage: Vec<u8>,
    placement: cosmic_text::Placement,
}

#[derive(Debug, Clone)]
struct GlyphCache {
    glyphs: Kept<(cosmic_text::CacheKey, [u8; 3]), Glyph>,
    /// BACKCORD port (patch 33): the glyphs as rasterized, apart from their
    /// colour, as patch 28 keeps shadows. Stock rasterized a text's glyphs
    /// again for each colour, so on every frame of a name lighting up.
    shapes: Kept<cosmic_text::CacheKey, Shape>,
    /// The glyphs asked for, and those rasterized, for the tests.
    #[cfg(test)]
    asked: usize,
    #[cfg(test)]
    rasterized: usize,
}

impl GlyphCache {
    fn new() -> Self {
        Self {
            glyphs: Kept::new(),
            shapes: Kept::new(),
            #[cfg(test)]
            asked: 0,
            #[cfg(test)]
            rasterized: 0,
        }
    }

    fn allocate(
        &mut self,
        cache_key: cosmic_text::CacheKey,
        rgb: [u8; 3],
        font_system: &mut cosmic_text::FontSystem,
        swash: &mut cosmic_text::SwashCache,
    ) -> Option<(&[u8], cosmic_text::Placement)> {
        #[cfg(test)]
        {
            self.asked += 1;
        }

        let shapes = &mut self.shapes;
        #[cfg(test)]
        let rasterized = &mut self.rasterized;
        let glyph = self.glyphs.of((cache_key, rgb), || {
            // One rasterized already, drawn in a new colour, is only
            // coloured.
            if shapes.entries.contains_key(&cache_key) {
                return tinted(shapes.of(cache_key, no_shape), rgb);
            }
            #[cfg(test)]
            {
                *rasterized += 1;
            }
            match rasterize(cache_key, font_system, swash) {
                Rasterized::Shape(shape) => {
                    tinted(shapes.of(cache_key, || shape), rgb)
                }
                Rasterized::Coloured(glyph) => glyph,
            }
        });

        if glyph.pixels.is_empty() {
            return None;
        }

        Some((
            bytemuck::cast_slice(glyph.pixels.as_slice()),
            glyph.placement,
        ))
    }

    pub fn trim(&mut self) {
        self.glyphs.trim();
        self.shapes.trim();
    }
}

/// A glyph fresh from the scaler: one that takes the text's colour, or one
/// with its own (an emoji).
enum Rasterized {
    Shape(Shape),
    Coloured(Glyph),
}

/// A glyph that draws nothing.
fn no_shape() -> Shape {
    Shape {
        coverage: Vec::new(),
        placement: cosmic_text::Placement {
            left: 0,
            top: 0,
            width: 0,
            height: 0,
        },
    }
}

/// `shape` in a colour, premultiplied in the frame's byte order.
fn tinted(shape: &Shape, [r, g, b]: [u8; 3]) -> Glyph {
    Glyph {
        pixels: shape
            .coverage
            .iter()
            .map(|&alpha| {
                bytemuck::cast(
                    tiny_skia::ColorU8::from_rgba(b, g, r, alpha).premultiply(),
                )
            })
            .collect(),
        placement: shape.placement,
    }
}

/// A glyph's shape, or its pixels when it has colours of its own,
/// premultiplied in the frame's byte order, and where they go.
fn rasterize(
    cache_key: cosmic_text::CacheKey,
    font_system: &mut cosmic_text::FontSystem,
    swash: &mut cosmic_text::SwashCache,
) -> Rasterized {
    // BACKCORD port (patch 27): a glyph that draws nothing (a space) or can't
    // be drawn is kept too, as an empty entry, rather than asked of swash
    // again on every draw.
    // TODO: Outline support
    let Some(image) = swash.get_image_uncached(font_system, cache_key) else {
        return Rasterized::Shape(no_shape());
    };

    let placement = image.placement;
    let glyph_size = placement.width as usize * placement.height as usize;

    if glyph_size == 0 {
        return Rasterized::Shape(Shape {
            coverage: Vec::new(),
            placement,
        });
    }

    match image.content {
        cosmic_text::SwashContent::Mask => {
            let mut coverage = image.data;
            coverage.truncate(glyph_size);
            Rasterized::Shape(Shape {
                coverage,
                placement,
            })
        }
        cosmic_text::SwashContent::Color => Rasterized::Coloured(Glyph {
            // TODO: Blend alpha
            pixels: image
                .data
                .chunks_exact(4)
                .take(glyph_size)
                .map(|pixel| {
                    bytemuck::cast(
                        tiny_skia::ColorU8::from_rgba(
                            pixel[2], pixel[1], pixel[0], pixel[3],
                        )
                        .premultiply(),
                    )
                })
                .collect(),
            placement,
        }),
        // TODO: never asked for; as stock, drawn as nothing.
        cosmic_text::SwashContent::SubpixelMask => {
            Rasterized::Shape(no_shape())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Size;
    use crate::core::text::{LineHeight, Paragraph as _, Wrapping};
    use crate::graphics::text::Paragraph;

    fn lines(count: usize) -> Paragraph {
        let content =
            vec!["gjpqy \u{c1}\u{c9} Sphinx of quartz"; count].join("\n");
        Paragraph::with_text(crate::core::Text {
            content: &content,
            bounds: Size::new(300.0, f32::INFINITY),
            size: Pixels(14.0),
            line_height: LineHeight::default(),
            font: Font::DEFAULT,
            align_x: Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: Shaping::Basic,
            wrapping: Wrapping::None,
        })
    }

    /// `paragraph` at `y` through `clip` in a 300 by 200 frame: its pixels,
    /// and how many glyphs were asked for.
    fn drawn(
        pipeline: &mut Pipeline,
        paragraph: &Paragraph,
        y: f32,
        clip: Rectangle,
    ) -> (Vec<u32>, usize) {
        let mut frame = vec![0xff20_1d1c_u32; 300 * 200];
        let mut pixels = tiny_skia::PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(&mut frame),
            300,
            200,
        )
        .expect("pixmap");
        let asked = pipeline.glyph_cache.asked;
        pipeline.draw_paragraph(
            &paragraph.downgrade(),
            Point::new(4.0, y),
            Color::WHITE,
            &mut pixels,
            clip,
            Transformation::IDENTITY,
        );
        (frame, pipeline.glyph_cache.asked - asked)
    }

    /// BACKCORD port: scrolled by whole pixels at 125%, up past the frame's
    /// top too, a text has the same pixels, moved.
    #[test]
    fn a_text_scrolled_by_whole_pixels_keeps_its_shape() {
        let mut pipeline = Pipeline::new();
        let text = lines(1);
        let mut shown = |pixels: u16| {
            let mut frame = vec![0xff20_1d1c_u32; 300 * 200];
            let mut pixmap = tiny_skia::PixmapMut::from_bytes(
                bytemuck::cast_slice_mut(&mut frame),
                300,
                200,
            )
            .expect("pixmap");
            let away = -f32::from(pixels) / 1.25;
            pipeline.draw_paragraph(
                &text.downgrade(),
                Point::new(4.0, 4100.4),
                Color::WHITE,
                &mut pixmap,
                Rectangle::new(Point::ORIGIN, Size::new(300.0, 200.0)),
                Transformation::scale(1.25)
                    * Transformation::translate(0.0, away),
            );
            frame
        };
        // From 100.5 down the frame, a pixel at a time, to 2.5 above it.
        let first = shown(5025);
        for up in 0..104_u16 {
            let now = shown(5025 + up);
            let up = usize::from(up);
            assert!(now[..(200 - up) * 300] == first[up * 300..], "{up} up");
        }
    }

    /// BACKCORD port (patch 29): a strip of a long text asks only for the
    /// glyphs of the lines at it, and has the pixels the whole text has
    /// there.
    #[test]
    fn a_strip_of_a_long_text_looks_up_only_its_own_lines() {
        let mut pipeline = Pipeline::new();
        let text = lines(300);
        let whole = Rectangle::new(Point::ORIGIN, Size::new(300.0, 200.0));
        let y = -1503.4;
        let (all, shown) = drawn(&mut pipeline, &text, y, whole);
        for top in 60..90_u16 {
            let strip = Rectangle {
                y: f32::from(top),
                height: 20.0,
                ..whole
            };
            let (part, asked) = drawn(&mut pipeline, &text, y, strip);
            assert!(asked > 0 && asked < shown / 2, "{asked} of {shown}");
            let rows = usize::from(top) * 300..usize::from(top + 20) * 300;
            assert!(part[rows.clone()] == all[rows], "at {top}");
        }
        let (_, every) = drawn(
            &mut pipeline,
            &text,
            y,
            Rectangle {
                y: -1e5,
                height: 2e5,
                ..whole
            },
        );
        assert!(shown < every / 10, "{shown} of {every}");
    }

    /// BACKCORD port (patch 33): glyphs stay however many frames draw only
    /// something else, and go once enough new ones were made without them.
    #[test]
    fn glyphs_stay_while_a_small_part_moves() {
        let mut pipeline = Pipeline::new();
        let whole = Rectangle::new(Point::ORIGIN, Size::new(300.0, 200.0));
        let text = lines(1);
        let (first, _) = drawn(&mut pipeline, &text, 10.0, whole);
        let made = pipeline.glyph_cache.rasterized;
        assert!(made > 0);
        for _ in 0..5_000 {
            pipeline.trim_cache();
        }
        let (again, _) = drawn(&mut pipeline, &text, 10.0, whole);
        assert!(first == again);
        assert_eq!(pipeline.glyph_cache.rasterized, made);

        let mut kept = Kept::<usize, usize>::new();
        let room = Kept::<usize, usize>::ROOM;
        for at in 0..room * 8 {
            assert_eq!(*kept.of(at, || at), at);
            // One is drawn all along.
            assert_eq!(*kept.of(0, || usize::MAX), 0);
            kept.trim();
            assert!(kept.entries.len() <= room * 2 + 2);
        }
        assert!(!kept.entries.contains_key(&1), "not drawn since long");
    }

    impl Bytes for usize {
        fn bytes(&self) -> usize {
            0
        }
    }

    impl Bytes for Vec<u8> {
        fn bytes(&self) -> usize {
            self.len()
        }
    }

    /// BACKCORD port (patch 33): a few large glyphs, emoji, go by what they
    /// take, long before there are thousands; one still drawn stays.
    #[test]
    fn large_glyphs_go_by_their_bytes() {
        const EACH: usize = 64 * 1024;
        let mut kept = Kept::<usize, Vec<u8>>::new();
        let room = Kept::<usize, Vec<u8>>::ROOM_BYTES;
        for at in 0..1_000 {
            let _ = kept.of(at, || vec![0; EACH]);
            let _ = kept.of(0, || panic!("drawn all along, and made again"));
            kept.trim();
            let held = kept.entries.len() * EACH;
            assert_eq!(kept.bytes, held);
            assert!(held <= 2 * (room + EACH));
        }
    }

    /// BACKCORD port (patch 33): a text whose colour moves is rasterized
    /// once, and drawn as a new pipeline draws it.
    #[test]
    fn a_text_whose_colour_moves_is_rasterized_once() {
        let text = lines(1);
        let draw = |pipeline: &mut Pipeline, red: u8| {
            let mut frame = vec![0xff20_1d1c_u32; 300 * 200];
            let mut pixels = tiny_skia::PixmapMut::from_bytes(
                bytemuck::cast_slice_mut(&mut frame),
                300,
                200,
            )
            .expect("pixmap");
            pipeline.draw_paragraph(
                &text.downgrade(),
                Point::new(4.0, 10.0),
                Color::from_rgb8(red, 90, 200),
                &mut pixels,
                Rectangle::new(Point::ORIGIN, Size::new(300.0, 200.0)),
                Transformation::IDENTITY,
            );
            frame
        };
        let mut pipeline = Pipeline::new();
        let first = draw(&mut pipeline, 0);
        let made = pipeline.glyph_cache.rasterized;
        assert!(made > 0);
        for red in 1..60 {
            let frame = draw(&mut pipeline, red);
            assert!(frame == draw(&mut Pipeline::new(), red));
            assert!(red < 30 || frame != first);
        }
        assert_eq!(pipeline.glyph_cache.rasterized, made);
    }
}
