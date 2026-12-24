//! Better Image Editor and Unlocked Avatar Zoom: before a new avatar or
//! banner goes to the profile editor, it's framed here, square for an
//! avatar and at the banner's shape for a banner: dragged to move it, the
//! slider or the wheel to zoom in (much further with Unlocked Avatar Zoom),
//! then cut with the `image` crate and handed on as a PNG. Better Image
//! Editor also remembers the last picture and its framing for each profile
//! and kind, and opens on them. With both off, a picture goes as it is.

use std::{path::PathBuf, sync::Arc};

use backcord_core::chat::ProfilePicture;
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Point, Task,
    advanced::image::Handle,
    mouse::ScrollDelta,
    widget::{column, container, mouse_area, row, slider, text},
};

use crate::{
    controls,
    ctx::Cx,
    widgets::press::{Role, press},
};

/// A banner's shape, as Discord shows it: 680 by 240.
const BANNER: f32 = 680.0 / 240.0;
/// The framing's size on screen: an avatar's side, and a banner's width.
const AVATAR_SIDE: f32 = 280.0;
const BANNER_WIDTH: f32 = 476.0;
/// The source kept for the framing on screen, at most this many pixels a side.
const PREVIEW_SOURCE: u32 = 1024;
/// How far in the zoom goes, and with Unlocked Avatar Zoom.
pub const ZOOM: f32 = 3.0;
pub const UNLOCKED_ZOOM: f32 = 12.0;
/// The largest picture made: an avatar's side, a banner's width.
const AVATAR_OUT: u32 = 1024;
const BANNER_OUT: u32 = 1920;

/// What Better Image Editor remembers for a profile's avatar or banner: the
/// picture, and how it was framed.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Framing {
    pub path: String,
    pub zoom: f32,
    pub center: (f32, f32),
}

/// The key a framing is remembered by: the kind, and the server's id for a
/// server's profile.
pub fn target(kind: ProfilePicture, server: Option<&str>) -> String {
    let kind = match kind {
        ProfilePicture::Avatar => "avatar",
        ProfilePicture::Banner => "banner",
    };
    match server {
        Some(server) => format!("{kind}:{server}"),
        None => kind.to_owned(),
    }
}

/// The framing on screen.
#[derive(Debug)]
pub struct Crop {
    kind: ProfilePicture,
    target: String,
    path: PathBuf,
    /// The picture, made smaller for the screen.
    source: Option<Arc<image::RgbaImage>>,
    zoom: f32,
    most: f32,
    /// The middle of what's kept, as a share of the picture's width and
    /// height.
    center: (f32, f32),
    /// Where the pointer is over the framing, and where a drag began with
    /// the middle then.
    pointer: Point,
    drag: Option<(Point, (f32, f32))>,
    shown: Option<Handle>,
    /// It couldn't be read, or cut.
    failed: bool,
    saving: bool,
    remember: bool,
    /// The picture's number, one more for each chosen: a picture replaced
    /// may still answer its read or its cut, and a framing closed its file
    /// dialog too, which count for nothing.
    pub(crate) round: u32,
}

/// Where the arrows take the zoom, less and more: none past its ends.
fn zoom_steps(zoom: f32, most: f32) -> (Option<f32>, Option<f32>) {
    (
        (zoom > 1.0).then(|| (zoom - 0.1).max(1.0)),
        (zoom < most).then(|| (zoom + 0.1).min(most)),
    )
}

/// The next picture's number, never one another framing has.
fn next_round() -> u32 {
    static ROUNDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    ROUNDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// What's done in it.
#[derive(Clone, Debug)]
pub enum Event {
    /// A picture read, by its number.
    Loaded(u32, Option<Arc<image::RgbaImage>>),
    Zoom(f32),
    Scroll(ScrollDelta),
    Pointer(Point),
    Press,
    Release,
    /// Another picture: the file dialog, and what it chose in place of the
    /// picture of that number.
    Another,
    Chosen(u32, Option<PathBuf>),
    /// Send the picture as it is, uncut (a GIF keeps moving).
    Original,
    Done,
    /// A picture cut, by its number.
    Saved(u32, Option<PathBuf>),
    Cancel,
}

impl Crop {
    /// Opens on `path` for `kind`, framed as `kept` says or whole, and
    /// starts reading it.
    pub fn open(
        kind: ProfilePicture,
        target: String,
        path: PathBuf,
        kept: Option<&Framing>,
        most: f32,
        remember: bool,
    ) -> (Self, Task<Event>) {
        let round = next_round();
        let same = kept.filter(|kept| std::path::Path::new(&kept.path) == path);
        let crop = Self {
            kind,
            target,
            path: path.clone(),
            source: None,
            zoom: same.map_or(1.0, |kept| kept.zoom.clamp(1.0, most)),
            most,
            center: same.map_or((0.5, 0.5), |kept| kept.center),
            pointer: Point::ORIGIN,
            drag: None,
            shown: None,
            failed: false,
            saving: false,
            remember,
            round,
        };
        (crop, load(path, round))
    }

    fn aspect(&self) -> f32 {
        match self.kind {
            ProfilePicture::Avatar => 1.0,
            ProfilePicture::Banner => BANNER,
        }
    }

    /// The framing's size on screen.
    fn frame(&self) -> (f32, f32) {
        match self.kind {
            ProfilePicture::Avatar => (AVATAR_SIDE, AVATAR_SIDE),
            ProfilePicture::Banner => (BANNER_WIDTH, BANNER_WIDTH / BANNER),
        }
    }

    /// Draws again what's kept, from the smaller picture.
    fn redraw(&mut self) {
        let Some(source) = &self.source else {
            return;
        };
        let (x, y, width, height) =
            crop_rect(source.dimensions(), self.aspect(), self.zoom, self.center);
        self.center = rect_center(source.dimensions(), (x, y, width, height));
        let (frame_width, frame_height) = self.frame();
        let cut = image::imageops::crop_imm(&**source, x, y, width, height).to_image();
        let fitted = image::imageops::resize(
            &cut,
            frame_width as u32,
            frame_height as u32,
            image::imageops::FilterType::Triangle,
        );
        let (width, height) = fitted.dimensions();
        let mut pixels = fitted.into_raw();
        crate::paint::to_native(&mut pixels);
        self.shown = Some(Handle::from_rgba(width, height, pixels));
    }

    fn zoom_to(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(1.0, self.most);
        self.redraw();
    }
}

/// The picture at `path`, upright, whatever its name says it is; its kind of
/// pixels stays, as a photo goes on as a JPEG and one with alpha as a PNG.
fn open(path: &std::path::Path) -> Option<image::DynamicImage> {
    let data = std::fs::read(path).ok()?;
    backcord_core::still::upright(&data, image::Limits::default()).ok()
}

/// Reads the picture at `path` for the framing, in the background.
fn load(path: PathBuf, round: u32) -> Task<Event> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let picture = open(&path)?;
                let full = (picture.width(), picture.height());
                if full.0 == 0 || full.1 == 0 {
                    return None;
                }
                let small = if full.0.max(full.1) > PREVIEW_SOURCE {
                    picture.thumbnail(PREVIEW_SOURCE, PREVIEW_SOURCE)
                } else {
                    picture
                };
                Some(Arc::new(small.into_rgba8()))
            })
            .await
            .ok()
            .flatten()
        },
        move |source| Event::Loaded(round, source),
    )
}

/// The part of a `width` by `height` picture kept at `aspect` (width over
/// height), `zoom` times in from the largest that fits, about `center`
/// (shares of the width and height), moved to stay within it: its left,
/// top, width and height.
pub fn crop_rect(
    (width, height): (u32, u32),
    aspect: f32,
    zoom: f32,
    center: (f32, f32),
) -> (u32, u32, u32, u32) {
    let (w, h) = (width as f32, height as f32);
    let (mut cut_w, mut cut_h) = if w / h > aspect {
        (h * aspect, h)
    } else {
        (w, w / aspect)
    };
    let zoom = zoom.max(1.0);
    cut_w = (cut_w / zoom).max(1.0);
    cut_h = (cut_h / zoom).max(1.0);
    let left = (center.0 * w - cut_w / 2.0).clamp(0.0, w - cut_w);
    let top = (center.1 * h - cut_h / 2.0).clamp(0.0, h - cut_h);
    let (cut_w, cut_h) = (cut_w.round() as u32, cut_h.round() as u32);
    let left = (left.round() as u32).min(width.saturating_sub(cut_w));
    let top = (top.round() as u32).min(height.saturating_sub(cut_h));
    (left, top, cut_w.max(1), cut_h.max(1))
}

/// The middle of a kept part, as shares of the picture.
fn rect_center((width, height): (u32, u32), (x, y, w, h): (u32, u32, u32, u32)) -> (f32, f32) {
    (
        (x as f32 + w as f32 / 2.0) / width as f32,
        (y as f32 + h as f32 / 2.0) / height as f32,
    )
}

/// Cuts the whole picture at `path` as framed and writes it as a PNG in the
/// temporary folder, at most [`AVATAR_OUT`] or [`BANNER_OUT`] wide.
fn cut(
    path: &std::path::Path,
    kind: ProfilePicture,
    zoom: f32,
    center: (f32, f32),
) -> Option<PathBuf> {
    let picture = open(path)?;
    let (aspect, most) = match kind {
        ProfilePicture::Avatar => (1.0, AVATAR_OUT),
        ProfilePicture::Banner => (BANNER, BANNER_OUT),
    };
    let (x, y, width, height) =
        crop_rect((picture.width(), picture.height()), aspect, zoom, center);
    let mut kept = picture.crop_imm(x, y, width, height);
    if kept.width() > most {
        let tall = (most as f32 / aspect).round() as u32;
        kept = kept.resize_exact(most, tall.max(1), image::imageops::FilterType::Lanczos3);
    }
    let name = match kind {
        ProfilePicture::Avatar => "avatar",
        ProfilePicture::Banner => "banner",
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let file = std::env::temp_dir().join(format!("backcord-{name}-{stamp}.png"));
    kept.save_with_format(&file, image::ImageFormat::Png).ok()?;
    Some(file)
}

/// What's done in the framing; it closes as the picture goes on, or when
/// cancelled.
pub fn update(slot: &mut Option<Crop>, event: Event, cx: &mut Cx<'_>) -> Task<Event> {
    let Some(crop) = slot.as_mut() else {
        return Task::none();
    };
    match event {
        Event::Loaded(round, _) | Event::Saved(round, _) | Event::Chosen(round, _)
            if round != crop.round => {}
        Event::Loaded(_, Some(source)) => {
            crop.source = Some(source);
            crop.failed = false;
            crop.redraw();
        }
        Event::Loaded(_, None) => crop.failed = true,
        Event::Zoom(zoom) => crop.zoom_to(zoom),
        Event::Scroll(delta) => {
            let lines = match delta {
                ScrollDelta::Lines { y, .. } => y,
                ScrollDelta::Pixels { y, .. } => y / 40.0,
            };
            crop.zoom_to(crop.zoom * 1.1_f32.powf(lines));
        }
        Event::Pointer(at) => {
            crop.pointer = at;
            if let (Some((from, center)), Some(source)) = (crop.drag, &crop.source) {
                let (x, y, width, height) =
                    crop_rect(source.dimensions(), crop.aspect(), crop.zoom, center);
                let (frame_width, frame_height) = crop.frame();
                let (source_width, source_height) = source.dimensions();
                // The picture follows the pointer.
                let moved_x = (at.x - from.x) / frame_width * width as f32;
                let moved_y = (at.y - from.y) / frame_height * height as f32;
                let middle = rect_center(source.dimensions(), (x, y, width, height));
                crop.center = (
                    middle.0 - moved_x / source_width as f32,
                    middle.1 - moved_y / source_height as f32,
                );
                crop.redraw();
            }
        }
        Event::Press => crop.drag = Some((crop.pointer, crop.center)),
        Event::Release => crop.drag = None,
        Event::Another => {
            let title = match crop.kind {
                ProfilePicture::Avatar => tr("Change Avatar"),
                ProfilePicture::Banner => tr("Change Banner"),
            };
            let round = crop.round;
            return Task::perform(
                async move {
                    rfd::AsyncFileDialog::new()
                        .set_title(title)
                        .add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "gif", "webp"])
                        .pick_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                move |path| Event::Chosen(round, path),
            );
        }
        Event::Chosen(_, Some(path)) => {
            crop.path.clone_from(&path);
            crop.zoom = 1.0;
            crop.center = (0.5, 0.5);
            crop.source = None;
            crop.shown = None;
            // The last picture's failure isn't this one's, nor its cut.
            crop.failed = false;
            crop.saving = false;
            crop.round = next_round();
            return load(path, crop.round);
        }
        Event::Chosen(_, None) => {}
        Event::Original => {
            let (kind, path) = (crop.kind, crop.path.clone());
            *slot = None;
            cx.dispatch(backcord_core::application::Action::PickProfilePicture { kind, path });
        }
        Event::Done if crop.source.is_some() && !crop.saving => {
            crop.saving = true;
            if crop.remember {
                let framing = Framing {
                    path: crop.path.to_string_lossy().into_owned(),
                    zoom: crop.zoom,
                    center: crop.center,
                };
                let kept = &mut cx.layout.prefs.image_framings;
                kept.insert(crop.target.clone(), framing);
                let kept = kept.clone();
                cx.keep("image_framings", kept);
            }
            let (path, kind, zoom, center) = (crop.path.clone(), crop.kind, crop.zoom, crop.center);
            let round = crop.round;
            return Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || cut(&path, kind, zoom, center))
                        .await
                        .ok()
                        .flatten()
                },
                move |made| Event::Saved(round, made),
            );
        }
        Event::Done => {}
        Event::Saved(_, Some(path)) => {
            let kind = crop.kind;
            *slot = None;
            cx.dispatch(backcord_core::application::Action::PickProfilePicture { kind, path });
        }
        Event::Saved(_, None) => {
            crop.saving = false;
            crop.failed = true;
        }
        Event::Cancel => *slot = None,
    }
    Task::none()
}

/// The framing's window: the part kept, to drag; the zoom; Another
/// Picture, Use Original and Apply.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>, crop: &'a Crop) -> Element<'a, Event> {
    let theme = ctx.look.theme;
    let (frame_width, frame_height) = crop.frame();
    let ground = theme.sunken;
    let radius = match crop.kind {
        ProfilePicture::Avatar => frame_width / 2.0,
        ProfilePicture::Banner => 8.0,
    };
    let picture: Element<'a, Event> = match &crop.shown {
        Some(shown) => iced::widget::image(shown.clone())
            .width(frame_width)
            .height(frame_height)
            .border_radius(radius)
            .into(),
        None => text(if crop.failed {
            tr("BACKCORD couldn't read that picture.")
        } else {
            tr("Loading…")
        })
        .color(theme.muted)
        .into(),
    };
    let framed = mouse_area(
        container(picture)
            .center_x(frame_width)
            .center_y(frame_height)
            .style(move |_| crate::style::rounded(ground, radius)),
    )
    .on_move(Event::Pointer)
    .on_press(Event::Press)
    .on_release(Event::Release)
    .on_scroll(Event::Scroll)
    .interaction(iced::mouse::Interaction::Grab);
    // The arrows zoom by a tenth.
    let (less, more) = zoom_steps(crop.zoom, crop.most);
    let zoom_keys = press(
        format!("{}, {:.1}×", tr("Zoom"), crop.zoom),
        Role::Slider,
        theme.accent,
        None,
    )
    .choices(less.map(Event::Zoom), more.map(Event::Zoom))
    .round(4.0, 2.0);
    let zoom = row![
        text(tr("Zoom")).size(14).color(theme.secondary),
        zoom_keys.wrap(slider(1.0..=crop.most, crop.zoom, Event::Zoom).step(0.01_f32)),
        text(format!("{:.1}×", crop.zoom))
            .size(14)
            .color(theme.muted),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let mut buttons = row![
        controls::action(
            theme,
            tr("Another Picture"),
            controls::Kind::Ghost,
            Some(Event::Another)
        ),
        controls::action(
            theme,
            tr("Use Original"),
            controls::Kind::Ghost,
            Some(Event::Original)
        ),
        iced::widget::Space::new().width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    buttons = buttons.push(controls::action(
        theme,
        tr("Apply"),
        controls::Kind::Primary,
        (crop.source.is_some() && !crop.saving).then_some(Event::Done),
    ));
    let title = match crop.kind {
        ProfilePicture::Avatar => tr("Edit Avatar"),
        ProfilePicture::Banner => tr("Edit Banner"),
    };
    let mut body = column![
        ctx.look.dialog_head(title, Event::Cancel),
        container(framed).width(Length::Fill).align_x(Alignment::Center),
        zoom,
        text(tr("Drag the picture to move it; the wheel or the slider zooms. A GIF stops moving once cut: Use Original keeps it whole.")).size(13).color(theme.muted),
    ]
    .spacing(16);
    if crop.failed && crop.source.is_some() {
        body = body.push(crate::form::error(
            theme,
            tr("BACKCORD couldn't make the picture."),
        ));
    }
    body = body.push(buttons);
    crate::dialog::dialog(theme, body.into(), BANNER_WIDTH + 48.0, Event::Cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_zoom_by_a_tenth_up_to_the_ends() {
        assert_eq!(zoom_steps(1.0, 4.0), (None, Some(1.1)));
        assert_eq!(zoom_steps(1.05, 4.0).0, Some(1.0));
        assert_eq!(zoom_steps(3.95, 4.0).1, Some(4.0));
        assert_eq!(zoom_steps(4.0, 4.0).1, None);
    }

    #[test]
    fn the_part_kept_has_the_shape_and_stays_in_the_picture() {
        // A wide picture, square: its height, in the middle.
        assert_eq!(
            crop_rect((400, 200), 1.0, 1.0, (0.5, 0.5)),
            (100, 0, 200, 200)
        );
        // Zoomed twice, half as big, about the middle asked.
        assert_eq!(
            crop_rect((400, 200), 1.0, 2.0, (0.5, 0.5)),
            (150, 50, 100, 100)
        );
        // Moved past the edge: held at it.
        assert_eq!(
            crop_rect((400, 200), 1.0, 2.0, (0.0, 1.0)),
            (0, 100, 100, 100)
        );
        // A banner's shape from a square picture: its width.
        let (_, top, width, height) = crop_rect((680, 680), BANNER, 1.0, (0.5, 0.5));
        assert_eq!((width, height), (680, 240));
        assert_eq!(top, 220);
        // Far in, still a pixel at least.
        let (_, _, width, height) = crop_rect((10, 10), 1.0, 100.0, (0.5, 0.5));
        assert_eq!((width, height), (1, 1));
    }

    #[test]
    fn framings_are_remembered_by_kind_and_profile() {
        assert_eq!(target(ProfilePicture::Avatar, None), "avatar");
        assert_eq!(target(ProfilePicture::Banner, Some("10")), "banner:10");
    }

    #[test]
    fn a_framing_reopens_only_on_its_own_picture() {
        let kept = Framing {
            path: "/a.png".into(),
            zoom: 50.0,
            center: (0.2, 0.3),
        };
        let (same, _) = Crop::open(
            ProfilePicture::Avatar,
            "avatar".into(),
            "/a.png".into(),
            Some(&kept),
            ZOOM,
            true,
        );
        assert_eq!(
            (same.zoom, same.center),
            (ZOOM, (0.2, 0.3)),
            "within the zoom allowed"
        );
        let (other, _) = Crop::open(
            ProfilePicture::Avatar,
            "avatar".into(),
            "/b.png".into(),
            Some(&kept),
            UNLOCKED_ZOOM,
            true,
        );
        assert_eq!((other.zoom, other.center), (1.0, (0.5, 0.5)));
    }

    /// A photo the phone wrote on its side, under a name of another kind.
    #[test]
    fn a_phone_photo_is_cut_upright() {
        let sideways = image::RgbImage::from_fn(64, 32, |x, _| {
            image::Rgb(if x < 32 { [250, 10, 10] } else { [10, 10, 250] })
        });
        let mut photo = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut photo, 100)
            .encode_image(&sideways)
            .unwrap();
        // EXIF that only says to turn it a quarter clockwise.
        let mut exif = vec![0xFF, 0xE1, 0, 34];
        exif.extend(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
        exif.extend([0, 6, 0, 0, 0, 0, 0, 0]);
        photo.splice(2..2, exif);
        let dir = std::env::temp_dir().join(format!("backcord-crop-photo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("photo.webp");
        std::fs::write(&source, photo).unwrap();
        let made = cut(&source, ProfilePicture::Banner, 1.0, (0.5, 0.5)).expect("cut");
        let picture = image::open(&made).unwrap();
        assert!(!picture.color().has_alpha(), "a photo stays one");
        let picture = picture.into_rgb8();
        assert_eq!(picture.width(), 32, "as wide as it stands");
        let top = picture.get_pixel(16, 0);
        let bottom = picture.get_pixel(16, picture.height() - 1);
        assert!(top[0] > 200 && top[2] < 60, "{top:?}");
        assert!(bottom[2] > 200 && bottom[0] < 60, "{bottom:?}");
        let _ = std::fs::remove_file(made);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_cut_picture_has_the_shape_asked() {
        let dir = std::env::temp_dir().join(format!("backcord-crop-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("wide.png");
        image::RgbaImage::new(300, 100).save(&source).unwrap();
        let made = cut(&source, ProfilePicture::Avatar, 2.0, (0.5, 0.5)).expect("cut");
        let picture = image::open(&made).unwrap();
        assert_eq!((picture.width(), picture.height()), (50, 50));
        let _ = std::fs::remove_file(made);
        let _ = std::fs::remove_dir_all(dir);
    }
}
