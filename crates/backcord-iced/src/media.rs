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

use crate::{app::Message, fonts::BOLD, style::rounded, widgets::Pic};

/// A gallery's two-across tiles (half its width) and the gap between
/// them, as Discord's client lays out several pictures.
pub const TILE: f32 = 273.0;
pub const TILE_GAP: f32 = 4.0;
/// A spoiler's blur: the picture averaged down to this many pixels across,
/// drawn large.
const BLUR_SIDE: u32 = 10;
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

/// A picture in a box.
pub struct Shot<'a> {
    /// The core's picture; none while it comes.
    pub picture: Option<&'a Arc<Picture>>,
    pub size: Size,
    pub fit: Fit,
    pub radius: f32,
    /// Under a spoiler's cover.
    pub covered: bool,
    /// Its ground shows in its place while it comes (or its copy at this
    /// size is made); a sticker has none. Once drawn, a picture's
    /// see-through parts show what is behind its box, as Discord's do.
    pub ground: bool,
}

impl<'a> Shot<'a> {
    pub fn new(picture: Option<&'a Arc<Picture>>, size: Size) -> Self {
        Self {
            picture,
            size,
            fit: Fit::Cover,
            radius: 0.0,
            covered: false,
            ground: true,
        }
    }

    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub fn covered(mut self, covered: bool) -> Self {
        self.covered = covered;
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
        let whole = |side: f32| (side * scale).floor().max(1.0);
        Self {
            cells: self
                .cells
                .into_iter()
                .map(|(index, cell)| {
                    (
                        index,
                        Rectangle::new(
                            iced::Point::new(whole(cell.x), whole(cell.y)),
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

/// The size a preview shows at: its picture's, else the size the sender
/// gave fitted to the preview box as the core decodes to it, else the
/// preview box's width by 200.
pub fn coming_size(attachment: &Attachment) -> Size {
    if let Some(picture) = &attachment.preview {
        return Size::new(picture.width as f32, picture.height as f32);
    }
    let Some((width, height)) = attachment.dimensions else {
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

impl<'a> crate::ctx::Ctx<'a> {
    /// A picture in its box: the core's own pixels when it fills the box
    /// at its own size, else a copy at the box's size (made off the window's
    /// thread; until then what the last view drew of it, stretched, or its
    /// ground for one not drawn before); a moving one plays.
    pub fn shot(self, shot: Shot<'_>) -> Element<'a, Message> {
        let Shot {
            picture,
            size,
            fit,
            radius,
            covered,
            ground,
        } = shot;
        let shown = picture.filter(|picture| picture.width > 0 && picture.height > 0);
        // Where the picture goes in its box: the whole box, or for Contain
        // the middle at its shape.
        let at = match (shown, fit) {
            (Some(picture), Fit::Contain) => {
                let scale = f32::min(
                    size.width / picture.width as f32,
                    size.height / picture.height as f32,
                );
                let drawn = Size::new(
                    (picture.width as f32 * scale).round().max(1.0),
                    (picture.height as f32 * scale).round().max(1.0),
                );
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
        // A picture drawn takes its ground's place: its see-through parts
        // show what is behind it, as Discord's do.
        let mut hidden = false;
        let inner: Element<'_, Message> = match shown {
            Some(picture) if covered => {
                // Averaged down to a few pixels and drawn large: a blur.
                let side = BLUR_SIDE.min(picture.width.max(picture.height));
                let scale = picture.width.max(picture.height) as f32 / side as f32;
                let small = (
                    ((picture.width as f32 / scale).ceil() as u32).max(1),
                    ((picture.height as f32 / scale).ceil() as u32).max(1),
                );
                match self
                    .pictures
                    .fitter
                    .borrow_mut()
                    .get(picture, small.0, small.1, false)
                {
                    Some(blur) => {
                        hidden = true;
                        Pic::new(blur, size)
                            .at(Rectangle::with_size(size))
                            .radius(radius)
                            .into()
                    }
                    None => Space::new().width(size.width).height(size.height).into(),
                }
            }
            Some(picture) if picture.animation.is_some() && self.plays => {
                hidden = true;
                self.pictures
                    .animated(picture, size, at, fit == Fit::Cover)
                    .radius(radius)
                    .into()
            }
            Some(picture) if (picture.width, picture.height) == (width, height) => {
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
                Pic::new(handle, size).at(at).radius(radius).into()
            }
            Some(picture) => {
                match self.pictures.fitter.borrow_mut().get(
                    picture,
                    width,
                    height,
                    fit == Fit::Cover,
                ) {
                    Some(handle) => {
                        hidden = true;
                        Pic::new(handle, size).at(at).radius(radius).into()
                    }
                    None => Space::new().width(size.width).height(size.height).into(),
                }
            }
            None => Space::new().width(size.width).height(size.height).into(),
        };
        let mut layers = stack![inner].width(size.width).height(size.height);
        if covered {
            layers = layers.push(self.spoiler_cover(radius));
        }
        let boxed = container(layers).width(size.width).height(size.height);
        if !ground || hidden {
            return boxed.into();
        }
        let raised = self.look.theme.raised;
        boxed.style(move |_| rounded(raised, radius)).into()
    }

    /// A spoiler's cover over a picture: the picture dimmed, "SPOILER" on a
    /// pill.
    pub fn spoiler_cover(self, radius: f32) -> Element<'a, Message> {
        container(
            container(
                text(backcord_iced_kit::i18n::tr("SPOILER"))
                    .size(14)
                    .font(BOLD)
                    .color(Color::WHITE),
            )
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

impl<'a> crate::ctx::Ctx<'a> {}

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
            placement: Placement::Message,
            spoiler: false,
            video: false,
            gif: None,
            url: None,
            description: None,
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
