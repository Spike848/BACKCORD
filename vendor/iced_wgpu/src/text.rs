use crate::core::alignment;
use crate::core::text::Alignment;
use crate::core::{Rectangle, Size, Transformation};
use crate::graphics::cache;
use crate::graphics::color;
use crate::graphics::text::cache::{self as text_cache, Cache as BufferCache};
use crate::graphics::text::{Editor, Paragraph, font_system, to_color};

use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::collections::hash_map;
use std::sync::atomic::{self, AtomicU64};
use std::sync::{self, Arc, RwLock};

pub use crate::graphics::Text;

const COLOR_MODE: cryoglyph::ColorMode = if color::GAMMA_CORRECTION {
    cryoglyph::ColorMode::Accurate
} else {
    cryoglyph::ColorMode::Web
};

/// BACKCORD port: the frames that prepared some text between two trims of
/// the windows' atlas, at most.
const MOST_FRAMES: u32 = 120;

/// BACKCORD port: how many frames' worth of changed words come between two
/// trims of the windows' atlas, at most: scrolling fills it no further.
const MOST_CHANGED: usize = 4;

/// BACKCORD port: how far inside its layer, in pixels, a text has to be for
/// a scroll to move it as prepared: what a glyph draws past its text's box.
pub(crate) const MARGIN: f32 = 4.0;

/// BACKCORD port: the slots kept past those a frame used, for its groups to
/// move among.
const SPARE: usize = 4;

/// BACKCORD port: how far from whole pixels a move may be and still be one:
/// what a long list's places lose to rounding.
const ROUNDING: f32 = 1.0 / 64.0;

/// BACKCORD port: the part of its layer's height a text cut by the layer's
/// top or bottom is taller than, to be prepared past them ([`Mark::reaches`]),
/// and how far past: a scroll shows that much more of it as prepared.
const ROOM: f32 = 0.25;

/// BACKCORD port: how many of the window's heights a renderer whose texts
/// reach past their layer has: its texts are at most a `ROOM` lower than
/// where the window has them, and end at most another past its foot.
const ROOMY: u32 = 2;

/// BACKCORD port: the texts prepared, and those kept from the frame before,
/// since `text_layers` was last asked.
static PREPARED: AtomicU64 = AtomicU64::new(0);
static REUSED: AtomicU64 = AtomicU64::new(0);

/// BACKCORD port: how many layers' texts every window's frames prepared, and
/// how many they drew again as they were or moved, since this was last asked.
pub fn text_layers() -> (u64, u64) {
    (
        PREPARED.swap(0, atomic::Ordering::Relaxed),
        REUSED.swap(0, atomic::Ordering::Relaxed),
    )
}

pub type Batch = Vec<Item>;

/// BACKCORD port: how many of its items `State::prepare` prepared, which
/// `State::render` counts.
pub(crate) fn groups(batch: &Batch) -> usize {
    batch
        .iter()
        .filter(|item| matches!(item, Item::Group { .. }))
        .count()
}

#[derive(Debug)]
pub enum Item {
    Group {
        transformation: Transformation,
        text: Vec<Text>,
    },
    Cached {
        transformation: Transformation,
        cache: Cache,
    },
}

#[derive(Debug, Clone)]
pub struct Cache {
    id: Id,
    group: cache::Group,
    text: Arc<[Text]>,
    version: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(u64);

impl Cache {
    pub fn new(group: cache::Group, text: Vec<Text>) -> Option<Self> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);

        if text.is_empty() {
            return None;
        }

        Some(Self {
            id: Id(NEXT_ID.fetch_add(1, atomic::Ordering::Relaxed)),
            group,
            text: Arc::from(text),
            version: 0,
        })
    }

    pub fn update(&mut self, text: Vec<Text>) {
        if self.text.is_empty() && text.is_empty() {
            return;
        }

        self.text = Arc::from(text);
        self.version += 1;
    }
}

struct Upload {
    renderer: cryoglyph::TextRenderer,
    buffer_cache: BufferCache,
    transformation: Transformation,
    version: usize,
    group_version: usize,
    text: sync::Weak<[Text]>,
    _atlas: sync::Weak<()>,
}

#[derive(Default)]
pub struct Storage {
    groups: FxHashMap<cache::Group, Group>,
    uploads: FxHashMap<Id, Upload>,
}

struct Group {
    atlas: cryoglyph::TextAtlas,
    version: usize,
    should_trim: bool,
    handle: Arc<()>, // Keeps track of active uploads
}

impl Storage {
    fn get(&self, cache: &Cache) -> Option<(&cryoglyph::TextAtlas, &Upload)> {
        if cache.text.is_empty() {
            return None;
        }

        self.groups
            .get(&cache.group)
            .map(|group| &group.atlas)
            .zip(self.uploads.get(&cache.id))
    }

    fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport: &cryoglyph::Viewport,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut crate::belt::StagingBelt,
        format: wgpu::TextureFormat,
        state: &cryoglyph::Cache,
        swash: &mut cryoglyph::SwashCache,
        cache: &Cache,
        new_transformation: Transformation,
        bounds: Rectangle,
    ) {
        let group_count = self.groups.len();

        let group = self.groups.entry(cache.group).or_insert_with(|| {
            log::debug!(
                "New text atlas: {:?} (total: {})",
                cache.group,
                group_count + 1
            );

            Group {
                atlas: cryoglyph::TextAtlas::with_color_mode(
                    device, queue, state, format, COLOR_MODE,
                ),
                version: 0,
                should_trim: false,
                handle: Arc::new(()),
            }
        });

        match self.uploads.entry(cache.id) {
            hash_map::Entry::Occupied(entry) => {
                let upload = entry.into_mut();

                if upload.version != cache.version
                    || upload.group_version != group.version
                    || upload.transformation != new_transformation
                {
                    if !cache.text.is_empty() {
                        let _ = prepare(
                            device,
                            queue,
                            viewport,
                            encoder,
                            belt,
                            &mut upload.renderer,
                            &mut group.atlas,
                            &mut upload.buffer_cache,
                            swash,
                            &cache.text,
                            bounds,
                            new_transformation,
                        );
                    }

                    // Only trim if glyphs have changed
                    group.should_trim =
                        group.should_trim || upload.version != cache.version;

                    upload.text = Arc::downgrade(&cache.text);
                    upload.version = cache.version;
                    upload.group_version = group.version;
                    upload.transformation = new_transformation;

                    upload.buffer_cache.trim();
                }
            }
            hash_map::Entry::Vacant(entry) => {
                let mut renderer = cryoglyph::TextRenderer::new(
                    &mut group.atlas,
                    device,
                    wgpu::MultisampleState::default(),
                    None,
                );

                let mut buffer_cache = BufferCache::new();

                if !cache.text.is_empty() {
                    let _ = prepare(
                        device,
                        queue,
                        viewport,
                        encoder,
                        belt,
                        &mut renderer,
                        &mut group.atlas,
                        &mut buffer_cache,
                        swash,
                        &cache.text,
                        bounds,
                        new_transformation,
                    );
                }

                let _ = entry.insert(Upload {
                    renderer,
                    buffer_cache,
                    transformation: new_transformation,
                    version: 0,
                    group_version: group.version,
                    text: Arc::downgrade(&cache.text),
                    _atlas: Arc::downgrade(&group.handle),
                });

                group.should_trim = cache.group.is_singleton();

                log::debug!(
                    "New text upload: {} (total: {})",
                    cache.id.0,
                    self.uploads.len()
                );
            }
        }
    }

    pub fn trim(&mut self) {
        self.uploads
            .retain(|_id, upload| upload.text.strong_count() > 0);

        self.groups.retain(|id, group| {
            let active_uploads = Arc::weak_count(&group.handle);

            if active_uploads == 0 {
                log::debug!("Dropping text atlas: {id:?}");

                return false;
            }

            if group.should_trim {
                log::trace!("Trimming text atlas: {id:?}");

                group.atlas.trim();
                group.should_trim = false;

                // We only need to worry about glyph fighting
                // when the atlas may be shared by multiple
                // uploads.
                if !id.is_singleton() {
                    log::debug!(
                        "Invalidating text atlas: {id:?} \
                        (uploads: {active_uploads})"
                    );

                    group.version += 1;
                }
            }

            true
        });
    }
}

pub struct Viewport(cryoglyph::Viewport);

impl Viewport {
    pub fn update(&mut self, queue: &wgpu::Queue, resolution: Size<u32>) {
        self.0.update(
            queue,
            cryoglyph::Resolution {
                width: resolution.width,
                height: resolution.height,
            },
        );
    }
}

#[derive(Clone)]
pub struct Pipeline {
    format: wgpu::TextureFormat,
    cache: cryoglyph::Cache,
    atlas: Arc<RwLock<Shared>>,
}

/// BACKCORD port: the atlas every window's text shares, and when to trim it.
struct Shared {
    atlas: cryoglyph::TextAtlas,
    upkeep: Upkeep,
}

/// BACKCORD port: when the shared atlas is trimmed. Preparing a text marks
/// its glyphs in use, and only a trim takes the marks away: until the next
/// one, no glyph of a text kept from an earlier frame can be evicted. A trim
/// is a new `version`, and a text prepared under an older one is prepared
/// again. (A larger atlas keeps every glyph where it was, and the shader
/// reads its size as it draws: growing changes nothing for a kept text.)
#[derive(Default)]
struct Upkeep {
    version: u64,
    /// The frame being drawn prepared some text.
    prepared: bool,
    /// The frames that did, since the last trim.
    frames: u32,
    /// The words the frame being drawn has, prepared or kept.
    drawn: usize,
    /// The words prepared as they had changed, since the last trim.
    changed: usize,
    /// A text found no room.
    full: bool,
    /// A text was drawn without some of its letters, which the next frame
    /// makes.
    unfinished: bool,
}

impl Upkeep {
    /// Ends a frame. Whether the atlas is trimmed now: at once when full,
    /// else after a few frames' worth of changes, so the glyphs marked stay
    /// about as many as a few frames show. Never after a frame that
    /// prepared nothing.
    fn due(&mut self) -> bool {
        let drawn = std::mem::take(&mut self.drawn);
        if !std::mem::take(&mut self.prepared) {
            return false;
        }
        self.frames += 1;
        if !self.full
            && self.frames < MOST_FRAMES
            && self.changed <= drawn * MOST_CHANGED
        {
            return false;
        }
        // Letters left out are still to be made: `Pipeline::unfinished` is
        // asked after this, and forgets them.
        *self = Self {
            version: self.version + 1,
            unfinished: self.unfinished,
            ..Self::default()
        };
        true
    }
}

impl Pipeline {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let cache = cryoglyph::Cache::new(device);
        let atlas = cryoglyph::TextAtlas::with_color_mode(
            device, queue, &cache, format, COLOR_MODE,
        );
        // BACKCORD port: what every `TextRenderer` here draws with. Stock
        // made it in the first frame.
        cache.make_pipeline(
            device,
            format,
            wgpu::MultisampleState::default(),
            None,
        );

        Pipeline {
            format,
            cache,
            atlas: Arc::new(RwLock::new(Shared {
                atlas,
                upkeep: Upkeep::default(),
            })),
        }
    }

    pub fn create_viewport(&self, device: &wgpu::Device) -> Viewport {
        Viewport(cryoglyph::Viewport::new(device, &self.cache))
    }

    /// BACKCORD port: how long the frame about to be drawn may take to make
    /// letters it hasn't drawn before; none for as long as they take.
    pub(crate) fn limit(&self, most: Option<std::time::Duration>) {
        let mut shared = self.atlas.write().expect("Write text atlas");
        shared.atlas.left = most;
    }

    /// BACKCORD port: whether letters were left out since this was asked.
    pub(crate) fn unfinished(&self) -> bool {
        let mut shared = self.atlas.write().expect("Write text atlas");
        std::mem::take(&mut shared.upkeep.unfinished)
    }

    pub fn trim(&self) {
        let mut shared = self.atlas.write().expect("Write text atlas");
        // BACKCORD port: stock trimmed after every frame.
        if shared.upkeep.due() {
            shared.atlas.trim();
        }
    }
}

/// BACKCORD port: a group's text as it was prepared, for the frames after
/// to draw it again while nothing of it changed.
struct Slot {
    renderer: cryoglyph::TextRenderer,
    /// How far from where they were prepared `renderer`'s texts are drawn,
    /// in whole pixels.
    shift: (i32, i32),
    /// How much lower than where the window has them `renderer`'s texts
    /// were prepared, in whole pixels, so none that reaches past its layer
    /// is above the first row; 0 when none does.
    lowered: i32,
    /// The texts `renderer` doesn't have, while the group scrolls: those
    /// that came since, and those its layer's edges cut.
    edge: Option<cryoglyph::TextRenderer>,
    /// `edge` has some.
    edge_shown: bool,
    /// None when what it holds can't be drawn again.
    kept: Option<Kept>,
}

impl Slot {
    fn new(atlas: &mut cryoglyph::TextAtlas, device: &wgpu::Device) -> Self {
        Self {
            renderer: text_renderer(atlas, device),
            shift: (0, 0),
            lowered: 0,
            edge: None,
            edge_shown: false,
            kept: None,
        }
    }

    /// Whether what it holds, prepared for this very group in the frame
    /// before, is good for this one.
    fn stays(&self, text: &[Text], place: Place, since: Since) -> bool {
        self.kept.as_ref().is_some_and(|kept| {
            kept.place == place
                && kept.since == since
                && kept.text.len() == text.len()
        }) && !text.iter().any(|text| matches!(text, Text::Raw { .. }))
    }

    /// Whether what it holds is this group's, maybe scrolled or changed: in
    /// the same layer, with its first or its last text.
    fn holds(&self, text: &[Text], place: Place) -> bool {
        self.kept.as_ref().is_some_and(|kept| {
            kept.place.bounds == place.bounds
                && [text.first(), text.last()]
                    .into_iter()
                    .flatten()
                    .filter_map(words)
                    .any(|wanted| {
                        kept.text.iter().any(|text| words(text) == Some(wanted))
                    })
        })
    }
}

/// BACKCORD port: whether any of what `renderer` has, moved by this many
/// pixels, is drawn in `bounds`.
fn reaches(
    renderer: &cryoglyph::TextRenderer,
    (x, y): (i32, i32),
    bounds: Rectangle<u32>,
) -> bool {
    #[cfg(test)]
    if crate::layer::EVERYTHING.get() {
        return true;
    }
    let [left, top, right, bottom] = renderer.area();
    let (x, y) = (x as f32, y as f32);
    left + x < (bounds.x + bounds.width) as f32
        && right + x > bounds.x as f32
        && top + y < (bounds.y + bounds.height) as f32
        && bottom + y > bounds.y as f32
}

fn text_renderer(
    atlas: &mut cryoglyph::TextAtlas,
    device: &wgpu::Device,
) -> cryoglyph::TextRenderer {
    cryoglyph::TextRenderer::new(
        atlas,
        device,
        wgpu::MultisampleState::default(),
        None,
    )
}

/// BACKCORD port: all that a prepared text depends on. The words are held
/// weakly, which also keeps their address from being given to others.
struct Kept {
    text: Vec<Text>,
    /// While the group scrolls, the texts prepared for a scroll to move and
    /// where they were then; none while all of it was prepared together.
    whole: Vec<(Text, Mark)>,
    place: Place,
    since: Since,
}

/// BACKCORD port: which words a text has and where they're drawn, in pixels.
#[derive(Debug, Clone, Copy)]
struct Mark {
    /// As [`words`] tells them; none for text drawn by its content.
    words: Option<usize>,
    area: Rectangle,
    clip: Rectangle,
    scale: f32,
}

/// BACKCORD port: what a frame has to prepare of a group's text.
#[derive(Debug, PartialEq)]
enum Plan {
    /// Nothing: it's as it was.
    Same,
    /// It moved `by` whole pixels since its whole texts were prepared: only
    /// those at `edges`.
    Moved { by: (i32, i32), edges: Vec<usize> },
    /// It began to move, or moved on: the texts wholly in view, for the
    /// next frames to move, and apart from them the others. Those of
    /// `whole` that are also `tall` are cut by the layer's top or bottom,
    /// and prepared some way past it.
    Split {
        whole: Vec<usize>,
        edges: Vec<usize>,
        tall: Vec<usize>,
    },
    /// All of it together; `anew` when its words changed, not only the
    /// atlas they were prepared in.
    All { anew: bool },
}

/// BACKCORD port: where a group's text is drawn, in pixels.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    bounds: Rectangle,
    transformation: Transformation,
    window: cryoglyph::Resolution,
    /// Whether the graphics card has room for texts that reach past their
    /// layer: a viewport `ROOMY` windows tall.
    roomy: bool,
}

impl Place {
    /// The part of the group's layer the window has.
    fn seen(&self) -> Option<Rectangle> {
        self.bounds.intersection(&Rectangle::with_size(Size::new(
            self.window.width as f32,
            self.window.height as f32,
        )))
    }
}

/// BACKCORD port: a prepared text is good until the atlas is trimmed, or the
/// device reports an error, which may have spoiled the frame that uploaded
/// it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Since {
    version: u64,
    errors: u32,
}

/// BACKCORD port: whether two texts draw the same words in the same way.
/// `Text`'s own `==` won't do: two paragraphs of the same size are equal to
/// it whatever they say. A paragraph or an editor that changes is another
/// allocation, so here it's the same one or it isn't equal.
fn same(a: &Text, b: &Text) -> bool {
    match (a, b) {
        (
            Text::Paragraph {
                paragraph: a,
                position: a_position,
                color: a_color,
                clip_bounds: a_clip,
                transformation: a_transformation,
            },
            Text::Paragraph {
                paragraph: b,
                position: b_position,
                color: b_color,
                clip_bounds: b_clip,
                transformation: b_transformation,
            },
        ) => {
            a_position == b_position
                && a_color == b_color
                && a_clip == b_clip
                && a_transformation == b_transformation
                && a.upgrade().zip(b.upgrade()).is_some_and(|(a, b)| {
                    std::ptr::eq(a.buffer(), b.buffer())
                })
        }
        (
            Text::Editor {
                editor: a,
                position: a_position,
                color: a_color,
                clip_bounds: a_clip,
                transformation: a_transformation,
            },
            Text::Editor {
                editor: b,
                position: b_position,
                color: b_color,
                clip_bounds: b_clip,
                transformation: b_transformation,
            },
        ) => {
            a_position == b_position
                && a_color == b_color
                && a_clip == b_clip
                && a_transformation == b_transformation
                && a.upgrade().zip(b.upgrade()).is_some_and(|(a, b)| {
                    std::ptr::eq(a.buffer(), b.buffer())
                })
        }
        // Every field is compared, the words too.
        (Text::Cached { .. }, Text::Cached { .. }) => a == b,
        // Raw text can't be told apart: prepared each frame.
        _ => false,
    }
}

/// BACKCORD port: whether two groups' texts are the same, one by one.
fn all_same(a: &[Text], b: &[Text]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
}

/// BACKCORD port: the paragraph or editor a text draws, by its address: the
/// same one has the same words, as in [`same`].
pub(crate) fn words(text: &Text) -> Option<usize> {
    match text {
        Text::Paragraph { paragraph, .. } => paragraph
            .upgrade()
            .map(|paragraph| std::ptr::from_ref(paragraph.buffer()).addr()),
        Text::Editor { editor, .. } => editor
            .upgrade()
            .map(|editor| std::ptr::from_ref(editor.buffer()).addr()),
        Text::Cached { .. } | Text::Raw { .. } => None,
    }
}

impl Mark {
    /// Where `text` is drawn in a group under `outer`; none for a text that
    /// can't be told apart, or whose size isn't known.
    fn of(text: &Text, outer: Transformation) -> Option<Self> {
        let (words, area, clip, inner) = match text {
            Text::Paragraph {
                paragraph,
                position,
                clip_bounds,
                transformation,
                ..
            } => (
                Some(words(text)?),
                Rectangle::new(*position, paragraph.min_bounds),
                *clip_bounds,
                *transformation,
            ),
            Text::Editor {
                editor,
                position,
                clip_bounds,
                transformation,
                ..
            } => (
                Some(words(text)?),
                Rectangle::new(*position, editor.bounds),
                *clip_bounds,
                *transformation,
            ),
            Text::Cached {
                bounds,
                align_x,
                align_y,
                clip_bounds,
                ..
            } => {
                // Its place is where it's aligned to; it's no larger than
                // its bounds.
                let mut area = *bounds;
                match align_x {
                    Alignment::Default
                    | Alignment::Left
                    | Alignment::Justified => {}
                    Alignment::Center => area.x -= area.width / 2.0,
                    Alignment::Right => area.x -= area.width,
                }
                match align_y {
                    alignment::Vertical::Top => {}
                    alignment::Vertical::Center => {
                        area.y -= area.height / 2.0;
                    }
                    alignment::Vertical::Bottom => area.y -= area.height,
                }
                (None, area, *clip_bounds, Transformation::IDENTITY)
            }
            Text::Raw { .. } => return None,
        };
        let finite = area.x.is_finite()
            && area.y.is_finite()
            && area.width.is_finite()
            && area.height.is_finite();

        finite.then(|| Self {
            words,
            area: area * inner * outer,
            clip: clip * inner * outer,
            scale: inner.scale_factor() * outer.scale_factor(),
        })
    }

    /// The whole pixels from here to `other`, if they are whole.
    fn step(&self, other: &Self) -> Option<(i32, i32)> {
        let whole = |from: f32, to: f32| {
            let step = to - from;
            ((step - step.round()).abs() <= ROUNDING)
                .then(|| step.round() as i32)
        };
        Some((
            whole(self.area.x, other.area.x)?,
            whole(self.area.y, other.area.y)?,
        ))
    }

    /// Whether the text is much of what `seen` shows, and cut by its top or
    /// bottom alone: a long message. Prepared some way past them, a scroll
    /// moves it too; else all its lines in view are prepared each frame.
    fn reaches(&self, seen: Rectangle) -> bool {
        self.words.is_some()
            && self.area.height > seen.height * ROOM
            && self.area.x - MARGIN >= seen.x
            && self.area.x + self.area.width + MARGIN <= seen.x + seen.width
            && seen.is_within(&self.clip.expand(ROUNDING))
    }

    /// Whether drawing this one `by` pixels further, cut only by `seen`, is
    /// what `other` draws: each edge of its clip moved along with it, or cut
    /// nothing then that `seen` shows now, and cuts nothing now that `seen`
    /// doesn't.
    fn moves_to(&self, other: &Self, by: (i32, i32), seen: Rectangle) -> bool {
        let along = |by: i32, down: bool| {
            // The left and right of a rectangle, or its top and bottom.
            let side = |area: Rectangle| {
                let (at, length) = if down {
                    (area.y, area.height)
                } else {
                    (area.x, area.width)
                };
                let end = if length.is_finite() {
                    at + length
                } else {
                    f32::INFINITY
                };
                [at, end]
            };
            let (clip, area) = (side(self.clip), side(self.area));
            let (new_clip, new_area) = (side(other.clip), side(other.area));
            let seen = side(seen);
            // Inwards is up from the near end, and down from the far one.
            [1.0, -1.0].into_iter().enumerate().all(|(end, inwards)| {
                let cuts = |clip: f32, edge: f32| {
                    (clip - edge) * inwards > ROUNDING
                };
                (new_clip[end] - clip[end] - by as f32).abs() <= ROUNDING
                    || ((!cuts(clip[end], area[end])
                        || !cuts(clip[end] + by as f32, seen[end]))
                        && (!cuts(new_clip[end], new_area[end])
                            || !cuts(new_clip[end], seen[end])))
            })
        };

        self.step(other) == Some(by)
            && along(by.0, false)
            && along(by.1, true)
    }
}

/// BACKCORD port: whether two texts draw the same words in the same colour
/// at the same size, wherever each is.
fn alike((a, a_mark): (&Text, &Mark), (b, b_mark): (&Text, &Mark)) -> bool {
    if a_mark.scale != b_mark.scale || a_mark.words != b_mark.words {
        return false;
    }
    match (a, b) {
        (Text::Paragraph { color: a, .. }, Text::Paragraph { color: b, .. })
        | (Text::Editor { color: a, .. }, Text::Editor { color: b, .. }) => {
            a == b
        }
        (
            Text::Cached {
                content: a,
                bounds: a_bounds,
                color: a_color,
                size: a_size,
                line_height: a_line_height,
                font: a_font,
                align_x: a_align_x,
                align_y: a_align_y,
                shaping: a_shaping,
                ..
            },
            Text::Cached {
                content: b,
                bounds: b_bounds,
                color: b_color,
                size: b_size,
                line_height: b_line_height,
                font: b_font,
                align_x: b_align_x,
                align_y: b_align_y,
                shaping: b_shaping,
                ..
            },
        ) => {
            a == b
                && a_bounds.size() == b_bounds.size()
                && a_color == b_color
                && a_size == b_size
                && a_line_height == b_line_height
                && a_font == b_font
                && a_align_x == b_align_x
                && a_align_y == b_align_y
                && a_shaping == b_shaping
        }
        _ => false,
    }
}

/// BACKCORD port: how far a group moved since `whole` was prepared, and
/// which of its texts aren't among those. None when moving them wouldn't
/// draw what the group has now: one is gone that would still show, or went
/// another way than the rest.
fn follow(
    whole: &[(Text, Mark)],
    text: &[Text],
    marks: &[Option<Mark>],
    seen: Rectangle,
) -> Option<((i32, i32), Vec<usize>)> {
    let mut by: Option<(i32, i32)> = None;
    let mut edges = Vec::new();
    let mut gone: Vec<&(Text, Mark)> = Vec::new();
    // Both are in the order they're drawn in.
    let mut rest = whole;
    for (at, (text, mark)) in text.iter().zip(marks).enumerate() {
        let found = mark.as_ref().and_then(|mark| {
            // Of two that say the same (a time), the one that moved so far.
            let place = rest.iter().position(|(known, known_mark)| {
                by.is_none_or(|by| known_mark.step(mark) == Some(by))
                    && alike((known, known_mark), (text, mark))
            })?;
            Some((mark, place))
        });
        let Some((mark, place)) = found else {
            edges.push(at);
            continue;
        };
        let known = &rest[place].1;
        let step = match by {
            Some(by) => by,
            None => *by.insert(known.step(mark)?),
        };
        if !known.moves_to(mark, step, seen) {
            return None;
        }
        gone.extend(&rest[..place]);
        rest = &rest[place + 1..];
    }
    gone.extend(rest);

    let by = by?;
    gone.iter()
        .all(|(_, mark)| {
            let area = Rectangle {
                x: mark.area.x + by.0 as f32,
                y: mark.area.y + by.1 as f32,
                ..mark.area
            };
            !area.intersects(&seen)
        })
        .then_some((by, edges))
}

/// BACKCORD port: whether one of the texts at `edges`, which are in order and
/// drawn after all the others, belongs under one of those: a label that
/// changes in a window that's still, with other letters over it.
fn under(marks: &[Option<Mark>], edges: &[usize]) -> bool {
    edges.iter().any(|&at| {
        marks[at].is_some_and(|mark| {
            // Rows that only touch don't overlap, whatever rounding says.
            let area = mark.area.shrink(ROUNDING);
            marks.iter().enumerate().skip(at + 1).any(|(over, other)| {
                other.is_some_and(|other| other.area.intersects(&area))
                    && edges.binary_search(&over).is_err()
            })
        })
    })
}

/// BACKCORD port: a group's texts wholly in `seen`, and the others. Texts
/// that overlap, as a name's outline and its letters do, stay together, so
/// they're still drawn in their order. One the last frame didn't draw the
/// same (not `known`) is with the others: it may change on each frame, as a
/// fading label does. When `roomy`, the first are also those that reach past
/// `seen`, which the third lists.
fn split(
    marks: &[Option<Mark>],
    known: &[bool],
    seen: Rectangle,
    roomy: bool,
) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let inside = |mark: &Option<Mark>| {
        mark.is_some_and(|mark| mark.area.expand(MARGIN).is_within(&seen))
    };
    let mut tall = Vec::new();
    let (mut whole, mut edges) = (Vec::new(), Vec::new());
    let mut from = 0;
    while from < marks.len() {
        let mut reach = marks[from].map(|mark| mark.area);
        let mut to = from + 1;
        while let Some(reached) = reach
            && let Some(Some(next)) = marks.get(to)
            && reached.intersects(&next.area)
        {
            reach = Some(reached.union(&next.area));
            to += 1;
        }
        let known = known[from..to].iter().all(|known| *known);
        if known && marks[from..to].iter().all(inside) {
            whole.extend(from..to);
        } else if known
            && roomy
            && to == from + 1
            && marks[from].is_some_and(|mark| mark.reaches(seen))
        {
            whole.push(from);
            tall.push(from);
        } else {
            edges.extend(from..to);
        }
        from = to;
    }
    // Those at the edges are drawn last: one that lies over any of them goes
    // with them, to stay over it.
    whole.retain(|&at| {
        let over = edges.iter().any(|&under: &usize| {
            under < at
                && marks[under]
                    .zip(marks[at])
                    .is_some_and(|(under, at)| under.area.intersects(&at.area))
        });
        if over {
            edges.push(at);
        }
        !over
    });
    edges.sort_unstable();
    tall.retain(|at| whole.contains(at));
    (whole, edges, tall)
}

/// BACKCORD port: how far past `seen` its tall texts are prepared, in whole
/// pixels.
fn room(seen: Rectangle) -> f32 {
    (seen.height * ROOM).floor()
}

/// BACKCORD port: `seen` and the room above and below it.
fn band(seen: Rectangle) -> Rectangle {
    let room = room(seen);
    Rectangle {
        y: seen.y - room,
        height: seen.height + room * 2.0,
        ..seen
    }
}

/// BACKCORD port: the last frame's texts and where each was.
fn drawn_before(kept: &Kept) -> Vec<(&Text, Mark)> {
    kept.text
        .iter()
        .filter_map(|text| {
            Some((text, Mark::of(text, kept.place.transformation)?))
        })
        .collect()
}

/// BACKCORD port: whether `text` was among these, wherever it was.
fn known(before: &[(&Text, Mark)], text: &Text, mark: &Mark) -> bool {
    before
        .iter()
        .any(|(old, old_mark)| alike((*old, old_mark), (text, mark)))
}

/// BACKCORD port: whether one of the texts at `edges` is a tall one that
/// scrolled into view before this frame, to be prepared past the edge now
/// for the next frames to move it too.
fn arrived(
    kept: &Kept,
    text: &[Text],
    marks: &[Option<Mark>],
    edges: &[usize],
    seen: Rectangle,
) -> bool {
    let reaching: Vec<usize> = edges
        .iter()
        .copied()
        .filter(|&at| marks[at].is_some_and(|mark| mark.reaches(seen)))
        .collect();
    if reaching.is_empty() {
        return false;
    }
    // Not one laid over another, which stays at the edges.
    let (_, _, tall) = split(marks, &vec![true; marks.len()], seen, true);
    let before = drawn_before(kept);
    reaching.into_iter().any(|at| {
        tall.contains(&at)
            && marks[at].is_some_and(|mark| known(&before, &text[at], &mark))
    })
}

/// BACKCORD port: what to prepare of `text` with `kept` from the frame
/// before, and where each text is. A scrolled list moves its texts by whole
/// pixels, and the graphics card can draw what's prepared anywhere: so only
/// the few texts at its edges are prepared as it moves, and all of it again
/// once those are more than a third. A text that changes on each frame is
/// one of those, whether the others move or not.
fn plan(
    kept: Option<&Kept>,
    text: &[Text],
    place: Place,
    since: Since,
) -> (Plan, Vec<Option<Mark>>) {
    if let Some(kept) = kept
        && kept.place == place
        && all_same(&kept.text, text)
    {
        let plan = if kept.since == since {
            Plan::Same
        } else {
            Plan::All { anew: false }
        };
        return (plan, Vec::new());
    }

    let marks: Vec<Option<Mark>> = text
        .iter()
        .map(|text| Mark::of(text, place.transformation))
        .collect();
    let all = Plan::All { anew: true };
    let Some(kept) = kept else {
        return (all, marks);
    };
    let Some(seen) = place.seen() else {
        return (all, marks);
    };

    if kept.place == place
        && kept.since == since
        && let Some((by, edges)) = follow(&kept.whole, text, &marks, seen)
        && edges.len() * 3 <= text.len()
        && !under(&marks, &edges)
        && !(place.roomy && arrived(kept, text, &marks, &edges, seen))
    {
        return (Plan::Moved { by, edges }, marks);
    }

    // Whether any of its first texts is one of the last frame's.
    let before = drawn_before(kept);
    let is_known = |(text, mark): (&Text, &Option<Mark>)| {
        mark.is_some_and(|mark| known(&before, text, &mark))
    };
    if text.iter().zip(&marks).take(8).any(is_known) {
        let known: Vec<bool> = text.iter().zip(&marks).map(is_known).collect();
        let (whole, edges, tall) = split(&marks, &known, seen, place.roomy);
        if !whole.is_empty() {
            return (Plan::Split { whole, edges, tall }, marks);
        }
    }
    (all, marks)
}

impl Kept {
    /// What's kept once `plan` was carried out for `text`, in the room of
    /// what was.
    fn after(
        before: Option<Self>,
        plan: &Plan,
        text: &[Text],
        marks: &[Option<Mark>],
        place: Place,
        since: Since,
    ) -> Self {
        let (mut words, mut whole) = before
            .map(|kept| (kept.text, kept.whole))
            .unwrap_or_default();
        words.clear();
        words.extend_from_slice(text);
        match plan {
            Plan::Same | Plan::Moved { .. } => {}
            Plan::Split {
                whole: these, tall, ..
            } => {
                whole.clear();
                whole.extend(these.iter().filter_map(|&at| {
                    let mut mark = marks[at]?;
                    if tall.contains(&at)
                        && let Some(seen) = place.seen()
                    {
                        // What was prepared of it, less the pixel its edges
                        // may be rounded by.
                        mark.clip = band(seen).shrink(1.0);
                    }
                    Some((text[at].clone(), mark))
                }));
            }
            Plan::All { .. } => whole.clear(),
        }
        Self {
            text: words,
            whole,
            place,
            since,
        }
    }
}

/// BACKCORD port: the texts at these places, the `tall` ones not cut by their
/// own clip, which is their layer's.
fn picked(text: &[Text], these: &[usize], tall: &[usize]) -> Vec<Text> {
    /// Farther than any list is long.
    const FAR: f32 = 1e6;

    these
        .iter()
        .map(|&at| {
            let mut text = text[at].clone();
            if tall.contains(&at)
                && let Text::Paragraph {
                    position,
                    clip_bounds,
                    ..
                }
                | Text::Editor {
                    position,
                    clip_bounds,
                    ..
                } = &mut text
            {
                *clip_bounds = Rectangle {
                    x: position.x - FAR,
                    y: position.y - FAR,
                    width: FAR * 2.0,
                    height: FAR * 2.0,
                };
            }
            text
        })
        .collect()
}

pub struct State {
    // BACKCORD port: stock had the renderers alone, prepared each frame.
    slots: Vec<Slot>,
    /// The groups this frame drew again as they were, or moved.
    reused: usize,
    prepare_layer: usize,
    cache: BufferCache,
    storage: Storage,
    // BACKCORD port: one scaler context for every glyph drawn, so its fonts
    // and hinting instances stay between texts and frames. Stock made one
    // for each layer's text each frame, and the first glyph of a font new
    // to the atlas ran the font's hinting programs again.
    swash: cryoglyph::SwashCache,
    // BACKCORD port: the window's viewport, `ROOMY` times as tall, for the
    // renderers whose texts reach past their layer.
    roomy: Option<Viewport>,
}

impl State {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            reused: 0,
            prepare_layer: 0,
            cache: BufferCache::new(),
            storage: Storage::default(),
            swash: cryoglyph::SwashCache::new(),
            roomy: None,
        }
    }

    pub fn prepare(
        &mut self,
        pipeline: &Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport: &Viewport,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut crate::belt::StagingBelt,
        batch: &Batch,
        layer_bounds: Rectangle,
        layer_transformation: Transformation,
        still: bool,
    ) {
        let mut shared = pipeline.atlas.write().expect("Write to text atlas");
        let Shared { atlas, upkeep } = &mut *shared;

        for item in batch {
            match item {
                Item::Group {
                    transformation,
                    text,
                } => {
                    if self.slots.len() <= self.prepare_layer {
                        self.slots.push(Slot::new(atlas, device));
                    }

                    // BACKCORD port: a text that's as it was, where it was,
                    // is drawn again as prepared. A slot is one group's even
                    // when its text finds no room: `render` counts on it.
                    let place = Place {
                        bounds: layer_bounds * layer_transformation,
                        transformation: layer_transformation * *transformation,
                        window: viewport.0.resolution(),
                        roomy: viewport
                            .0
                            .resolution()
                            .height
                            .saturating_mul(ROOMY)
                            <= device.limits().max_texture_dimension_2d,
                    };
                    let since = Since {
                        version: upkeep.version,
                        errors: crate::errors::count(),
                    };
                    upkeep.drawn += text.len();
                    let at = self.prepare_layer;
                    self.prepare_layer += 1;
                    if still && self.slots[at].stays(text, place, since) {
                        self.reused += 1;
                        continue;
                    }
                    self.find_slot(at, text, place, atlas, device);
                    let slot = &mut self.slots[at];

                    let (plan, marks) =
                        plan(slot.kept.as_ref(), text, place, since);
                    let (whole, edges): (Option<Cow<'_, [Text]>>, &[usize]) =
                        match &plan {
                            Plan::Same => {
                                self.reused += 1;
                                continue;
                            }
                            Plan::Moved { edges, .. } => {
                                self.reused += 1;
                                upkeep.changed += edges.len();
                                (None, edges.as_slice())
                            }
                            Plan::Split { whole, edges, tall } => {
                                upkeep.changed += text.len();
                                (
                                    Some(Cow::Owned(picked(text, whole, tall))),
                                    edges.as_slice(),
                                )
                            }
                            Plan::All { anew } => {
                                if *anew {
                                    upkeep.changed += text.len();
                                }
                                (
                                    Some(Cow::Borrowed(text.as_slice())),
                                    &[][..],
                                )
                            }
                        };
                    upkeep.prepared |= whole.is_some() || !edges.is_empty();
                    if !edges.is_empty() && slot.edge.is_none() {
                        slot.edge = Some(text_renderer(atlas, device));
                    }

                    // Where `slot.renderer`'s texts are prepared: lower, in
                    // a taller window, when some reach past their layer.
                    let mut room_for = (
                        &viewport.0,
                        place.bounds,
                        place.transformation,
                    );
                    if whole.is_some() {
                        slot.lowered = 0;
                    }
                    if let Plan::Split { tall, .. } = &plan
                        && !tall.is_empty()
                        && let Some(seen) = place.seen()
                    {
                        let roomy = self.roomy.get_or_insert_with(|| {
                            pipeline.create_viewport(device)
                        });
                        roomy.update(
                            queue,
                            Size::new(
                                place.window.width,
                                place.window.height * ROOMY,
                            ),
                        );
                        let lower = Transformation::translate(0.0, room(seen));
                        slot.lowered = room(seen) as i32;
                        room_for = (
                            &roomy.0,
                            band(seen) * lower,
                            lower * place.transformation,
                        );
                    }

                    let mut run =
                        |renderer: &mut cryoglyph::TextRenderer,
                         sections: &[Text],
                         (window, bounds, transformation): (
                            &cryoglyph::Viewport,
                            Rectangle,
                            Transformation,
                        )| {
                            prepare(
                                device,
                                queue,
                                window,
                                encoder,
                                belt,
                                renderer,
                                atlas,
                                &mut self.cache,
                                &mut self.swash,
                                sections,
                                bounds,
                                transformation,
                            )
                        };
                    let mut result = match whole {
                        Some(whole) => run(&mut slot.renderer, &whole, room_for),
                        None => Ok(()),
                    };
                    if result.is_ok()
                        && !edges.is_empty()
                        && let Some(edge) = slot.edge.as_mut()
                    {
                        result = run(
                            edge,
                            &picked(text, edges, &[]),
                            (&viewport.0, place.bounds, place.transformation),
                        );
                    }
                    // What it had before isn't this frame's.
                    slot.edge_shown = result.is_ok() && !edges.is_empty();
                    slot.shift = match &plan {
                        Plan::Moved { by, .. } => *by,
                        _ => (0, 0),
                    };

                    match result {
                        Ok(()) => {
                            slot.kept = Some(Kept::after(
                                slot.kept.take(),
                                &plan,
                                text,
                                &marks,
                                place,
                                since,
                            ));
                        }
                        Err(cryoglyph::PrepareError::AtlasFull) => {
                            // If the atlas cannot grow, then all bets are off.
                            // Instead of panicking, we will just pray that the result
                            // will be somewhat readable...
                            slot.kept = None;
                            upkeep.full = true;
                        }
                    }
                    // Letters left for the next frame: all is prepared
                    // again then.
                    if std::mem::take(&mut atlas.left_out) {
                        slot.kept = None;
                        upkeep.unfinished = true;
                    }
                }
                Item::Cached {
                    transformation,
                    cache,
                } => {
                    self.storage.prepare(
                        device,
                        queue,
                        &viewport.0,
                        encoder,
                        belt,
                        pipeline.format,
                        &pipeline.cache,
                        &mut self.swash,
                        cache,
                        layer_transformation * *transformation,
                        layer_bounds * layer_transformation,
                    );
                }
            }
        }
    }

    /// BACKCORD port: puts the slot that holds this group's text, if one not
    /// yet taken this frame does, at `at`: a picture scrolled into view, or
    /// a bar under the pointer, adds a layer before others, whose groups
    /// were each prepared again in the slot of the one before. What's in a
    /// slot taken for a new group is moved on, for its own to find.
    fn find_slot(
        &mut self,
        at: usize,
        text: &[Text],
        place: Place,
        atlas: &mut cryoglyph::TextAtlas,
        device: &wgpu::Device,
    ) {
        let slot = &self.slots[at];
        let empty = slot.kept.is_none();
        let own = slot.kept.as_ref().is_some_and(|kept| {
            kept.place == place && all_same(&kept.text, text)
        }) || slot.holds(text, place);
        if own {
            return;
        }
        let later = &self.slots[at..];
        let other = match later.iter().position(|slot| slot.holds(text, place))
        {
            Some(other) => at + other,
            None if empty => return,
            None => match later.iter().position(|slot| slot.kept.is_none()) {
                Some(other) => at + other,
                None => {
                    self.slots.push(Slot::new(atlas, device));
                    self.slots.len() - 1
                }
            },
        };
        self.slots.swap(at, other);
    }

    pub fn render<'a>(
        &'a self,
        pipeline: &'a Pipeline,
        viewport: &'a Viewport,
        start: usize,
        batch: &Batch,
        bounds: Rectangle<u32>,
        render_pass: &mut wgpu::RenderPass<'a>,
    ) -> usize {
        let shared = pipeline.atlas.read().expect("Read text atlas");
        let mut layer_count = 0;

        render_pass.set_scissor_rect(
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
        );

        for item in batch {
            match item {
                Item::Group { .. } => {
                    let slot = &self.slots[start + layer_count];

                    // BACKCORD port: a scrolled text is drawn where it is
                    // now by moving the viewport; the scissor, which stays,
                    // cuts it at its layer's edges.
                    let window = viewport.0.resolution();
                    let (width, height) =
                        (window.width as f32, window.height as f32);
                    // Texts that reach past their layer were prepared lower,
                    // in a taller window.
                    let (within, tallness) = match &self.roomy {
                        Some(roomy) if slot.lowered != 0 => {
                            (roomy, height * ROOMY as f32)
                        }
                        _ => (viewport, height),
                    };
                    let (x, y) = (slot.shift.0, slot.shift.1 - slot.lowered);
                    let moved = (x, y) != (0, 0);
                    let shows = reaches(&slot.renderer, (x, y), bounds);
                    if moved && shows {
                        render_pass.set_viewport(
                            x as f32, y as f32, width, tallness, 0.0, 1.0,
                        );
                    }
                    if shows {
                        slot.renderer
                            .render(&shared.atlas, &within.0, render_pass)
                            .expect("Render text");
                    }
                    if moved && shows {
                        render_pass
                            .set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
                    }
                    if slot.edge_shown
                        && let Some(edge) = &slot.edge
                        && reaches(edge, (0, 0), bounds)
                    {
                        edge.render(&shared.atlas, &viewport.0, render_pass)
                            .expect("Render text at the edges");
                    }

                    layer_count += 1;
                }
                Item::Cached { cache, .. } => {
                    if let Some((atlas, upload)) = self.storage.get(cache) {
                        upload
                            .renderer
                            .render(atlas, &viewport.0, render_pass)
                            .expect("Render cached text");
                    }
                }
            }
        }

        layer_count
    }

    /// Whether any group is drawn elsewhere than it was prepared.
    #[cfg(test)]
    pub fn moved(&self) -> bool {
        self.slots.iter().any(|slot| slot.shift != (0, 0))
    }

    /// BACKCORD port: gives back what the groups were prepared in. The words
    /// shaped stay, for the next frame not to shape them again.
    pub fn release(&mut self) {
        self.slots = Vec::new();
        self.roomy = None;
    }

    pub fn trim(&mut self) {
        // BACKCORD port: words shaped for a kept text weren't asked for this
        // frame, and are wanted when it's prepared again. A frame that kept
        // none asked for all it draws; one comes after each trim of the
        // atlas.
        if self.reused == 0 {
            self.cache.trim();
        }
        let _ = PREPARED.fetch_add(
            (self.prepare_layer - self.reused) as u64,
            atomic::Ordering::Relaxed,
        );
        let _ =
            REUSED.fetch_add(self.reused as u64, atomic::Ordering::Relaxed);
        self.reused = 0;
        // Nothing is held of the groups this frame didn't have, but for a
        // few slots' room.
        self.slots.truncate(self.prepare_layer + SPARE);
        for slot in &mut self.slots[self.prepare_layer..] {
            slot.kept = None;
        }
        self.storage.trim();
        // The atlas keeps the glyphs' pictures: none stays here too.
        self.swash.image_cache.clear();

        self.prepare_layer = 0;
    }
}

/// BACKCORD port: a text's place without what the arithmetic lost: at 125%
/// or 150% a list's rows come out a hair under the whole pixel or over it as
/// it scrolls, and a glyph, put on the pixel its place is in, would jump one
/// up and back.
fn settled(place: f32) -> f32 {
    (place / ROUNDING).round() * ROUNDING
}

/// BACKCORD port: a place above the window's top as whole pixels up: glyphs
/// have their place's fraction cut off, which there takes them a pixel down
/// against the same text further down, as prepared before a scroll.
fn whole_down(place: f32) -> f32 {
    if place < 0.0 { place.floor() } else { place }
}

/// BACKCORD port: how much a text is stretched at most; farther from its
/// own size its glyphs are made anew, which would look soft or jagged.
const STRETCHED: std::ops::RangeInclusive<f32> = 0.5..=1.5;

fn prepare(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    viewport: &cryoglyph::Viewport,
    encoder: &mut wgpu::CommandEncoder,
    belt: &mut crate::belt::StagingBelt,
    renderer: &mut cryoglyph::TextRenderer,
    atlas: &mut cryoglyph::TextAtlas,
    buffer_cache: &mut BufferCache,
    swash: &mut cryoglyph::SwashCache,
    sections: &[Text],
    layer_bounds: Rectangle,
    layer_transformation: Transformation,
) -> Result<(), cryoglyph::PrepareError> {
    let mut font_system = font_system().write().expect("Write font system");
    let font_system = font_system.raw();

    enum Allocation {
        Paragraph(Paragraph),
        Editor(Editor),
        Cache(text_cache::KeyHash),
        Raw(Arc<cryoglyph::Buffer>),
    }

    let allocations: Vec<_> = sections
        .iter()
        .map(|section| match section {
            Text::Paragraph { paragraph, .. } => {
                paragraph.upgrade().map(Allocation::Paragraph)
            }
            Text::Editor { editor, .. } => {
                editor.upgrade().map(Allocation::Editor)
            }
            Text::Cached {
                content,
                bounds,
                size,
                line_height,
                font,
                shaping,
                align_x,
                ..
            } => {
                let (key, _) = buffer_cache.allocate(
                    font_system,
                    text_cache::Key {
                        content,
                        size: f32::from(*size),
                        line_height: f32::from(*line_height),
                        font: *font,
                        align_x: *align_x,
                        bounds: Size {
                            width: bounds.width,
                            height: bounds.height,
                        },
                        shaping: *shaping,
                    },
                );

                Some(Allocation::Cache(key))
            }
            Text::Raw { raw, .. } => raw.buffer.upgrade().map(Allocation::Raw),
        })
        .collect();

    let text_areas = sections.iter().zip(allocations.iter()).filter_map(
        |(section, allocation)| {
            let (buffer, position, color, clip_bounds, transformation) =
                match section {
                    Text::Paragraph {
                        position,
                        color,
                        clip_bounds,
                        transformation,
                        ..
                    } => {
                        let Some(Allocation::Paragraph(paragraph)) = allocation
                        else {
                            return None;
                        };

                        (
                            paragraph.buffer(),
                            *position,
                            *color,
                            *clip_bounds,
                            *transformation,
                        )
                    }
                    Text::Editor {
                        position,
                        color,
                        clip_bounds,
                        transformation,
                        ..
                    } => {
                        let Some(Allocation::Editor(editor)) = allocation
                        else {
                            return None;
                        };

                        (
                            editor.buffer(),
                            *position,
                            *color,
                            *clip_bounds,
                            *transformation,
                        )
                    }
                    Text::Cached {
                        bounds,
                        align_x,
                        align_y,
                        color,
                        clip_bounds,
                        ..
                    } => {
                        let Some(Allocation::Cache(key)) = allocation else {
                            return None;
                        };

                        let entry =
                            buffer_cache.get(key).expect("Get cached buffer");

                        let mut position = bounds.position();

                        position.x = match align_x {
                            Alignment::Default
                            | Alignment::Left
                            | Alignment::Justified => position.x,
                            Alignment::Center => {
                                position.x - entry.min_bounds.width / 2.0
                            }
                            Alignment::Right => {
                                position.x - entry.min_bounds.width
                            }
                        };

                        position.y = match align_y {
                            alignment::Vertical::Top => position.y,
                            alignment::Vertical::Center => {
                                position.y - entry.min_bounds.height / 2.0
                            }
                            alignment::Vertical::Bottom => {
                                position.y - entry.min_bounds.height
                            }
                        };

                        (
                            &entry.buffer,
                            position,
                            *color,
                            *clip_bounds,
                            Transformation::IDENTITY,
                        )
                    }
                    Text::Raw {
                        raw,
                        transformation,
                    } => {
                        let Some(Allocation::Raw(buffer)) = allocation else {
                            return None;
                        };

                        (
                            buffer.as_ref(),
                            raw.position,
                            raw.color,
                            raw.clip_bounds,
                            *transformation,
                        )
                    }
                };

            // BACKCORD port: a text in something that grows or shrinks is
            // stretched from its glyphs at rest; stock made them again at
            // each frame's size.
            let rest = position * layer_transformation;
            let rest = (settled(rest.x), whole_down(settled(rest.y)));
            let position = position * transformation * layer_transformation;
            let grown = transformation.scale_factor();
            let stretched = grown != 1.0 && STRETCHED.contains(&grown);

            let clip_bounds = layer_bounds.intersection(
                &(clip_bounds * transformation * layer_transformation),
            )?;

            Some(cryoglyph::TextArea {
                buffer,
                left: if stretched {
                    position.x
                } else {
                    settled(position.x)
                },
                top: if stretched {
                    position.y
                } else {
                    whole_down(settled(position.y))
                },
                scale: if stretched {
                    layer_transformation.scale_factor()
                } else {
                    grown * layer_transformation.scale_factor()
                },
                stretch: if stretched { grown } else { 1.0 },
                rest: if stretched {
                    rest
                } else {
                    (settled(position.x), whole_down(settled(position.y)))
                },
                bounds: cryoglyph::TextBounds {
                    left: clip_bounds.x.round() as i32,
                    top: clip_bounds.y.round() as i32,
                    right: (clip_bounds.x + clip_bounds.width).round() as i32,
                    bottom: (clip_bounds.y + clip_bounds.height).round() as i32,
                },
                default_color: to_color(color),
            })
        },
    );

    renderer.prepare(
        device,
        queue,
        encoder,
        font_system,
        atlas,
        viewport,
        text_areas,
        swash,
        // BACKCORD port: through the frame's own staging belt.
        |encoder, buffer, glyphs| {
            if let Some(size) = wgpu::BufferSize::new(glyphs.len() as u64) {
                belt.write_buffer(encoder, buffer, 0, size, device)
                    .copy_from_slice(glyphs);
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::renderer::{Headless, Quad};
    use crate::core::text::{
        LineHeight, Paragraph as _, Renderer as _, Shaping, Wrapping,
    };
    use crate::core::{self, Color, Font, Pixels, Point, Renderer as _};

    fn words(content: &str, size: f32) -> Paragraph {
        Paragraph::with_text(core::Text {
            content,
            bounds: Size::new(200.0, 40.0),
            size: Pixels(size),
            line_height: LineHeight::default(),
            font: Font::DEFAULT,
            align_x: Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: Shaping::Basic,
            wrapping: Wrapping::None,
        })
    }

    fn drawn(paragraph: &Paragraph, x: f32, color: Color) -> Text {
        Text::Paragraph {
            paragraph: paragraph.downgrade(),
            position: Point::new(x, 0.0),
            color,
            clip_bounds: Rectangle::with_size(Size::new(200.0, 40.0)),
            transformation: Transformation::IDENTITY,
        }
    }

    /// BACKCORD port: other words of the same size, which `==` takes for
    /// equal, aren't the same; nor are the same ones moved, faded, laid out
    /// again or gone.
    #[test]
    fn only_the_same_words_drawn_the_same_way_are_kept() {
        let mut name = words("aa", 14.0);
        let other = words("aa", 14.0);
        let before = drawn(&name, 1.0, Color::WHITE);
        assert!(same(&before, &drawn(&name, 1.0, Color::WHITE)));
        assert!(!same(&before, &drawn(&name, 2.0, Color::WHITE)));
        assert!(!same(
            &before,
            &drawn(&name, 1.0, Color::WHITE.scale_alpha(0.5))
        ));
        let twin = drawn(&other, 1.0, Color::WHITE);
        assert_eq!(before, twin);
        assert!(!same(&before, &twin));
        assert!(!all_same(std::slice::from_ref(&before), &[]));

        name.resize(Size::new(150.0, 40.0));
        assert!(!same(&before, &drawn(&name, 1.0, Color::WHITE)));
        let gone = drawn(&name, 1.0, Color::WHITE);
        drop(name);
        assert!(!same(&gone, &gone));
    }

    const SINCE: Since = Since {
        version: 0,
        errors: 0,
    };

    /// A list 200 wide and 400 tall, 40 down a window.
    fn list() -> Place {
        Place {
            bounds: Rectangle::new(
                Point::new(0.0, 40.0),
                Size::new(200.0, 400.0),
            ),
            transformation: Transformation::IDENTITY,
            window: cryoglyph::Resolution {
                width: 200,
                height: 500,
            },
            roomy: true,
        }
    }

    /// The rows, 20 tall each, that `place` shows scrolled to `offset`, as
    /// a scrollable draws them.
    fn scrolled(rows: &[Paragraph], place: Place, offset: f32) -> Vec<Text> {
        let view = Rectangle {
            y: place.bounds.y + offset,
            ..place.bounds
        };
        rows.iter()
            .enumerate()
            .map(|(row, paragraph)| (40.0 + row as f32 * 20.0, paragraph))
            .filter(|(top, _)| {
                *top < view.y + view.height && top + 20.0 > view.y
            })
            .map(|(top, paragraph)| Text::Paragraph {
                paragraph: paragraph.downgrade(),
                position: Point::new(8.0, top),
                color: Color::WHITE,
                clip_bounds: view,
                transformation: Transformation::translate(0.0, -offset),
            })
            .collect()
    }

    /// How many texts a frame of `text` prepares, which `kept` then holds.
    fn frame(kept: &mut Option<Kept>, text: &[Text], place: Place) -> usize {
        let (plan, marks) = plan(kept.as_ref(), text, place, SINCE);
        let prepared = match &plan {
            Plan::Same => 0,
            Plan::Moved { edges, .. } => edges.len(),
            Plan::Split { .. } | Plan::All { .. } => text.len(),
        };
        *kept =
            Some(Kept::after(kept.take(), &plan, text, &marks, place, SINCE));
        prepared
    }

    /// BACKCORD port: a list scrolled a few pixels a frame prepares the few
    /// rows at its edges, not all it shows; stock prepared all of them.
    #[test]
    fn a_scrolled_list_prepares_only_the_rows_at_its_edges() {
        let rows: Vec<_> = (0..200).map(|_| words("aa", 14.0)).collect();
        let mut kept = None;
        let (mut prepared, mut shown) = (0, 0);
        // Down, then up again.
        for step in (0..300).chain((0..300).rev()) {
            let text = scrolled(&rows, list(), step as f32 * 3.0);
            shown += text.len();
            prepared += frame(&mut kept, &text, list());
        }
        assert!(prepared * 3 < shown, "{prepared} of {shown}");
        // At rest, nothing.
        let text = scrolled(&rows, list(), 0.0);
        assert_eq!(frame(&mut kept, &text, list()), 0);
    }

    /// BACKCORD port: the texts drawn as prepared are exactly those the
    /// frame has, moved to where it has them.
    #[test]
    fn a_scroll_moves_the_rows_it_kept_to_where_they_are() {
        let rows: Vec<_> = (0..100).map(|_| words("aa", 14.0)).collect();
        let mut kept = None;
        for offset in [0.0, 7.0] {
            let text = scrolled(&rows, list(), offset);
            assert_eq!(frame(&mut kept, &text, list()), text.len());
        }
        let text = scrolled(&rows, list(), 18.0);
        let (plan, marks) = plan(kept.as_ref(), &text, list(), SINCE);
        let Plan::Moved { by, edges } = plan else {
            panic!("not moved");
        };
        assert_eq!(by, (0, -11));
        let whole = &kept.as_ref().expect("kept").whole;
        for (at, (text, mark)) in text.iter().zip(&marks).enumerate() {
            let mark = mark.as_ref().expect("a paragraph");
            let moved = whole.iter().any(|(known, known_mark)| {
                words_of(known) == words_of(text)
                    && known_mark.step(mark) == Some(by)
            });
            assert_ne!(moved, edges.contains(&at), "text {at}");
        }
    }

    fn words_of(text: &Text) -> usize {
        super::words(text).expect("a paragraph")
    }

    /// BACKCORD port: a row that changes, goes from the middle or moves on
    /// its own isn't drawn as it was; nor is a move of part of a pixel.
    #[test]
    fn a_scroll_that_is_not_only_one_prepares_all_again() {
        let mut rows: Vec<_> = (0..100).map(|_| words("aa", 14.0)).collect();
        let settled = |rows: &[Paragraph]| {
            let mut kept = None;
            for offset in [0.0, 5.0, 10.0] {
                let _ = frame(&mut kept, &scrolled(rows, list(), offset), list());
            }
            kept
        };
        let moved = |kept: &Option<Kept>, text: &[Text]| {
            matches!(
                plan(kept.as_ref(), text, list(), SINCE).0,
                Plan::Moved { .. }
            )
        };
        let next = scrolled(&rows, list(), 15.0);
        let kept = settled(&rows);
        assert!(moved(&kept, &next));
        // Half a pixel.
        assert!(!moved(&kept, &scrolled(&rows, list(), 15.5)));
        // One gone from the middle.
        let mut fewer = next.clone();
        let _ = fewer.remove(8);
        assert!(!moved(&kept, &fewer));
        // One out of step with the rest.
        let mut apart = next.clone();
        if let Text::Paragraph { position, .. } = &mut apart[8] {
            position.y += 1.0;
        }
        assert!(!moved(&kept, &apart));
        // One in another colour.
        let mut lit = next.clone();
        if let Text::Paragraph { color, .. } = &mut lit[8] {
            *color = Color::BLACK;
        }
        assert!(!moved(&kept, &lit));
        // One laid out again.
        rows[8].resize(Size::new(150.0, 40.0));
        assert!(!moved(&kept, &scrolled(&rows, list(), 15.0)));
        // The atlas trimmed.
        let trimmed = Since {
            version: 1,
            ..SINCE
        };
        let (plan, _) = plan(kept.as_ref(), &next, list(), trimmed);
        assert!(!matches!(plan, Plan::Moved { .. } | Plan::Same));
    }

    /// BACKCORD port: a name's outline and its letters, drawn over each
    /// other, are prepared in one go though only one of them is cut.
    #[test]
    fn texts_that_overlap_are_kept_in_their_order() {
        let mark = |y: f32| {
            Some(Mark {
                words: Some(1),
                area: Rectangle::new(Point::new(8.0, y), Size::new(50.0, 20.0)),
                clip: Rectangle::INFINITE,
                scale: 1.0,
            })
        };
        let seen = Rectangle::with_size(Size::new(200.0, 100.0));
        // The outline is just outside the margin, its letters just inside.
        let marks = [mark(3.5), mark(4.5), mark(40.0), None, mark(90.0)];
        assert_eq!(
            split(&marks, &[true; 5], seen, true),
            (vec![2], vec![0, 1, 3, 4], vec![])
        );
        // One over a text at the edges, though not right after it.
        let marks = [mark(3.5), mark(40.0), mark(20.0), mark(70.0)];
        assert_eq!(
            split(&marks, &[true; 4], seen, true),
            (vec![1, 3], vec![0, 2], vec![])
        );
        let marks = [mark(3.5), mark(4.5), mark(40.0), None, mark(90.0)];
        // One that changed goes with those at the edges.
        assert_eq!(
            split(&marks, &[true, true, false, true, true], seen, true),
            (vec![], vec![0, 1, 2, 3, 4], vec![])
        );
    }

    /// BACKCORD port: a text that changes under another one stays under it,
    /// and from the next frame on is prepared with it alone.
    #[test]
    fn a_text_that_changes_stays_under_the_one_over_it() {
        let rows: Vec<_> = (0..12).map(|_| words("aa", 14.0)).collect();
        let over = words("aa", 14.0);
        let at = |paragraph: &Paragraph, y: f32| Text::Paragraph {
            paragraph: paragraph.downgrade(),
            position: Point::new(8.0, y),
            color: Color::WHITE,
            clip_bounds: Rectangle::INFINITE,
            transformation: Transformation::IDENTITY,
        };
        // The label is the third row; what lies over it is drawn last.
        let window = |label: &Paragraph, y: f32| {
            let mut text = scrolled(&rows, list(), 0.0);
            text[2] = at(label, y);
            text.push(at(&over, 300.0));
            text
        };
        let labels: Vec<_> = (0..5).map(|_| words("bb", 14.0)).collect();
        let mut kept = None;
        // Changing beside it, it's alone but for the first row, which is
        // at the layer's edge.
        for label in &labels[..3] {
            let _ = frame(&mut kept, &window(label, 80.0), list());
        }
        let text = window(&labels[3], 80.0);
        let (beside, _) = plan(kept.as_ref(), &text, list(), SINCE);
        assert_eq!(
            beside,
            Plan::Moved {
                by: (0, 0),
                edges: vec![0, 2]
            }
        );
        // Then under it.
        let text = window(&labels[3], 305.0);
        let (first, _) = plan(kept.as_ref(), &text, list(), SINCE);
        let Plan::Split { edges, .. } = first else {
            panic!("the one over it was left under: {first:?}");
        };
        assert_eq!(edges, vec![0, 2, 12]);
        let _ = frame(&mut kept, &text, list());
        let text = window(&labels[4], 305.0);
        assert_eq!(frame(&mut kept, &text, list()), 3);
    }

    /// Lines, 100 of them, and their height.
    fn long() -> (Paragraph, f32) {
        let paragraph = Paragraph::with_text(core::Text {
            content: &vec!["aa"; 100].join("\n"),
            bounds: Size::new(200.0, f32::INFINITY),
            size: Pixels(14.0),
            line_height: LineHeight::default(),
            font: Font::DEFAULT,
            align_x: Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: Shaping::Basic,
            wrapping: Wrapping::None,
        });
        let height = paragraph.min_bounds().height;
        assert!(height > 1500.0, "{height}");
        (paragraph, height)
    }

    /// The long text alone in `place`, scrolled to `offset`.
    fn long_scrolled(text: &Paragraph, place: Place, offset: f32) -> Vec<Text> {
        vec![Text::Paragraph {
            paragraph: text.downgrade(),
            position: Point::new(8.0, 40.0),
            color: Color::WHITE,
            clip_bounds: Rectangle {
                y: place.bounds.y + offset,
                ..place.bounds
            },
            transformation: Transformation::translate(0.0, -offset),
        }]
    }

    /// BACKCORD port: a message taller than its list is prepared once for
    /// each quarter of the list's height scrolled, not on each frame, and
    /// what was prepared always covers what the list shows.
    #[test]
    fn a_text_taller_than_its_list_is_moved_too() {
        let (text, _) = long();
        for (roomy, most) in [(true, 6), (false, 100)] {
            let place = Place { roomy, ..list() };
            let mut kept = None;
            let mut prepared = 0;
            for step in 0..100 {
                let offset = 400.0 + step as f32 * 4.0;
                let shown = long_scrolled(&text, place, offset);
                prepared += frame(&mut kept, &shown, place);
                let kept = kept.as_ref().expect("kept");
                if let [(known, was)] = kept.whole.as_slice() {
                    let now = Mark::of(&shown[0], place.transformation)
                        .expect("a paragraph");
                    assert_eq!(words_of(known), words_of(&shown[0]));
                    let (_, by) = was.step(&now).expect("whole pixels");
                    let seen = place.seen().expect("in the window");
                    assert!(was.clip.y + by as f32 <= seen.y);
                    assert!(
                        was.clip.y + was.clip.height + by as f32
                            >= seen.y + seen.height
                    );
                }
            }
            assert!(prepared <= most, "{prepared}, roomy: {roomy}");
            assert!(roomy || prepared == most, "{prepared}");
        }
    }

    /// BACKCORD port: a label whose colour changes on each frame is prepared
    /// alone, whether its list scrolls or not.
    #[test]
    fn a_text_that_changes_each_frame_is_prepared_alone() {
        let rows: Vec<_> = (0..100).map(|_| words("aa", 14.0)).collect();
        for speed in [0.0, 1.0] {
            let mut kept = None;
            for step in 0..12_u8 {
                let offset = 100.0 + f32::from(step) * speed;
                let mut text = scrolled(&rows, list(), offset);
                let shown = text.len();
                if let Text::Paragraph { color, .. } = &mut text[9] {
                    *color = Color::WHITE.scale_alpha(f32::from(step) / 20.0);
                }
                let prepared = frame(&mut kept, &text, list());
                if step < 2 {
                    assert_eq!(prepared, shown);
                } else {
                    assert!(prepared <= 5, "{prepared} at {step}, {speed}");
                }
            }
        }
    }

    /// BACKCORD port: what f32 loses doesn't take a text to the next pixel,
    /// and one above the window's top is where it'd be further down.
    #[test]
    fn a_text_is_on_the_same_pixel_however_it_got_there() {
        // A row 4100 down, scrolled by each whole number of pixels at 125%.
        for pixels in 0..2000_u16 {
            let place = Point::new(0.0, 4100.0)
                * (Transformation::scale(1.25)
                    * Transformation::translate(
                        0.0,
                        -f32::from(pixels) / 1.25,
                    ));
            assert_eq!(settled(place.y), 5125.0 - f32::from(pixels));
        }
        for place in [-0.3_f32, -1.0, -6.75] {
            assert_eq!(whole_down(place) + 10.0, (place + 10.0).trunc());
        }
        assert_eq!(whole_down(3.25), 3.25);
    }

    /// BACKCORD port: frames that prepare nothing never trim, so what they
    /// keep stays; a little text changing each frame trims now and then, all
    /// of it changing every few frames, and a full atlas at once.
    #[test]
    fn the_atlas_is_trimmed_as_its_words_change() {
        let mut upkeep = Upkeep::default();
        let mut frame = |changed: usize, full: bool| {
            upkeep.drawn = 100;
            upkeep.changed += changed;
            upkeep.prepared = changed > 0;
            upkeep.full = full;
            let version = upkeep.version;
            let due = upkeep.due();
            assert_eq!(upkeep.version, version + u64::from(due));
            due
        };
        assert!((0..1000).all(|_| !frame(0, false)));
        assert_eq!((0..240).filter(|_| frame(1, false)).count(), 2);
        assert_eq!((0..20).filter(|_| frame(100, false)).count(), 4);
        assert!(frame(1, true));
        assert!(!frame(1, false));
    }

    /// BACKCORD port: a frame that left letters out and trims the atlas too
    /// still has the next one asked for, and one that left none doesn't.
    #[test]
    fn letters_left_out_of_a_frame_that_trims_are_still_to_come() {
        let mut upkeep = Upkeep::default();
        let mut frame = |unfinished: bool| {
            upkeep.prepared = true;
            upkeep.full = true;
            upkeep.unfinished |= unfinished;
            assert!(upkeep.due());
            // As `Pipeline::unfinished` asks once the frame is drawn.
            std::mem::take(&mut upkeep.unfinished)
        };
        assert!(frame(true));
        assert!(!frame(false));
    }

    /// What a future that's ready at once gives, or soon.
    fn ready<T>(future: impl Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);
        let mut context =
            std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(done) =
                future.as_mut().poll(&mut context)
            {
                return done;
            }
            std::thread::yield_now();
        }
    }

    fn renderer() -> crate::Renderer {
        crate::set_enabled(true);
        ready(<crate::Renderer as Headless>::new(
            Font::DEFAULT,
            Pixels(14.0),
            None,
        ))
        .expect("a graphics card")
    }

    /// A square at `x`, under two layers of words; its pixels.
    fn picture(
        renderer: &mut crate::Renderer,
        x: f32,
        texts: [(&Paragraph, Color); 2],
        scale: f32,
    ) -> Vec<u8> {
        let window = Rectangle::with_size(Size::new(200.0, 80.0));
        renderer.reset(window);
        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(
                    Point::new(x, 10.0),
                    Size::new(20.0, 20.0),
                ),
                ..Quad::default()
            },
            Color::from_rgb(1.0, 0.0, 0.0),
        );
        for (row, (paragraph, color)) in texts.into_iter().enumerate() {
            let line = Rectangle::new(
                Point::new(0.0, row as f32 * 40.0),
                Size::new(200.0, 40.0),
            );
            renderer.start_layer(line);
            renderer.fill_paragraph(paragraph, line.position(), color, line);
            renderer.end_layer();
        }
        Headless::screenshot(
            renderer,
            Size::new((200.0 * scale) as u32, (80.0 * scale) as u32),
            scale,
            Color::BLACK,
        )
    }

    /// `rows`, 20 tall each, in a list 300 tall under 10 of nothing,
    /// scrolled to `offset`; the window's pixels.
    fn list_picture(
        renderer: &mut crate::Renderer,
        rows: &[Paragraph],
        offset: f32,
        scale: f32,
    ) -> Vec<u8> {
        renderer.reset(Rectangle::with_size(Size::new(200.0, 320.0)));
        let list =
            Rectangle::new(Point::new(0.0, 10.0), Size::new(200.0, 300.0));
        let view = Rectangle {
            y: list.y + offset,
            ..list
        };
        renderer.start_layer(list);
        renderer.start_transformation(Transformation::translate(0.0, -offset));
        for (row, paragraph) in rows.iter().enumerate() {
            let top = 10.0 + row as f32 * 20.0;
            let height = paragraph.min_bounds().height.max(20.0);
            if top < view.y + view.height && top + height > view.y {
                renderer.fill_paragraph(
                    paragraph,
                    Point::new(4.0, top),
                    Color::WHITE,
                    view,
                );
            }
        }
        renderer.end_transformation();
        renderer.end_layer();
        Headless::screenshot(
            renderer,
            Size::new((200.0 * scale) as u32, (320.0 * scale) as u32),
            scale,
            Color::BLACK,
        )
    }

    /// BACKCORD port: the first frame with text compiles no shader for it:
    /// its pipeline was made with the engine, and is the one it asks for.
    #[test]
    #[ignore = "starts the graphics card, which the tests never do by themselves"]
    fn the_first_text_finds_its_pipeline_made() {
        let mut renderer = renderer();
        let made = |renderer: &crate::Renderer| {
            renderer.engine.text_pipeline.cache.pipelines()
        };
        assert_eq!(made(&renderer), 1);
        let (first, second) = (words("First", 14.0), words("Second", 14.0));
        let white = Color::WHITE;
        let drawn = picture(
            &mut renderer,
            0.0,
            [(&first, white), (&second, white)],
            1.0,
        );
        assert!(drawn.chunks(4).any(|pixel| pixel[1] > 128), "words");
        assert_eq!(made(&renderer), 1);
    }

    /// BACKCORD port: a frame that keeps its text has the same pixels as one
    /// a new renderer prepares, whatever changed around it.
    #[test]
    #[ignore = "starts the graphics card, which the tests never do by themselves"]
    fn kept_text_looks_as_text_prepared_anew() {
        let mut kept = renderer();
        let (first, second) = (words("First line", 14.0), words("Second", 14.0));
        let white = Color::WHITE;
        let still = [(&first, white), (&second, white)];
        let faded = [(&first, white), (&second, white.scale_alpha(0.5))];

        let _ = text_layers();
        let _ = picture(&mut kept, 0.0, still, 1.0);
        assert_eq!(text_layers(), (2, 0));
        for (x, texts, scale, counted) in [
            // Only the square moves.
            (50.0, still, 1.0, (0, 2)),
            // One text fades, and is back.
            (50.0, faded, 1.0, (1, 1)),
            (50.0, still, 1.0, (1, 1)),
            // Another scale, then the same again.
            (50.0, still, 2.0, (2, 0)),
            (90.0, still, 2.0, (0, 2)),
        ] {
            let pixels = picture(&mut kept, x, texts, scale);
            assert_eq!(text_layers(), counted, "at {x}, scale {scale}");
            assert!(pixels == picture(&mut renderer(), x, texts, scale));
            let _ = text_layers();
        }

        // A list scrolls, down and up, by whole pixels at a scale of 1 and
        // of 1.5: the same pixels as prepared anew, most of it only moved.
        let rows: Vec<_> = (0..40)
            .map(|row| words(&format!("Row {row} gjpqy"), 14.0))
            .collect();
        for scale in [1.0, 1.5] {
            let _ = text_layers();
            for step in (0..60).chain((0..60).rev()) {
                let offset = step as f32 * 2.0;
                let pixels = list_picture(&mut kept, &rows, offset, scale);
                if step % 7 == 0 {
                    let (prepared, moved) = text_layers();
                    let mut new = renderer();
                    assert!(
                        pixels == list_picture(&mut new, &rows, offset, scale),
                        "scrolled {offset} at {scale}"
                    );
                    let _ = text_layers();
                    assert!(step == 0 || moved > prepared);
                }
            }
        }

        // A text taller than the list, and one row fading in it.
        let long = vec!["gjpqy \u{c1}\u{c9} Sphinx"; 80].join("\n");
        let long = Paragraph::with_text(core::Text {
            content: &long,
            bounds: Size::new(180.0, f32::INFINITY),
            size: Pixels(14.0),
            line_height: LineHeight::default(),
            font: Font::DEFAULT,
            align_x: Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: Shaping::Basic,
            wrapping: Wrapping::None,
        });
        for scale in [1.0, 1.5] {
            for step in (0..80).chain((0..80).rev()) {
                let offset = step as f32 * 6.0;
                let pixels = list_picture(
                    &mut kept,
                    std::slice::from_ref(&long),
                    offset,
                    scale,
                );
                if step % 9 == 0 {
                    assert!(
                        pixels
                            == list_picture(
                                &mut renderer(),
                                std::slice::from_ref(&long),
                                offset,
                                scale
                            ),
                        "long, scrolled {offset} at {scale}"
                    );
                }
            }
        }

        // Words of ever other sizes grow the atlas, and trims and evictions
        // follow, while the first line stays.
        for step in 0..400_u16 {
            let other = words("Sphinx of quartz", 8.0 + f32::from(step) * 0.05);
            let texts = [(&first, white), (&other, white)];
            let pixels = picture(&mut kept, 0.0, texts, 1.0);
            if step % 50 == 49 {
                assert!(pixels == picture(&mut renderer(), 0.0, texts, 1.0));
            }
        }
    }
}
