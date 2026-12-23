use crate::core::alignment;
use crate::core::text::Alignment;
use crate::core::{Rectangle, Size, Transformation};
use crate::graphics::cache;
use crate::graphics::color;
use crate::graphics::text::cache::{self as text_cache, Cache as BufferCache};
use crate::graphics::text::{Editor, Paragraph, font_system, to_color};

use rustc_hash::FxHashMap;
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

/// BACKCORD port: the texts prepared, and those kept from the frame before,
/// since `text_layers` was last asked.
static PREPARED: AtomicU64 = AtomicU64::new(0);
static REUSED: AtomicU64 = AtomicU64::new(0);

/// BACKCORD port: how many layers' texts every window's frames prepared, and
/// how many they drew again as they were, since this was last asked.
pub fn text_layers() -> (u64, u64) {
    (
        PREPARED.swap(0, atomic::Ordering::Relaxed),
        REUSED.swap(0, atomic::Ordering::Relaxed),
    )
}

pub type Batch = Vec<Item>;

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
        *self = Self {
            version: self.version + 1,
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
    /// None when what it holds can't be drawn again.
    kept: Option<Kept>,
}

/// BACKCORD port: all that a prepared text depends on. The words are held
/// weakly, which also keeps their address from being given to others.
struct Kept {
    text: Vec<Text>,
    place: Place,
    since: Since,
}

/// BACKCORD port: where a group's text is drawn, in pixels.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    bounds: Rectangle,
    transformation: Transformation,
    window: cryoglyph::Resolution,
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

pub struct State {
    // BACKCORD port: stock had the renderers alone, prepared each frame.
    slots: Vec<Slot>,
    /// The groups this frame drew again as they were.
    reused: usize,
    prepare_layer: usize,
    cache: BufferCache,
    storage: Storage,
    // BACKCORD port: one scaler context for every glyph drawn, so its fonts
    // and hinting instances stay between texts and frames. Stock made one
    // for each layer's text each frame, and the first glyph of a font new
    // to the atlas ran the font's hinting programs again.
    swash: cryoglyph::SwashCache,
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
        }
    }

    pub fn prepare(
        &mut self,
        pipeline: &Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport: &Viewport,
        encoder: &mut wgpu::CommandEncoder,
        batch: &Batch,
        layer_bounds: Rectangle,
        layer_transformation: Transformation,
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
                        self.slots.push(Slot {
                            renderer: cryoglyph::TextRenderer::new(
                                atlas,
                                device,
                                wgpu::MultisampleState::default(),
                                None,
                            ),
                            kept: None,
                        });
                    }

                    // BACKCORD port: a text that's as it was, where it was,
                    // is drawn again as prepared. A slot is one group's even
                    // when its text finds no room: `render` counts on it.
                    let slot = &mut self.slots[self.prepare_layer];
                    self.prepare_layer += 1;
                    let place = Place {
                        bounds: layer_bounds * layer_transformation,
                        transformation: layer_transformation * *transformation,
                        window: viewport.0.resolution(),
                    };
                    let since = Since {
                        version: upkeep.version,
                        errors: crate::errors::count(),
                    };
                    upkeep.drawn += text.len();
                    let unchanged = slot.kept.as_ref().filter(|kept| {
                        kept.place == place && all_same(&kept.text, text)
                    });
                    if unchanged.is_some_and(|kept| kept.since == since) {
                        self.reused += 1;
                        continue;
                    }
                    if unchanged.is_none() {
                        upkeep.changed += text.len();
                    }
                    upkeep.prepared = true;

                    let result = prepare(
                        device,
                        queue,
                        &viewport.0,
                        encoder,
                        &mut slot.renderer,
                        atlas,
                        &mut self.cache,
                        &mut self.swash,
                        text,
                        place.bounds,
                        place.transformation,
                    );

                    match result {
                        Ok(()) => {
                            // The room of the words before is used again.
                            let mut words = slot
                                .kept
                                .take()
                                .map(|kept| kept.text)
                                .unwrap_or_default();
                            words.clear();
                            words.extend_from_slice(text);
                            slot.kept = Some(Kept {
                                text: words,
                                place,
                                since,
                            });
                        }
                        Err(cryoglyph::PrepareError::AtlasFull) => {
                            // If the atlas cannot grow, then all bets are off.
                            // Instead of panicking, we will just pray that the result
                            // will be somewhat readable...
                            slot.kept = None;
                            upkeep.full = true;
                        }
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

    pub fn render<'a>(
        &'a self,
        pipeline: &'a Pipeline,
        viewport: &'a Viewport,
        start: usize,
        batch: &'a Batch,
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

                    slot.renderer
                        .render(&shared.atlas, &viewport.0, render_pass)
                        .expect("Render text");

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
        // Nothing is held of the groups this frame didn't have.
        for slot in &mut self.slots[self.prepare_layer..] {
            slot.kept = None;
        }
        self.storage.trim();
        // The atlas keeps the glyphs' pictures: none stays here too.
        self.swash.image_cache.clear();

        self.prepare_layer = 0;
    }
}

fn prepare(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    viewport: &cryoglyph::Viewport,
    encoder: &mut wgpu::CommandEncoder,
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

            let position = position * transformation * layer_transformation;

            let clip_bounds = layer_bounds.intersection(
                &(clip_bounds * transformation * layer_transformation),
            )?;

            Some(cryoglyph::TextArea {
                buffer,
                left: position.x,
                top: position.y,
                scale: transformation.scale_factor()
                    * layer_transformation.scale_factor(),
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
