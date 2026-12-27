//! Themes' Share: the chosen theme as a code to paste in a chat, or as a
//! picture with its name, its colours and the code as a QR code; and the way
//! back, Paste a theme and Import on such a picture, which open the theme in
//! the editor: the window shows it, Save keeps it, Cancel doesn't. The code
//! is `backcord_core::theme::share`'s. See "Share a theme" in
//! docs/themes.md.

use std::{path::Path, sync::Arc};

use ab_glyph::FontRef;
use backcord_core::theme::{
    Colour, Custom, Theme,
    share::{self, Shared, Unread},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Task,
    widget::{column, row},
};
use image::{Rgba, RgbaImage};

use super::{
    Event as SettingsEvent, Page, Settings, ThemeEvent,
    appearance::{Editor, Origin, chosen_custom, file_stem},
    from_picture::{copied, small_file},
};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    form,
    pictures::Icon,
};

const CODE_COPIED: &str = "Theme code copied: paste it in any chat.";
const PICTURE_COPIED: &str = "Theme picture copied: paste it in any chat.";
const UNDRAWN: &str = "The theme's picture couldn't be made.";
const NOTHING: &str = "There's no shared theme there: copy its code or its picture first.";
const NEWER: &str = "That theme comes from a newer BACKCORD: update this one to use it.";
const BROKEN: &str = "That theme's code is cut short or was changed.";

/// The picture's margins, its words' column and a module of its QR code, in
/// pixels: one shown at half its size still reads.
const PAD: u32 = 32;
const WORDS: u32 = 300;
const MODULE: u32 = 6;
/// The blank margin scanners need, in modules.
const QUIET: u32 = 4;
const NAME: f32 = 34.0;
const SMALL: f32 = 18.0;
/// The colours the picture shows, by their names: four across.
const SWATCHES: [&str; 12] = [
    "rail",
    "sidebar",
    "chat",
    "raised",
    "field",
    "hover",
    "text",
    "secondary",
    "accent",
    "link",
    "live",
    "danger",
];
const SWATCH: u32 = 63;
const SWATCH_GAP: u32 = 16;

#[derive(Clone, Debug)]
pub enum Event {
    CopyCode,
    CopyPicture,
    SavePicture,
    /// What came of one of them, in English.
    Done(&'static str),
    Paste,
    /// The theme the ask of this number brought, or why there's none.
    Brought(u64, Result<Arc<Shared>, &'static str>),
}

pub(super) fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Theme(ThemeEvent::Share(event)))
}

/// The theme whose code is in `text`.
fn in_text(text: &str) -> Result<Arc<Shared>, &'static str> {
    share::read(text).map(Arc::new).map_err(|why| match why {
        Unread::Nothing => NOTHING,
        Unread::Newer => NEWER,
        Unread::Broken => BROKEN,
    })
}

/// The theme in a file: a shared theme's picture, or a text with its code.
/// Reads and decodes, which blocks.
pub(crate) fn in_file(file: &Path) -> Result<Arc<Shared>, &'static str> {
    let bytes = small_file(file).ok_or(NOTHING)?;
    if let Ok(text) = std::str::from_utf8(&bytes) {
        return in_text(text);
    }
    let limits = backcord_core::decode_limits::sent();
    let picture = backcord_core::theme::from_picture::open(&bytes, limits).ok_or(NOTHING)?;
    // As large as it reads best: a photo of a screen has more pixels than
    // the code needs, and its noise with them.
    let found = [2400, 1200].into_iter().find_map(|side| {
        let picture = if picture.width().max(picture.height()) > side {
            picture.thumbnail(side, side).into_luma8()
        } else {
            picture.to_luma8()
        };
        crate::look_more::qr_content(&picture, share::holds)
    });
    in_text(&found.ok_or(NOTHING)?)
}

/// The picture of `custom`, whose code is `code`, as a PNG.
pub(crate) fn card(custom: &Custom, code: &str) -> Option<Vec<u8>> {
    use qrcode::{EcLevel, QrCode};
    let theme = &custom.theme;
    let ink = |colour: Colour| [colour.red(), colour.green(), colour.blue()];
    let solid = |colour: Colour| {
        let [r, g, b] = ink(colour);
        Rgba([r, g, b, 255])
    };
    // The surer level, unless the code is too long for it.
    let qr = [EcLevel::M, EcLevel::L]
        .into_iter()
        .find_map(|level| QrCode::with_error_correction_level(code.as_bytes(), level).ok())?;
    let (modules, width) = (qr.to_colors(), qr.width() as u32);
    let square = (width + 2 * QUIET) * MODULE;
    let font = FontRef::try_from_slice(backcord_iced_kit::fonts::dm_sans()).ok()?;
    let mut name = crate::quote::wrap(&font, NAME, &custom.name, WORDS as f32);
    name.truncate(3);
    let about =
        tr("A BACKCORD theme. To use it, copy this picture and press Paste a theme in Themes.");
    let about = crate::quote::wrap(&font, SMALL, about, WORDS as f32);
    // The words, then the swatches under them, down to the code's end.
    let step = SWATCH + SWATCH_GAP;
    let words = name.len() as f32 * NAME * 1.25 + about.len() as f32 * SMALL * 1.35;
    let top = PAD + words as u32 + SWATCH_GAP;
    let tall = (PAD + square).max(top + step * SWATCHES.len() as u32 / 4) + PAD;
    let wide = PAD * 3 + WORDS + square;
    let mut canvas = RgbaImage::from_pixel(wide, tall, solid(theme.chat));
    let mut y = PAD as f32 + NAME;
    for line in &name {
        let ink = ink(theme.text);
        crate::quote::draw_text(&mut canvas, &font, NAME, line, PAD as f32, y, ink);
        y += NAME * 1.25;
    }
    y -= NAME - SMALL;
    for line in &about {
        let ink = ink(theme.secondary);
        crate::quote::draw_text(&mut canvas, &font, SMALL, line, PAD as f32, y, ink);
        y += SMALL * 1.35;
    }
    let edge = solid(theme.outline);
    for (at, name) in SWATCHES.iter().enumerate() {
        let index = Theme::NAMES.iter().position(|known| known == name)?;
        let colour = solid(theme.colour(index)?);
        let (across, down) = (at as u32 % 4, at as u32 / 4);
        let (x, y) = (PAD + across * step, top + down * step);
        fill(&mut canvas, (x, y, SWATCH), edge);
        fill(&mut canvas, (x + 1, y + 1, SWATCH - 2), colour);
    }
    let left = PAD * 2 + WORDS;
    fill(&mut canvas, (left, PAD, square), Rgba([255; 4]));
    for (at, module) in modules.iter().enumerate() {
        if *module == qrcode::Color::Dark {
            let (x, y) = (at as u32 % width + QUIET, at as u32 / width + QUIET);
            let place = (left + x * MODULE, PAD + y * MODULE, MODULE);
            fill(&mut canvas, place, Rgba([0, 0, 0, 255]));
        }
    }
    let mut png = Vec::new();
    canvas
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// Fills the square at (x, y), so many pixels across, with `colour`: what's
/// inside `canvas` of it.
fn fill(canvas: &mut RgbaImage, (x, y, side): (u32, u32, u32), colour: Rgba<u8>) {
    for y in y..(y + side).min(canvas.height()) {
        for x in x..(x + side).min(canvas.width()) {
            canvas.put_pixel(x, y, colour);
        }
    }
}

/// The chosen theme and its code.
fn chosen(cx: &Cx<'_>) -> (Custom, String) {
    let custom = chosen_custom(cx);
    let code = share::code(&custom, &crate::backdrop::look_export(&cx.layout.prefs));
    (custom, code)
}

impl Settings {
    pub(super) fn share_event(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::CopyCode => {
                self.theme_note = Some(tr(CODE_COPIED).to_owned());
                return iced::clipboard::write(chosen(cx).1);
            }
            Event::CopyPicture => {
                let (custom, code) = chosen(cx);
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let png = card(&custom, &code)?;
                            crate::desktop::desktop().copy_picture(png);
                            Some(PICTURE_COPIED)
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    |done| message(Event::Done(done.unwrap_or(UNDRAWN))),
                );
            }
            Event::SavePicture => {
                let (custom, code) = chosen(cx);
                return save(custom, code);
            }
            Event::Done(note) => self.theme_note = Some(tr(note).to_owned()),
            Event::Paste => {
                let ask = self.new_ask();
                return Task::perform(
                    async {
                        let file = copied().await?;
                        let read = tokio::task::spawn_blocking(move || in_file(&file));
                        Some(read.await.unwrap_or(Err(NOTHING)))
                    },
                    |read| read,
                )
                // Neither a file nor a picture: the text copied.
                .then(move |read| match read {
                    Some(read) => Task::done(message(Event::Brought(ask, read))),
                    None => iced::clipboard::read().map(move |text| {
                        let read = in_text(text.as_deref().unwrap_or_default());
                        message(Event::Brought(ask, read))
                    }),
                });
            }
            // One asked for since, or an editor opened or closed, is newer.
            Event::Brought(ask, _) if ask != self.theme_ask => {}
            Event::Brought(_, Err(why)) => self.theme_note = Some(tr(why).to_owned()),
            Event::Brought(_, Ok(shared)) => {
                let Shared { custom, look } = Arc::unwrap_or_clone(shared);
                let name = if custom.name.is_empty() {
                    tr("Imported theme").to_owned()
                } else {
                    custom.name
                };
                // The window wears it at once: whoever made it, its Cancel
                // is to be seen.
                let mut theme = custom.theme;
                super::theme_reads::make_usable(&mut theme);
                let mut editor = Editor::new(None, custom.base, theme, name);
                editor.origin = Some(Origin::Shared(look));
                self.theme_note = None;
                self.open_editor(editor, cx);
            }
        }
        Task::none()
    }
}

/// Saves the theme's picture where they say.
fn save(custom: Custom, code: String) -> Task<Message> {
    Task::perform(
        async move {
            let file = crate::file_dialog::new()
                .set_title(tr("Save the theme's picture"))
                .set_file_name(format!("{}.png", file_stem(&custom.name)))
                .add_filter("PNG", &["png"])
                .save_file()
                .await?;
            let path = file.path().to_owned();
            let shown = path.display().to_string();
            let written = tokio::task::spawn_blocking(move || {
                let png = card(&custom, &code)?;
                crate::small_tools::write_whole(&path, png).ok()
            })
            .await
            .ok()
            .flatten();
            Some(match written {
                Some(()) => format!("{} {shown}", tr("Theme's picture saved to")),
                None => tr(UNDRAWN).to_owned(),
            })
        },
        |note| Message::Settings(SettingsEvent::Theme(ThemeEvent::Exported(note))),
    )
}

impl<'a> Page<'a> {
    /// The ways to share, under Themes' buttons once Share is pressed.
    pub(super) fn share_ways(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let way = |label: &'static str, icon: Icon, event: Event| -> Element<'a, Message> {
            action(theme, tr(label), Kind::Plain, Some(message(event)))
                .small()
                .icon(look.icon(icon, 16, crate::theme::rgb(theme.text)))
                .into()
        };
        column![
            form::note(
                theme,
                tr(
                    "The theme you chose, as a code or a picture that anyone with BACKCORD can paste. Your background and icon pictures aren't in it: Export's file has them."
                )
            ),
            row([
                way("Copy code", Icon::Copy, Event::CopyCode),
                way("Copy picture", Icon::Image, Event::CopyPicture),
                way("Save picture", Icon::Download, Event::SavePicture),
            ])
            .spacing(8)
            .wrap(),
        ]
        .spacing(8)
        .into()
    }

    /// The editor's note on a theme someone shared.
    pub(super) fn shared_note(self) -> Element<'a, Message> {
        form::note(
            self.cx.look.theme,
            tr(
                "Someone shared this theme. Save keeps it and sets its neon, roundness and transparency; Cancel leaves everything as it was.",
            ),
        )
    }
}
