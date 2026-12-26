//! View Icons: an avatar, a banner or a server's icon shown large over the
//! window, at the format and size Extra Features chose, fitted beside the
//! bars as a message's picture is. Escape, Close or a click outside closes
//! it.

use std::path::PathBuf;

use backcord_core::application::Action;
use iced::{
    Alignment, Color, Element, Length, Padding, Rectangle, Size, Task,
    widget::{container, text},
};

use crate::{
    app::{App, Message},
    ctx::Ctx,
    pictures::Icon,
    viewer::{GROUND, Viewer},
    widgets::Pic,
};

/// Room kept beside and above and below the picture, with the bars.
const SIDES: f32 = 160.0;
const ENDS: f32 = 128.0;
/// The note's ink, on its pill.
const NOTE_INK: Color = Color::from_rgba(1.0, 1.0, 1.0, 0xd9 as f32 / 255.0);

/// The formats a still picture can be asked in, as Extra Features lists
/// them; a moving one is always an animated WebP, the format Discord keeps
/// them in: small and served at once, where a GIF is made on the fly.
pub const FORMATS: [&str; 3] = ["png", "webp", "jpg"];
/// The sizes Discord's CDN gives, as Extra Features lists them.
pub const SIZES: [u32; 4] = [128, 256, 512, 1024];
/// [`SIZES`] as Extra Features' choice writes them.
pub const SIZE_NAMES: [&str; 4] = ["128", "256", "512", "1024"];
/// 1024, the largest.
pub const DEFAULT_SIZE: usize = 3;

/// The picture shown: its address as asked for, what it is, and the
/// smaller ones the app already holds of it, shown at once until it comes.
pub struct Shown {
    pub url: String,
    pub title: String,
    pub fallback: Vec<String>,
    /// How far the wheel zoomed it in, from 1 (as it opens) to [`MOST_ZOOM`].
    pub zoom: f32,
    /// The media wall's picture it is, if it opened from there.
    pub wall: Option<OnWall>,
}

/// A picture of the media wall's (`media_wall.rs`): it opens at its own
/// size, steps to the ones beside it, and jumps to its message.
pub struct OnWall {
    /// Its place in the wall.
    pub index: usize,
    /// The picture's own size, when its sender's client said it.
    pub natural: Option<(u32, u32)>,
    /// The file's own address, which Download and Open Original go to.
    pub original: Option<String>,
    /// Who sent it and when, under its name.
    pub from: String,
}

impl Shown {
    /// The address of the picture at its full size, for the browser.
    fn original(&self) -> String {
        match &self.wall {
            Some(OnWall {
                original: Some(original),
                ..
            }) => original.clone(),
            // Signed, so its address stays as it is.
            Some(_) => self
                .url
                .strip_suffix(backcord_core::chat::VIEW_PICTURE)
                .unwrap_or(&self.url)
                .to_owned(),
            None => original_url(&self.url),
        }
    }
}

/// The size every picture opens at, whatever its own, so it opens the same
/// each time: an avatar or icon this far across, a banner this wide.
const OPENS_AT: f32 = 512.0;
const BANNER_OPENS_AT: f32 = 960.0;
/// How far the wheel zooms in, and each step of it.
const MOST_ZOOM: f32 = 4.0;
const ZOOM_STEP: f32 = 1.25;

/// What the app may already hold of the picture at `url`: a moving banner's
/// or avatar's moving version, then the address itself.
fn fallbacks(url: &str) -> Vec<String> {
    let mut held: Vec<String> = backcord_core::chat::moving_banner(url)
        .into_iter()
        .collect();
    held.push(url.to_owned());
    held
}

/// The large address for each of these pictures, at the chosen format and
/// size, as the viewer asks for them.
pub fn large_urls<'a>(
    urls: impl IntoIterator<Item = &'a str>,
    prefs: &crate::layout::Prefs,
) -> Vec<String> {
    urls.into_iter()
        .map(|url| {
            full_url(
                url,
                prefs.icon_format.unwrap_or(0),
                prefs.icon_size.unwrap_or(DEFAULT_SIZE),
            )
        })
        .collect()
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A picture to show, by the address the app has for it, and what it is.
    Open {
        url: String,
        title: String,
    },
    Close,
    /// The wheel turned on it: steps in, or out below zero.
    Zoom(f32),
    /// A right click on it: its menu, to save it or open its original.
    Menu,
    /// Save it: where, asked with the system's dialog.
    Download,
    /// Where Save's dialog said to put the picture at this address: the one
    /// shown as it was asked, whatever is shown by now.
    Saved(String, PathBuf),
}

/// The file's name `url` suggests, as `abc.gif`.
fn file_name(url: &str) -> String {
    let url = url.split_once('#').map_or(url, |(url, _)| url);
    let base = url.split_once('?').map_or(url, |(base, _)| base);
    base.rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("picture.png")
        .to_owned()
}

/// A picture on Discord's CDN, other than one of its default avatars: its
/// address without the extension, and whether it moves.
fn on_discord_cdn(url: &str) -> Option<(&str, bool)> {
    let base = url.split_once('?').map_or(url, |(base, _)| base);
    let discord = base.contains("cdn.discordapp.com") || base.contains("media.discordapp.net");
    if !discord || base.contains("/embed/avatars/") {
        return None;
    }
    let (stem, extension) = base
        .rsplit_once('.')
        .filter(|(_, extension)| !extension.contains('/'))
        .unwrap_or((base, ""));
    let file = stem.rsplit('/').next().unwrap_or_default();
    Some((stem, file.starts_with("a_") || extension == "gif"))
}

/// `url` at the chosen format and size, for a picture on Discord's CDN; any
/// other, or one of Discord's default avatars, as it is.
pub fn full_url(url: &str, format: usize, size: usize) -> String {
    let view = backcord_core::chat::VIEW_PICTURE;
    let Some((stem, moving)) = on_discord_cdn(url) else {
        return format!("{url}{view}");
    };
    let size = SIZES[size.min(SIZES.len() - 1)];
    if moving {
        // Kept frame by frame: at most 1024, the largest of `SIZES`, which
        // is plenty and stays light.
        return format!("{stem}.webp?size={size}&animated=true{view}");
    }
    let format = FORMATS[format.min(FORMATS.len() - 1)];
    format!("{stem}.{format}?size={size}{view}")
}

/// The picture at `url` (as the viewer asked for it) at its full size, for
/// the browser: on Discord's CDN the largest it gives, a moving one as a
/// GIF; any other as it is.
pub fn original_url(url: &str) -> String {
    let url = url
        .strip_suffix(backcord_core::chat::VIEW_PICTURE)
        .unwrap_or(url);
    let Some((stem, moving)) = on_discord_cdn(url) else {
        return url.to_owned();
    };
    let extension = if moving { "gif" } else { "png" };
    format!("{stem}.{extension}?size=4096")
}

impl App {
    pub fn icon_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Open { url, title } => {
                let fallback = fallbacks(&url);
                let url = large_urls([url.as_str()], &self.layout.prefs).remove(0);
                self.icon = Some(Shown {
                    url,
                    title,
                    fallback,
                    zoom: 1.0,
                    wall: None,
                });
                self.sync()
            }
            Event::Close => {
                // The wall lets go of the large picture as it closes.
                if self.icon.take().is_some_and(|shown| shown.wall.is_some()) {
                    return self.sync();
                }
                Task::none()
            }
            Event::Zoom(steps) => {
                if let Some(shown) = &mut self.icon {
                    shown.zoom = (shown.zoom * ZOOM_STEP.powf(steps)).clamp(1.0, MOST_ZOOM);
                }
                Task::none()
            }
            Event::Menu => {
                let Some(shown) = &self.icon else {
                    return Task::none();
                };
                use crate::menus::{Menu, MenuAct, MenuRow};
                let rows = vec![
                    MenuRow::new(
                        MenuAct::SaveIcon,
                        backcord_iced_kit::i18n::tr("Download"),
                        Icon::Download,
                    ),
                    MenuRow {
                        key: shown.original(),
                        ..MenuRow::new(
                            MenuAct::OpenTextLink,
                            backcord_iced_kit::i18n::tr("Open Original"),
                            Icon::Link,
                        )
                    },
                ];
                let at = self.pressed.get();
                self.win.menu = Some(Menu::new(iced::Point::new(at.x + 4.0, at.y), rows));
                iced::widget::operation::focus(crate::app::NOBODY)
            }
            Event::Download => {
                let Some(shown) = &self.icon else {
                    return Task::none();
                };
                // A wall's goes by its file's name, from the file itself.
                let (url, name) = match &shown.wall {
                    Some(_) => (shown.original(), shown.title.clone()),
                    None => (shown.url.clone(), file_name(&shown.url)),
                };
                let name = crate::image_viewer::suggested_name(&name);
                Task::perform(
                    async move {
                        crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Save picture"))
                            .set_file_name(name)
                            .save_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    move |path| match path {
                        Some(path) => Message::Icon(Event::Saved(url, path)),
                        None => Message::Nothing,
                    },
                )
            }
            Event::Saved(url, path) => {
                self.client.dispatch(Action::SaveUrl { url, path });
                self.sync()
            }
        }
    }
}

/// The size a picture of `shape` opens at before it's fitted to the
/// window: [`OPENS_AT`] across its longer side, a banner [`BANNER_OPENS_AT`]
/// wide, whatever size it came at, so it opens the same each time.
fn opening_size(shape: Option<(u32, u32)>) -> Size {
    let Some((width, height)) = shape.filter(|(width, height)| *width > 0 && *height > 0) else {
        return Size::new(OPENS_AT, OPENS_AT);
    };
    let wide = width as f32 / height as f32;
    if wide > 1.5 {
        Size::new(BANNER_OPENS_AT, BANNER_OPENS_AT / wide)
    } else if wide >= 1.0 {
        Size::new(OPENS_AT, OPENS_AT / wide)
    } else {
        Size::new(OPENS_AT * wide, OPENS_AT)
    }
}

/// The picture being viewed, over everything.
pub fn view<'a>(shown: &'a Option<Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown.as_ref()?;
    let full = ctx
        .state
        .pictures
        .get(&shown.url)
        .filter(|picture| picture.width > 0 && picture.height > 0);
    // Until it comes, the one the app already holds, at the same size.
    let held = shown.fallback.iter().find_map(|url| {
        ctx.state
            .pictures
            .get(url)
            .filter(|picture| picture.width > 0 && picture.height > 0)
            .map(|picture| (url.as_str(), picture))
    });
    let (shown_url, picture) = match (full, held) {
        (Some(full), _) => (shown.url.as_str(), Some(full)),
        (None, Some((url, picture))) => (url, Some(picture)),
        (None, None) => (shown.url.as_str(), None),
    };
    let room = Size::new(
        (ctx.look.window.width - SIDES).max(1.0),
        (ctx.look.window.height - ENDS).max(1.0),
    );
    // It opens at one size, whatever its own, fitted to the window; the
    // wheel zooms it in, and what's beyond the window is cut off.
    let shape = picture.map(|picture| (picture.width, picture.height));
    let natural = match shown.wall.as_ref().map(|wall| wall.natural.or(shape)) {
        // The wall's at its own size, as in its message.
        Some(Some((width, height))) if width > 0 && height > 0 => {
            Size::new(width as f32, height as f32)
        }
        _ => opening_size(shape),
    };
    let scale = 1f32
        .min(room.width / natural.width)
        .min(room.height / natural.height);
    let fitted = Size::new(
        (natural.width * scale).round().max(1.0),
        (natural.height * scale).round().max(1.0),
    );
    let size = Size::new(
        (fitted.width * shown.zoom).round(),
        (fitted.height * shown.zoom).round(),
    );
    let frame = Size::new(size.width.min(room.width), size.height.min(room.height));
    // A moving one plays, as the profile's banner does.
    let moving = ctx
        .moving(shown_url, size, Rectangle::with_size(size), false)
        .map(crate::animated::Animated::forever);
    let content: Element<'a, Message> = match picture {
        Some(_) if moving.is_some() => moving.map(Element::from).unwrap_or_else(|| text("").into()),
        // One image each view: one made anew had the renderer take the whole
        // picture in again on every redraw and step of the wheel.
        Some(picture) => {
            let still = ctx
                .pictures
                .previews
                .borrow_mut()
                .get(picture, crate::pictures::shared);
            Pic::new(still, size).into()
        }
        _ => container(
            container(
                text(backcord_iced_kit::i18n::tr("Loading the full image..."))
                    .size(14)
                    .color(NOTE_INK),
            )
            .padding(Padding::from([6, 12]))
            .style(|_| crate::style::rounded(Color::from_rgba(0.0, 0.0, 0.0, 0.6), 12)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into(),
    };
    let close = ctx
        .look
        .face_button(
            ctx.look.glyph(Icon::X, 20, Color::WHITE),
            32.0,
            backcord_iced_kit::i18n::tr("Close"),
            Message::Icon(Event::Close),
        )
        .below()
        .into();
    // The wheel zooms it; a right click opens its menu.
    let content = container(content)
        .width(frame.width)
        .height(frame.height)
        .center(Length::Shrink)
        .clip(true);
    let content = crate::widgets::RightPress::new(
        iced::widget::mouse_area(content).on_scroll(|delta| {
            Message::Icon(Event::Zoom(match delta {
                iced::mouse::ScrollDelta::Lines { y, .. } => y,
                iced::mouse::ScrollDelta::Pixels { y, .. } => y / 60.0,
            }))
        }),
        |_| Message::Icon(Event::Menu),
    );
    let viewer = Viewer::new(GROUND, content, frame, Message::Icon(Event::Close));
    let Some(wall) = &shown.wall else {
        return Some(
            viewer
                .title(shown.title.clone(), vec![close])
                .view(ctx.look),
        );
    };
    let jump = ctx
        .look
        .face_button(
            ctx.look.glyph(Icon::Chat, 20, Color::WHITE),
            32.0,
            backcord_iced_kit::i18n::tr("Jump to message"),
            Message::MediaWall(crate::media_wall::Event::Jump(wall.index)),
        )
        .below()
        .into();
    Some(
        viewer
            .title(shown.title.clone(), vec![jump, close])
            .subtitle(wall.from.clone())
            .over(steps(ctx))
            .view(ctx.look),
    )
}

/// The buttons either side that step through the media wall's pictures.
fn steps(ctx: Ctx<'_>) -> Element<'_, Message> {
    let step = |icon: Icon, label: &'static str, by: isize| {
        ctx.look.face_button(
            ctx.look.glyph(icon, 28, Color::WHITE),
            44.0,
            backcord_iced_kit::i18n::tr(label),
            Message::MediaWall(crate::media_wall::Event::Step(by)),
        )
    };
    container(
        iced::widget::row![
            step(Icon::ChevronLeft, "Previous picture", -1),
            iced::widget::Space::new().width(Length::Fill),
            step(Icon::ChevronRight, "Next picture", 1),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding([0, 16])
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_discords_cdn_for_the_chosen_format_and_size() {
        let avatar = "https://cdn.discordapp.com/avatars/1/abc.webp?size=80";
        assert_eq!(
            full_url(avatar, 0, 4),
            "https://cdn.discordapp.com/avatars/1/abc.png?size=1024#view"
        );
        // A moving one stays moving, as an animated WebP, at most 1024.
        assert_eq!(
            full_url(
                "https://cdn.discordapp.com/avatars/1/a_abc.png?size=80",
                1,
                0
            ),
            "https://cdn.discordapp.com/avatars/1/a_abc.webp?size=128&animated=true#view"
        );
        assert_eq!(
            full_url(
                "https://cdn.discordapp.com/banners/1/a_abc.png?size=600",
                0,
                5
            ),
            "https://cdn.discordapp.com/banners/1/a_abc.webp?size=1024&animated=true#view"
        );
        assert_eq!(
            full_url("https://cdn.discordapp.com/icons/2/def", 2, 5),
            "https://cdn.discordapp.com/icons/2/def.jpg?size=1024#view"
        );
        // Default avatars and pictures elsewhere keep their address.
        let default = "https://cdn.discordapp.com/embed/avatars/3.png";
        assert_eq!(full_url(default, 0, 4), format!("{default}#view"));
        assert_eq!(
            file_name(
                "https://cdn.discordapp.com/avatars/1/a_abc.webp?size=1024&animated=true#view"
            ),
            "a_abc.webp"
        );
    }
}

#[cfg(test)]
mod sizing_tests {
    use iced::Size;

    use super::{opening_size, original_url};

    #[test]
    fn a_picture_opens_at_one_size_whatever_size_it_came_at() {
        let avatar = Size::new(512.0, 512.0);
        assert_eq!(opening_size(Some((128, 128))), avatar, "the small one held");
        assert_eq!(opening_size(Some((1024, 1024))), avatar, "the large one");
        assert_eq!(opening_size(Some((480, 480))), avatar, "smaller than asked");
        assert_eq!(
            opening_size(Some((600, 240))),
            Size::new(960.0, 384.0),
            "a banner"
        );
    }

    #[test]
    fn the_original_opens_at_discords_largest() {
        assert_eq!(
            original_url("https://cdn.discordapp.com/avatars/1/abc.webp?size=1024#view"),
            "https://cdn.discordapp.com/avatars/1/abc.png?size=4096"
        );
        assert_eq!(
            original_url(
                "https://cdn.discordapp.com/avatars/1/a_abc.webp?size=1024&animated=true#view"
            ),
            "https://cdn.discordapp.com/avatars/1/a_abc.gif?size=4096"
        );
    }
}
