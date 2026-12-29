//! Themes' Themes in a folder: every theme file of a folder as a small
//! window in its own colours. A click has the whole window wear one without
//! keeping it; another click on it keeps it, as Import does. The files are
//! read off the window's thread, and only the colours are held: the rest of
//! a theme's look is read again as it's kept. See docs/themes.md.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use backcord_core::theme::{self as palette, Custom};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Alignment, Border, Element, Length, Task,
    widget::{button, column, container, row, text},
};

use super::{
    Event as SettingsEvent, Page, Settings, ThemeEvent,
    appearance::{ThemeFile, preview},
    theme_reads,
};
use crate::{
    app::Message,
    controls::{Kind, action, lights},
    ctx::{Cx, Pref as Shown, Request},
    fonts::{BOLD, MEDIUM},
    form,
    pictures::Icon,
};

/// The most files looked at in a folder, the most themes shown of it, and
/// the largest file read: with its pictures in it a theme may weigh some
/// MiB, and they're read one at a time.
const FILES: usize = 400;
const THEMES: usize = 200;
const LARGEST: u64 = 32 << 20;
/// How many tiles show before Show more.
const LISTED: usize = 24;
/// A tile: at least this wide, this far apart, and this tall: 8 px in, its
/// 78 px window, 6 px, its name, what a click does, 8 px in.
const TILE: f32 = 150.0;
const GAP: f32 = 12.0;
const TILE_HEIGHT: f32 = 8.0 + 78.0 + 6.0 + 20.0 + 16.0 + 8.0;

#[derive(Clone, Debug)]
pub enum Event {
    /// The folder's dialog.
    Choose,
    /// What the ask of this number found; none when it was cancelled.
    Found(u64, Option<Arc<Folder>>),
    /// A theme's tile clicked, by its place: tried, or kept once tried.
    Press(usize),
    /// The one kept, read again whole by the ask of this number.
    Kept(u64, Arc<ThemeFile>),
    /// The window's own theme again.
    Stop,
    ShowAll,
}

/// A folder's themes.
#[derive(Debug, Default)]
pub struct Folder {
    name: String,
    themes: Vec<Found>,
    /// Theme files left out: too many, or too large.
    left_out: usize,
}

#[derive(Debug)]
struct Found {
    file: PathBuf,
    /// Its place among the file's own, which may hold several.
    at: usize,
    /// As it's tried and kept: its texts can be made out.
    custom: Custom,
}

/// What Settings hold of it while they're open.
#[derive(Default)]
pub struct State {
    folder: Option<Arc<Folder>>,
    trying: Option<usize>,
    all: bool,
}

impl State {
    #[cfg(test)]
    pub fn trying(&self) -> Option<usize> {
        self.trying
    }
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Theme(ThemeEvent::Folder(event)))
}

/// The themes of the `.json` files right in `folder`, by their files' names.
/// Reads them all, which blocks.
pub(crate) fn read(folder: &Path) -> Folder {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort_by_key(|path| path.to_string_lossy().to_lowercase());
    let mut found = Folder {
        name: folder.file_name().map_or_else(
            || folder.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
        left_out: files.len().saturating_sub(FILES),
        ..Folder::default()
    };
    for file in files.into_iter().take(FILES) {
        let size = std::fs::metadata(&file).map_or(0, |meta| meta.len());
        if size > LARGEST || found.themes.len() >= THEMES {
            found.left_out += 1;
            continue;
        }
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let themes = palette::import(&String::from_utf8_lossy(&bytes), &name);
        let room = THEMES - found.themes.len();
        for (at, mut custom) in themes.into_iter().enumerate().take(room) {
            // The window wears it at a click: the way back is to be seen.
            theme_reads::make_usable(&mut custom.theme);
            custom.name = super::appearance::plain_name(&custom.name);
            found.themes.push(Found {
                file: file.clone(),
                at,
                custom,
            });
        }
    }
    found
}

/// The theme `custom` with the look its file has beside it, if the file is
/// still there. Reads it, which blocks.
fn whole(file: &Path, at: usize, custom: Custom) -> ThemeFile {
    let look = std::fs::metadata(file)
        .is_ok_and(|meta| meta.len() <= LARGEST)
        .then(|| std::fs::read(file).ok())
        .flatten()
        .map(|bytes| ThemeFile::read("", &String::from_utf8_lossy(&bytes)))
        // A file of several has one look for none of them.
        .filter(|_| at == 0)
        .and_then(ThemeFile::into_look);
    ThemeFile::one(custom, look)
}

impl Settings {
    pub(super) fn folder_event(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Choose => {
                let ask = self.new_ask();
                return Task::perform(
                    async {
                        let folder = crate::file_dialog::new()
                            .set_title(tr("Themes in a folder"))
                            .pick_folder()
                            .await?;
                        let folder = folder.path().to_owned();
                        tokio::task::spawn_blocking(move || Arc::new(read(&folder)))
                            .await
                            .ok()
                    },
                    move |found| message(Event::Found(ask, found)),
                );
            }
            // One asked for since is newer.
            Event::Found(ask, _) if ask != self.theme_ask => {}
            Event::Found(_, None) => {}
            Event::Found(_, Some(folder)) => {
                self.stop_trying(cx);
                self.gallery = State {
                    folder: Some(folder),
                    ..State::default()
                };
            }
            Event::Press(at) => {
                let Some(folder) = &self.gallery.folder else {
                    return Task::none();
                };
                let Some(found) = folder.themes.get(at) else {
                    return Task::none();
                };
                if self.gallery.trying != Some(at) {
                    self.gallery.trying = Some(at);
                    self.preview = Some(crate::themes::theme("editing", &found.custom.theme));
                    cx.request(Request::Changed(Shown::Theme));
                    return Task::none();
                }
                let (file, place) = (found.file.clone(), found.at);
                let custom = found.custom.clone();
                let ask = self.new_ask();
                return Task::perform(
                    async move {
                        let alone = custom.clone();
                        tokio::task::spawn_blocking(move || whole(&file, place, custom))
                            .await
                            .unwrap_or_else(|_| ThemeFile::one(alone, None))
                    },
                    move |file| message(Event::Kept(ask, Arc::new(file))),
                );
            }
            Event::Kept(ask, _) if ask != self.theme_ask => {}
            Event::Kept(_, file) => {
                // The one tried stays on the window: it's the one chosen now.
                self.gallery.trying = None;
                self.preview = None;
                return self.imported_theme(Some(Arc::unwrap_or_clone(file)), cx);
            }
            Event::Stop => self.stop_trying(cx),
            Event::ShowAll => self.gallery.all = true,
        }
        Task::none()
    }

    /// The window's own theme again, if a folder's is being tried.
    pub(super) fn stop_trying(&mut self, cx: &mut Cx<'_>) {
        if self.gallery.trying.take().is_none() {
            return;
        }
        // One being read to be kept isn't any more.
        self.new_ask();
        if self.preview.take().is_some() {
            cx.request(Request::Changed(Shown::Theme));
        }
    }
}

impl<'a> Page<'a> {
    /// The folder's themes, under Themes' buttons once Themes in a folder
    /// is pressed.
    pub(super) fn folder_ways(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let gallery = &self.s.gallery;
        let mut buttons = row![
            action(
                theme,
                tr("Choose a folder…"),
                Kind::Plain,
                Some(message(Event::Choose))
            )
            .small()
            .icon(look.icon(Icon::Folder, 16, crate::theme::rgb(theme.text))),
        ]
        .spacing(8);
        if gallery.trying.is_some() {
            buttons = buttons.push(
                action(
                    theme,
                    tr("Back to my theme"),
                    Kind::Plain,
                    Some(message(Event::Stop)),
                )
                .small(),
            );
        }
        let mut parts = column![
            form::note(
                theme,
                tr("Every theme file (.json) of a folder, as Export writes them. A click tries one on the whole window, another click keeps it."),
            ),
            buttons.wrap().vertical_spacing(8),
        ]
        .spacing(8);
        let Some(folder) = &gallery.folder else {
            return parts.into();
        };
        if folder.themes.is_empty() {
            return parts
                .push(form::note(
                    theme,
                    tf(
                        "There's no theme file in {}.",
                        std::slice::from_ref(&folder.name),
                    ),
                ))
                .into();
        }
        let shown = if gallery.all {
            folder.themes.len()
        } else {
            LISTED.min(folder.themes.len())
        };
        parts = parts.push(
            iced::widget::responsive(move |size| {
                let columns = ((size.width + GAP) / (TILE + GAP)).floor().max(1.0) as usize;
                let width = (size.width - (columns - 1) as f32 * GAP) / columns as f32;
                let mut rows = column![].spacing(GAP);
                for (line, themes) in folder.themes[..shown].chunks(columns).enumerate() {
                    rows = rows.push(
                        row(themes.iter().enumerate().map(|(place, found)| {
                            self.folder_tile(line * columns + place, found, width)
                        }))
                        .spacing(GAP),
                    );
                }
                rows.into()
            })
            .height(Length::Shrink),
        );
        let more = folder.themes.len() - shown;
        if more > 0 {
            parts = parts.push(
                action(
                    theme,
                    format!("{} ({more})", tr("Show more")),
                    Kind::Ghost,
                    Some(message(Event::ShowAll)),
                )
                .small(),
            );
        }
        if folder.left_out > 0 {
            parts = parts.push(form::note(
                theme,
                tf(
                    "Files left out, too many or too large: {}.",
                    &[folder.left_out.to_string()],
                ),
            ));
        }
        parts.into()
    }

    /// A theme of the folder: its small window, its name, and once it's
    /// tried what another click does.
    fn folder_tile(self, at: usize, found: &Found, width: f32) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tried = self.s.gallery.trying == Some(at);
        let words = column![
            container(
                crate::elide::elide(found.custom.name.clone())
                    .size(14)
                    .font(if tried { BOLD } else { MEDIUM })
                    .color(if tried { theme.text } else { theme.secondary })
            )
            .height(20)
            .align_y(Alignment::Center),
            container(
                text(if tried {
                    tr("Click again to keep it")
                } else {
                    ""
                })
                .size(12)
                .wrapping(text::Wrapping::None)
                .color(theme.muted)
            )
            .height(16)
            .clip(true),
        ];
        let (line, faint, hover, active) = (theme.line, theme.faint, theme.hover, theme.active);
        crate::widgets::press::press(
            found.custom.name.clone(),
            crate::widgets::press::Role::Option { chosen: tried },
            theme.text,
            Some(message(Event::Press(at))),
        )
        .round(10.0, -1.0)
        .wrap(
            button(
                column![
                    preview(&found.custom.theme, width - 16.0),
                    container(words).padding([0, 2]).width(Length::Fill)
                ]
                .spacing(6)
                .padding(8),
            )
            .padding(0)
            .width(width)
            .height(TILE_HEIGHT)
            .on_press(message(Event::Press(at)))
            .style(move |_, status| {
                let lit = lights(status);
                button::Style {
                    background: if tried {
                        Some(active.into())
                    } else {
                        lit.then(|| hover.into())
                    },
                    border: Border {
                        color: if lit || tried { faint } else { line },
                        width: 1.0,
                        radius: 10.0.into(),
                    },
                    ..Default::default()
                }
            }),
        )
    }
}
