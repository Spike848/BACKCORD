//! Pictures in messages: one piece ([`Shot`]) that puts a core picture in a
//! box (at its own size, cut to cover a tile, or fitted within), on its
//! ground while it comes, playing while it moves, blurred under a spoiler's
//! cover until revealed; and the gallery that lays a message's pictures out
//! (one at its own size, several in Discord's mosaic).
//! Attachments, galleries, embeds' pictures, cards' thumbnails and stickers
//! all show through it.

use std::sync::Arc;

use backcord_core::chat::{self, Attachment, Picture, Placement};
use iced::{
    Alignment, Color, Element, Length, Rectangle, Size,
    widget::{Space, container, stack, text},
};

use crate::{
    app::Message,
    fonts::BOLD,
    pictures::Icon,
    style::rounded,
    widgets::{Pic, come},
};

/// A gallery's two-across tiles (half its width) and the gap between
/// them, as Discord's client lays out several pictures.
pub const TILE: f32 = 273.0;
pub const TILE_GAP: f32 = 4.0;
/// A spoiler's blur: the picture averaged down to this many pixels across,
/// drawn large.
pub const BLUR_SIDE: u32 = 10;
/// A placeholder's longer side, in pixels.
const PLACEHOLDER: f32 = 32.0;
/// The spoiler cover's dimming.
const COVER_DIM: Color = Color::from_rgba8(0, 0, 0, 0x59 as f32 / 255.0);

/// How a picture fills its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Scaled to fill the box and cut to it about its middle.
    Cover,
    /// Scaled to fit inside the box, keeping its shape, in the middle.
    Contain,
}

/// What hides a picture, blurred under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// Its sender's spoiler mark, or a plugin's: a click shows it.
    Spoiler,
    /// Discord marked it as sensitive and the account's filters blur it: a
    /// click shows it.
    Sensitive,
    /// The account's filters block it: nothing here shows it.
    Blocked,
}

impl Cover {
    pub fn word(self) -> &'static str {
        match self {
            Self::Spoiler => backcord_iced_kit::i18n::tr("SPOILER"),
            Self::Sensitive => backcord_iced_kit::i18n::tr("SENSITIVE"),
            Self::Blocked => backcord_iced_kit::i18n::tr("BLOCKED"),
        }
    }
}

/// The narrowest a cover shows its word at; under it, a crossed eye.
const WORD_ROOM: f32 = 120.0;

/// A picture in a box.
pub struct Shot<'a> {
    /// The core's picture; none while it comes.
    pub picture: Option<&'a Arc<Picture>>,
    /// A tiny blurred copy to show in its place while it comes.
    pub placeholder: Option<&'a Arc<Picture>>,
    pub size: Size,
    pub fit: Fit,
    pub radius: f32,
    /// Under a spoiler's cover, or a filter's.
    pub cover: Option<Cover>,
    /// Its ground shows in its place while it comes (or its copy at this
    /// size is made); a sticker has none. Once drawn, a picture's
    /// see-through parts show what is behind its box, as Discord's do.
    pub ground: bool,
    /// Which picture it is, for one that fades in over its placeholder the
    /// first time it's seen (`widgets::come::reveal`), and how long it
    /// waits to.
    pub comes: Option<(u64, std::time::Duration)>,
}

impl<'a> Shot<'a> {
    pub fn new(picture: Option<&'a Arc<Picture>>, size: Size) -> Self {
        Self {
            picture,
            placeholder: None,
            size,
            fit: Fit::Cover,
            radius: 0.0,
            cover: None,
            ground: true,
            comes: None,
        }
    }

    /// Fades in the first time `key` is seen.
    pub fn comes(self, key: &impl std::hash::Hash) -> Self {
        self.comes_after(key, 0)
    }

    /// As [`Shot::comes`], a little after the `place` tiles before it.
    pub fn comes_after(mut self, key: &impl std::hash::Hash, place: usize) -> Self {
        let wait = std::time::Duration::from_millis(12 * (place % 8) as u64);
        self.comes = Some((crate::widgets::motion::key(key), wait));
        self
    }

    pub fn placeholder(mut self, placeholder: Option<&'a Arc<Picture>>) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Under a spoiler's cover while `covered`.
    pub fn covered(self, covered: bool) -> Self {
        self.cover(covered.then_some(Cover::Spoiler))
    }

    pub fn cover(mut self, cover: Option<Cover>) -> Self {
        self.cover = cover;
        self
    }

    pub fn bare(mut self) -> Self {
        self.ground = false;
        self
    }
}

/// Where each of a message's pictures goes in its gallery, and its size.
#[derive(Clone, Debug, PartialEq)]
pub struct Gallery {
    /// Each picture's attachment index and box, from the gallery's corner.
    pub cells: Vec<(usize, Rectangle)>,
    pub size: Size,
}

impl Gallery {
    /// The pictures of `attachments` placed at `placement` (those with a
    /// preview, coming, or a video): one at its own size, several in
    /// Discord's mosaic ([`mosaic`]); scaled to be at most `room` wide.
    pub fn of(attachments: &[Attachment], placement: Placement, room: f32) -> Self {
        let pictures: Vec<(usize, &Attachment)> = attachments
            .iter()
            .enumerate()
            .filter(|(_, attachment)| attachment.placement == placement && pictured(attachment))
            .collect();
        if no_mosaic() && pictures.len() > 1 {
            return Self::stacked(&pictures, room);
        }
        let (cells, size) = match pictures.as_slice() {
            [] => (Vec::new(), Size::ZERO),
            [(index, attachment)] => {
                let size = coming_size(attachment);
                (vec![(*index, Rectangle::with_size(size))], size)
            }
            _ => {
                let (boxes, size) = mosaic(pictures.len());
                let cells = pictures
                    .iter()
                    .map(|(index, _)| *index)
                    .zip(boxes)
                    .collect();
                (cells, size)
            }
        };
        let gallery = Self { cells, size };
        if room > 0.0 && gallery.size.width > room {
            let scale = room / gallery.size.width;
            gallery.scaled(scale)
        } else {
            gallery
        }
    }

    /// No Mosaic: the pictures one under the other, each at its own size,
    /// scaled down alone to be at most `room` wide.
    fn stacked(pictures: &[(usize, &Attachment)], room: f32) -> Self {
        let mut cells = Vec::with_capacity(pictures.len());
        let (mut y, mut width) = (0.0f32, 0.0f32);
        for (index, attachment) in pictures {
            let mut size = coming_size(attachment);
            if room > 0.0 && size.width > room {
                let scale = room / size.width;
                size = Size::new(room.floor(), (size.height * scale).floor().max(1.0));
            }
            cells.push((*index, Rectangle::new(iced::Point::new(0.0, y), size)));
            y += size.height + TILE_GAP;
            width = width.max(size.width);
        }
        Self {
            cells,
            size: Size::new(width, (y - TILE_GAP).max(0.0)),
        }
    }

    fn scaled(self, scale: f32) -> Self {
        // A side is never nothing; a place may be: the first column and row
        // stay at the gallery's corner.
        let place = |at: f32| (at * scale).floor();
        let whole = |side: f32| place(side).max(1.0);
        Self {
            cells: self
                .cells
                .into_iter()
                .map(|(index, cell)| {
                    (
                        index,
                        Rectangle::new(
                            iced::Point::new(place(cell.x), place(cell.y)),
                            Size::new(whole(cell.width), whole(cell.height)),
                        ),
                    )
                })
                .collect(),
            size: Size::new(whole(self.size.width), whole(self.size.height)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

/// No Mosaic: several pictures show one under the other, each whole.
static NO_MOSAIC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_no_mosaic(on: bool) {
    NO_MOSAIC.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn no_mosaic() -> bool {
    !cfg!(test) && NO_MOSAIC.load(std::sync::atomic::Ordering::Relaxed)
}

/// Where each of `count` pictures (two or more) goes, in order, as
/// Discord lays them out, 550 px wide: two side by side; three as one
/// large on the left and two on its right; four two by two; more in rows
/// of three under a row of one (a wide one) or two for what's left over.
/// Each is cut to its box about its middle.
pub fn mosaic(count: usize) -> (Vec<Rectangle>, Size) {
    let width = 2.0 * TILE + TILE_GAP;
    if count == 3 {
        let small = ((width - 2.0 * TILE_GAP) / 3.0).floor();
        let large = width - TILE_GAP - small;
        let height = 2.0 * small + TILE_GAP;
        let right = large + TILE_GAP;
        return (
            vec![
                Rectangle::new(iced::Point::ORIGIN, Size::new(large, height)),
                Rectangle::new(iced::Point::new(right, 0.0), Size::new(small, small)),
                Rectangle::new(
                    iced::Point::new(right, small + TILE_GAP),
                    Size::new(small, small),
                ),
            ],
            Size::new(width, height),
        );
    }
    let mut rows = match (count, count % 3) {
        (2, _) => vec![2],
        (4, _) => vec![2, 2],
        (_, 1) => vec![1],
        (_, 2) => vec![2],
        _ => Vec::new(),
    };
    if count > 4 {
        rows.extend(std::iter::repeat_n(3, count / 3));
    }
    let mut cells = Vec::with_capacity(count);
    let mut y = 0.0;
    for across in rows {
        // Whole pixels, the last box taking what's over.
        let pitch = (width + TILE_GAP) / across as f32;
        let height = if across == 1 {
            TILE
        } else {
            (pitch - TILE_GAP).round()
        };
        for place in 0..across {
            let x = (place as f32 * pitch).round();
            let end = ((place + 1) as f32 * pitch - TILE_GAP).round();
            cells.push(Rectangle::new(
                iced::Point::new(x, y),
                Size::new(end - x, height),
            ));
        }
        y += height + TILE_GAP;
    }
    (cells, Size::new(width, y - TILE_GAP))
}

/// Whether an attachment shows as a picture: a preview, one on its way, or
/// a video (which plays even without its poster).
pub fn pictured(attachment: &Attachment) -> bool {
    attachment.preview.is_some() || loading(attachment) || attachment.video
}

/// A picture whose preview is on its way.
pub fn loading(attachment: &Attachment) -> bool {
    (attachment.image || attachment.video)
        && attachment.preview.is_none()
        && !attachment.preview_failed
}

/// The size a preview shows at: the one it was asked for at, so it takes no
/// other room once it comes; else its picture's, or the size the sender
/// gave, fitted to the preview box; else that box's width by 200.
pub fn coming_size(attachment: &Attachment) -> Size {
    if let Some((width, height)) = attachment.shown_size {
        return Size::new(width as f32, height as f32);
    }
    let known = attachment
        .preview
        .as_ref()
        .map(|picture| (picture.width, picture.height))
        .or(attachment.dimensions);
    let Some((width, height)) = known else {
        return Size::new(chat::PREVIEW_WIDTH as f32, 200.0);
    };
    let scale = f64::min(
        1.0,
        f64::min(
            f64::from(chat::PREVIEW_WIDTH) / f64::from(width.max(1)),
            f64::from(chat::PREVIEW_HEIGHT) / f64::from(height.max(1)),
        ),
    );
    let side = |side: u32| ((f64::from(side) * scale).round() as f32).max(1.0);
    Size::new(side(width), side(height))
}

/// How large a `picture` that size shows whole in a box `size` across.
pub(crate) fn contained(picture: (u32, u32), size: Size) -> Size {
    let (width, height) = (picture.0 as f32, picture.1 as f32);
    let scale = f32::min(size.width / width, size.height / height);
    Size::new(
        (width * scale).round().max(1.0),
        (height * scale).round().max(1.0),
    )
}

/// The size in pixels to draw a still at that shows at `shown` units, `scale`
/// pixels each: its own when that's what it takes, up to rounding; those
/// pixels when it has them, for a sharp copy; its own again when it falls
/// short of them but has its place's shape, which the renderer then
/// stretches once; else `shown`, stretched.
fn drawn_size(picture: (u32, u32), shown: (u32, u32), scale: f32) -> (u32, u32) {
    if scale <= 1.0 {
        return shown;
    }
    let pixels = |side: u32| (side as f32 * scale).round() as u32;
    let wanted = (pixels(shown.0), pixels(shown.1));
    if picture.0.abs_diff(wanted.0) <= 2 && picture.1.abs_diff(wanted.1) <= 2 {
        picture
    } else if picture.0 >= wanted.0 && picture.1 >= wanted.1 {
        wanted
    } else if picture.0 >= shown.0
        && picture.1 >= shown.1
        && crate::animated::same_shape(picture, shown)
    {
        picture
    } else {
        shown
    }
}

impl<'a> crate::ctx::Ctx<'a> {
    /// A picture in its box: the core's own pixels when it fills the box
    /// at its own size, else a copy at the box's size (made off the window's
    /// thread; until then what the last view drew of it, stretched, or for
    /// one not drawn before, the picture itself where it has its place's
    /// shape, else its placeholder); a moving one plays.
    pub fn shot(self, shot: Shot<'_>) -> Element<'a, Message> {
        let Shot {
            picture,
            placeholder,
            size,
            fit,
            radius,
            cover,
            ground,
            comes,
        } = shot;
        // A page laid out only for its names never shows: its pictures are
        // neither copied nor played.
        let shown = picture.filter(|picture| {
            picture.width > 0 && picture.height > 0 && !crate::form::is_listing()
        });
        // Where the picture goes in its box: the whole box, or for Contain
        // the middle at its shape.
        let at = match (shown, fit) {
            (Some(picture), Fit::Contain) => {
                let drawn = contained((picture.width, picture.height), size);
                Rectangle::new(
                    iced::Point::new(
                        ((size.width - drawn.width) / 2.0).round(),
                        ((size.height - drawn.height) / 2.0).round(),
                    ),
                    drawn,
                )
            }
            _ => Rectangle::with_size(size),
        };
        let (width, height) = (at.width as u32, at.height as u32);
        let made = shown.map_or((width, height), |picture| {
            drawn_size((picture.width, picture.height), (width, height), self.scale)
        });
        // A picture drawn takes its ground's place: its see-through parts
        // show what is behind it, as Discord's do.
        let hidden;
        // Whether that's the picture itself.
        let mut real = false;
        let inner: Element<'_, Message> = match shown {
            Some(picture) if cover.is_some() => {
                // Averaged down to a few pixels and drawn large: a blur.
                let side = BLUR_SIDE.min(picture.width.max(picture.height));
                let scale = picture.width.max(picture.height) as f32 / side as f32;
                let small = (
                    ((picture.width as f32 / scale).ceil() as u32).max(1),
                    ((picture.height as f32 / scale).ceil() as u32).max(1),
                );
                // Taken before what follows, which may use the fitter too.
                let blur = self
                    .pictures
                    .fitter
                    .borrow_mut()
                    .get(picture, small.0, small.1, false);
                match blur {
                    Some(blur) => {
                        hidden = true;
                        Pic::new(blur, size)
                            .at(Rectangle::with_size(size))
                            .radius(radius)
                            .into()
                    }
                    None => {
                        let (inner, drawn) = self.coming(placeholder, size, radius);
                        hidden = drawn;
                        inner
                    }
                }
            }
            Some(picture) if picture.animation.is_some() && self.plays => {
                hidden = true;
                real = true;
                // Its first frame until the player has one, so it never
                // goes bare as it starts or goes on: the picture's own
                // pixels, or where a cover would stretch those, the frame
                // it's playing, or before any its first cut to its place.
                let fits =
                    crate::animated::same_shape((picture.width, picture.height), (width, height));
                let still = if fits || fit != Fit::Cover {
                    let mut previews = self.pictures.previews.borrow_mut();
                    Some(previews.get(picture, crate::pictures::shared))
                } else {
                    let playing = self.pictures.players.frame_of(picture);
                    playing.or_else(|| {
                        (width > 0 && height > 0)
                            .then(|| self.fit_here(picture, width, height, true))
                            .flatten()
                    })
                };
                self.pictures.players.at_scale(self.scale);
                self.pictures
                    .animated(picture, size, at, fit == Fit::Cover)
                    .still(still)
                    .radius(radius)
                    .into()
            }
            Some(picture) if (picture.width, picture.height) == made => {
                let handle = self
                    .pictures
                    .previews
                    .borrow_mut()
                    .get(picture, crate::pictures::shared);
                // Drawn at another size later, it stands in until its copy
                // comes.
                self.pictures
                    .fitter
                    .borrow_mut()
                    .drew(picture, fit == Fit::Cover, &handle);
                hidden = true;
                real = true;
                Pic::new(handle, size).at(at).radius(radius).into()
            }
            Some(picture) => {
                let mut fitter = self.pictures.fitter.borrow_mut();
                // One that just stopped playing stays at the frame it was
                // showing until its still's copy comes.
                if picture.animation.is_some()
                    && let Some(frame) = self.pictures.players.frame_of(picture)
                {
                    fitter.drew(picture, fit == Fit::Cover, &frame);
                }
                let copy = fitter.get(picture, made.0, made.1, fit == Fit::Cover);
                drop(fitter);
                // Drawn for the first time, the picture itself stands in
                // where stretching it doesn't show, else its placeholder.
                let copy = copy.or_else(|| {
                    let own = (picture.width, picture.height);
                    (fit == Fit::Contain || crate::animated::same_shape(own, (width, height))).then(
                        || {
                            self.pictures
                                .previews
                                .borrow_mut()
                                .get(picture, crate::pictures::shared)
                        },
                    )
                });
                match copy {
                    Some(handle) => {
                        hidden = true;
                        real = true;
                        Pic::new(handle, size).at(at).radius(radius).into()
                    }
                    None => {
                        let (inner, drawn) = self.coming(placeholder, size, radius);
                        hidden = drawn;
                        inner
                    }
                }
            }
            None => {
                let (inner, drawn) = self.coming(placeholder, size, radius);
                hidden = drawn;
                inner
            }
        };
        let inner = match comes.filter(|_| real) {
            Some((key, wait)) => {
                let under = if come::seen(key) {
                    come::Under::default()
                } else {
                    come::Under {
                        blur: self.blur(placeholder, size),
                        ground: ground.then_some(self.look.theme.raised),
                        radius,
                    }
                };
                come::reveal(inner, key, wait, under)
            }
            None => inner,
        };
        let mut layers = stack![inner].width(size.width).height(size.height);
        if let Some(cover) = cover {
            layers = layers.push(self.cover_over(cover, size.width, radius));
        }
        let boxed = container(layers).width(size.width).height(size.height);
        if !ground || hidden {
            return boxed.into();
        }
        let raised = self.look.theme.raised;
        boxed.style(move |_| rounded(raised, radius)).into()
    }

    /// What shows in a picture's box while it comes: its placeholder, cut
    /// to the box's shape and drawn large, a blur of what comes, or nothing;
    /// and whether anything does.
    fn coming(
        self,
        placeholder: Option<&Arc<Picture>>,
        size: Size,
        radius: f32,
    ) -> (Element<'a, Message>, bool) {
        match self.blur(placeholder, size) {
            Some(blur) => (Pic::new(blur, size).radius(radius).into(), true),
            None => (
                Space::new().width(size.width).height(size.height).into(),
                false,
            ),
        }
    }

    /// A placeholder cut to a box's shape, to draw as large as it.
    fn blur(
        self,
        placeholder: Option<&Arc<Picture>>,
        size: Size,
    ) -> Option<iced::advanced::image::Handle> {
        let small = PLACEHOLDER / size.width.max(size.height).max(1.0);
        let side = |side: f32| ((side * small).round() as u32).max(1);
        placeholder.and_then(|blur| self.fit(blur, side(size.width), side(size.height), true))
    }

    /// A spoiler's cover over a picture: the picture dimmed, "SPOILER" on a
    /// pill.
    pub fn spoiler_cover(self, radius: f32) -> Element<'a, Message> {
        self.cover_over(Cover::Spoiler, f32::INFINITY, radius)
    }

    /// What hides a picture `width` across: the picture dimmed, and why on
    /// a pill; a small picture's filter shows as a crossed eye.
    fn cover_over(self, cover: Cover, width: f32, radius: f32) -> Element<'a, Message> {
        if cover != Cover::Spoiler && width < WORD_ROOM {
            return container(self.look.glyph(Icon::EyeOff, 20, Color::WHITE))
                .center(Length::Fill)
                .style(move |_| rounded(COVER_DIM, radius))
                .into();
        }
        container(
            container(text(cover.word()).size(14).font(BOLD).color(Color::WHITE))
                .padding([0, 12])
                .height(28)
                .align_y(Alignment::Center)
                .style(|_| rounded(crate::style::SMOKE, 14)),
        )
        .center(Length::Fill)
        .style(move |_| rounded(COVER_DIM, radius))
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No Mosaic: each picture whole under the one before, the wide one
    /// scaled to the room alone.
    #[test]
    fn no_mosaic_stacks_pictures_at_their_own_size() {
        let sized = |width, height| Attachment {
            name: "a.png".into(),
            size: None,
            image: true,
            dimensions: Some((width, height)),
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: Placement::Message,
            spoiler: false,
            video: false,
            gif: None,
            url: None,
            description: None,
            ..Default::default()
        };
        let (small, wide) = (sized(100, 50), sized(4000, 1000));
        let room = 400.0;
        let gallery = Gallery::stacked(&[(0, &small), (2, &wide)], room);
        let small_size = coming_size(&small);
        assert_eq!(gallery.cells[0], (0, Rectangle::with_size(small_size)));
        let (index, cell) = gallery.cells[1];
        assert_eq!(index, 2);
        assert_eq!(cell.y, small_size.height + TILE_GAP);
        assert!(cell.width <= room);
        assert_eq!(gallery.size.height, cell.y + cell.height);
    }

    /// A mosaic narrowed to its room starts at the gallery's corner and
    /// stays inside it.
    #[test]
    fn a_narrowed_mosaic_keeps_its_corner_and_its_room() {
        let (boxes, size) = mosaic(4);
        let gallery = Gallery {
            cells: boxes.into_iter().enumerate().collect(),
            size,
        }
        .scaled(0.37);
        assert_eq!(gallery.cells[0].1.position(), iced::Point::ORIGIN);
        for (index, cell) in &gallery.cells {
            assert!(
                cell.x + cell.width <= gallery.size.width
                    && cell.y + cell.height <= gallery.size.height,
                "{index}: {cell:?} in {:?}",
                gallery.size
            );
        }
    }

    /// A picture takes the same room coming as come, however many pixels it
    /// comes with.
    #[test]
    fn a_picture_takes_its_room_before_it_comes() {
        let mut attachment = Attachment {
            name: "a.png".into(),
            size: None,
            image: true,
            dimensions: Some((1600, 1200)),
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: Some((400, 300)),
            placement: Placement::Embed(0),
            spoiler: false,
            video: false,
            gif: None,
            url: None,
            description: None,
            ..Default::default()
        };
        assert_eq!(coming_size(&attachment), Size::new(400.0, 300.0));
        attachment.preview = Some(Arc::new(Picture {
            width: 800,
            height: 600,
            ..Default::default()
        }));
        assert_eq!(coming_size(&attachment), Size::new(400.0, 300.0));
        // One nobody gave a size for is fitted to the preview box.
        attachment.shown_size = None;
        assert_eq!(coming_size(&attachment), Size::new(533.0, 400.0));
    }

    #[test]
    fn stills_are_drawn_at_the_displays_pixels_when_they_have_them() {
        // 100%: a copy at the size it shows.
        assert_eq!(drawn_size((550, 400), (273, 273), 1.0), (273, 273));
        // 150%: its own pixels, a pixel off by rounding.
        assert_eq!(drawn_size((825, 463), (550, 309), 1.5), (825, 463));
        // A tile's pixels, and too few for them: its own, stretched once,
        // where it has the tile's shape.
        assert_eq!(drawn_size((825, 600), (273, 273), 1.5), (410, 410));
        assert_eq!(drawn_size((300, 300), (273, 273), 1.5), (300, 300));
        assert_eq!(drawn_size((400, 300), (273, 273), 1.5), (273, 273));
        assert_eq!(drawn_size((200, 200), (273, 273), 1.5), (273, 273));
    }

    /// Discord's rows for each count, every box inside the mosaic's
    /// 550 px and none over another.
    #[test]
    fn several_pictures_lie_in_discords_mosaic() {
        let rows = |count: usize| {
            let (cells, _) = mosaic(count);
            let mut rows: Vec<usize> = Vec::new();
            let mut last = None;
            for cell in &cells {
                if last == Some(cell.y) {
                    *rows.last_mut().unwrap() += 1;
                } else {
                    rows.push(1);
                }
                last = Some(cell.y);
            }
            rows
        };
        assert_eq!(rows(2), [2]);
        assert_eq!(rows(4), [2, 2]);
        assert_eq!(rows(5), [2, 3]);
        assert_eq!(rows(6), [3, 3]);
        assert_eq!(rows(7), [1, 3, 3]);
        assert_eq!(rows(8), [2, 3, 3]);
        assert_eq!(rows(9), [3, 3, 3]);
        assert_eq!(rows(10), [1, 3, 3, 3]);
        // Three: one large on the left, two on its right, as tall together.
        let (three, size) = mosaic(3);
        assert_eq!(three[0].height, size.height);
        assert_eq!(three[1].x, three[2].x);
        assert!(three[0].width > three[1].width * 1.5);
        for count in 2..=10 {
            let (cells, size) = mosaic(count);
            assert_eq!(cells.len(), count);
            assert_eq!(size.width, 2.0 * TILE + TILE_GAP);
            for (at, cell) in cells.iter().enumerate() {
                assert!(cell.x + cell.width <= size.width && cell.y + cell.height <= size.height);
                for other in &cells[at + 1..] {
                    assert!(
                        cell.intersection(other).is_none(),
                        "{count}: {cell:?} {other:?}"
                    );
                }
            }
        }
    }
}
