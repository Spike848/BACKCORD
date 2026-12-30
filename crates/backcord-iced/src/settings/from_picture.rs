//! Themes' "From a picture": a file, what was copied or the background
//! becomes a whole theme in its main colour, open in the theme editor as any
//! new one: the window shows it at once, another of the picture's colours or
//! Dark makes it again, Save keeps it and Cancel puts the theme from before
//! back. The colours are `backcord_core::theme::from_picture`'s, the texts
//! made readable here. See "From a picture" in docs/themes.md.

use std::path::{Path, PathBuf};

use backcord_core::theme::{self as palette, Colour, Theme, from_picture as made};
use backcord_iced_kit::i18n::tr;
use iced::{
    Border, Color, Element, Task,
    widget::{Space, button, column, row},
};

use super::{
    Event as SettingsEvent, Page, Settings, ThemeEvent,
    appearance::{Editor, Origin},
    theme_reads,
};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    form,
    pictures::Icon,
    themes::color,
    widgets::press::{Role, press},
};

/// A swatch of the picture's colours, across and tall.
const SWATCH: f32 = 40.0;
/// What's said of a picture that can't be read, and of a paste with none.
const UNREAD: &str = "BACKCORD couldn't read that picture.";
const NONE_COPIED: &str = "There's no picture in the clipboard.";

#[derive(Clone, Debug)]
pub enum Event {
    /// The ways in: a file chosen, what was copied, the background.
    Choose,
    Paste,
    Background,
    /// What the ask of this number brought: none when no file was chosen.
    Read(u64, Option<Result<Read, &'static str>>),
    /// Another of the picture's colours.
    Seed(usize),
    /// Whether Save makes the picture the background too.
    Under(bool),
}

/// A picture read: its file and the colours it mostly is, none for a grey
/// one.
#[derive(Clone, Debug)]
pub struct Read {
    file: PathBuf,
    colours: Vec<u32>,
    way: Way,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Chosen,
    Pasted,
    Background,
}

/// What the editor keeps of the picture its theme was made from.
#[derive(Clone, Debug)]
pub struct Made {
    read: Read,
    /// The colour it's made in, by its place among the picture's.
    seed: usize,
    /// The accent a grey picture's theme keeps, the theme's before it.
    accent: u32,
    under: bool,
    /// The colours changed by hand, by their places in `Theme::NAMES`: as
    /// they were when the theme was last made.
    hand: Vec<(usize, Colour)>,
}

impl Made {
    /// The theme in the colour chosen with those changed by hand, the other
    /// texts moved till they read on its grounds.
    fn theme(&self, dark: bool) -> Theme {
        let colours = &self.read.colours;
        let seed = colours.get(self.seed).copied().unwrap_or(self.accent);
        let mut theme = made::theme(seed, !colours.is_empty(), dark);
        for (index, own) in &self.hand {
            if let Some(slot) = theme.colour_mut(*index) {
                *slot = *own;
            }
        }
        let kept: Vec<&str> = self
            .hand
            .iter()
            .filter_map(|(index, _)| Theme::NAMES.get(*index).copied())
            .collect();
        if !kept.contains(&"on_accent") {
            let ink = crate::theme::ink_on(color(theme.accent), Color::WHITE);
            theme.on_accent = Colour::rgb(crate::theme::rgb(ink));
        }
        theme_reads::make_readable(&mut theme, &kept);
        theme
    }

    /// The picture's file, if Save is to make it the background.
    pub(super) fn background(&self) -> Option<&Path> {
        self.under.then_some(self.read.file.as_path())
    }
}

/// The built-in theme a dark or light one made here is said to begin as.
fn base(dark: bool) -> &'static str {
    if dark { "discord" } else { "discord-light" }
}

/// Makes the editor's theme again in the picture's colour `seed`, or the
/// one it's in, dark or light; the colours changed by hand stay. Whether it
/// was made from a picture.
pub(super) fn remake(editor: &mut Editor, seed: Option<usize>, dark: bool) -> bool {
    let Some(Origin::Picture(made)) = &mut editor.origin else {
        return false;
    };
    let before = made.theme(editor.theme.dark);
    if let Some(seed) = seed {
        made.seed = seed;
    }
    for index in 0..Theme::NAMES.len() {
        if let Some(own) = editor.theme.colour(index)
            && before.colour(index) != Some(own)
        {
            made.hand.retain(|(kept, _)| *kept != index);
            made.hand.push((index, own));
        }
    }
    editor.theme = made.theme(dark);
    editor.base = base(dark);
    editor.picking = None;
    editor.fill();
    true
}

/// Reads the picture at `file` and what it mostly is, which blocks.
fn read(file: PathBuf, way: Way) -> Result<Read, &'static str> {
    let bytes = small_file(&file).ok_or(UNREAD)?;
    let colours = made::colours(&bytes).ok_or(UNREAD)?;
    Ok(Read { file, colours, way })
}

/// The bytes of a file no larger than a background may be.
pub(super) fn small_file(file: &Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(file).ok()?.len();
    if size > crate::backdrop::MOST_PICTURE {
        return None;
    }
    std::fs::read(file).ok()
}

/// [`read`] off the window's thread.
async fn read_away(file: PathBuf, way: Way) -> Result<Read, &'static str> {
    tokio::task::spawn_blocking(move || read(file, way))
        .await
        .unwrap_or(Err(UNREAD))
}

/// The first file copied, or the copied picture as a file; none for text.
pub(super) async fn copied() -> Option<PathBuf> {
    let read = crate::desktop::desktop().paste_reader()?;
    let pasted = tokio::task::spawn_blocking(read).await.ok()??;
    pasted.files.into_iter().next()
}

/// The background's picture, if it's one of the person's own and still.
fn background(prefs: &crate::layout::Prefs) -> Option<&str> {
    let file = prefs.backdrop.as_deref()?;
    (!crate::backdrop::is_video(file)).then_some(file)
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Theme(ThemeEvent::Picture(event)))
}

impl Settings {
    pub(super) fn picture_event(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Choose => {
                let ask = self.new_ask();
                return Task::perform(
                    async {
                        let file = crate::file_dialog::new()
                            .set_title(tr("Theme from a picture"))
                            .add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "webp", "gif"])
                            .pick_file()
                            .await?;
                        Some(read_away(file.path().to_owned(), Way::Chosen).await)
                    },
                    move |read| message(Event::Read(ask, read)),
                );
            }
            Event::Paste => {
                let ask = self.new_ask();
                return Task::perform(
                    async {
                        match copied().await {
                            Some(file) => read_away(file, Way::Pasted).await,
                            None => Err(NONE_COPIED),
                        }
                    },
                    move |read| message(Event::Read(ask, Some(read))),
                );
            }
            Event::Background => {
                let Some(file) = background(&cx.layout.prefs).map(PathBuf::from) else {
                    return Task::none();
                };
                let ask = self.new_ask();
                return Task::perform(read_away(file, Way::Background), move |read| {
                    message(Event::Read(ask, Some(read)))
                });
            }
            // One asked for since, or an editor opened or closed, is newer.
            Event::Read(ask, _) if ask != self.theme_ask => {}
            Event::Read(_, None) => {}
            Event::Read(_, Some(Err(why))) => self.theme_note = Some(tr(why).to_owned()),
            Event::Read(_, Some(Ok(read))) => self.open_picture(read, cx),
            Event::Seed(seed) => {
                let made = self.editor.as_mut().is_some_and(|editor| {
                    let dark = editor.theme.dark;
                    remake(editor, Some(seed), dark)
                });
                if made {
                    self.show_edited(cx);
                }
            }
            Event::Under(on) => {
                if let Some(Editor {
                    origin: Some(Origin::Picture(made)),
                    ..
                }) = &mut self.editor
                {
                    made.under = on;
                }
            }
        }
        Task::none()
    }

    /// The editor on the theme made from `read`, dark or light as the one
    /// shown.
    fn open_picture(&mut self, read: Read, cx: &mut Cx<'_>) {
        let (_, chosen) = palette::chosen(cx.themes.chosen.as_deref(), &cx.themes.custom);
        let name: String = match (read.way, read.file.file_stem()) {
            (Way::Chosen, Some(stem)) => stem
                .to_string_lossy()
                .chars()
                .filter(|c| !c.is_control() && !backcord_core::links::hidden(*c))
                .take(64)
                .collect(),
            _ => tr("From a picture").to_owned(),
        };
        let made = Made {
            read,
            seed: 0,
            accent: chosen.accent.rgb_part(),
            under: false,
            hand: Vec::new(),
        };
        let theme = made.theme(chosen.dark);
        let mut editor = Editor::new(None, base(chosen.dark), theme, name);
        editor.origin = Some(Origin::Picture(made));
        self.theme_note = None;
        self.open_editor(editor, cx);
    }
}

impl<'a> Page<'a> {
    /// The ways in, under Themes' buttons once From a picture is pressed.
    pub(super) fn picture_ways(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let way = |label: &'static str, icon: Icon, event: Event| -> Element<'a, Message> {
            action(theme, tr(label), Kind::Plain, Some(message(event)))
                .small()
                .icon(look.icon(icon, 16, crate::theme::rgb(theme.text)))
                .into()
        };
        let mut ways = vec![
            way("Choose a file", Icon::File, Event::Choose),
            way("Paste a picture", Icon::Paste, Event::Paste),
        ];
        if background(&self.cx.layout.prefs).is_some() {
            ways.push(way("Use the background", Icon::Image, Event::Background));
        }
        column![
            form::note(
                theme,
                tr(
                    "Makes a whole theme in the picture's colours, which you see at once and can change before you save it. The picture stays on this PC."
                )
            ),
            row(ways).spacing(8).wrap(),
        ]
        .spacing(8)
        .into()
    }

    /// The picture's part of the editor: its colours to choose from, and
    /// whether it's to be the background too.
    pub(super) fn picture_made(self, made: &'a Made) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::heading(theme, tr("THE PICTURE'S COLOURS"))];
        if made.read.colours.is_empty() {
            parts.push(form::note(
                theme,
                tr(
                    "This picture is grey, so the theme keeps the main colour you had. Change it below.",
                ),
            ));
        } else {
            let colours = made.read.colours.iter().enumerate();
            let swatches = colours.map(|(at, colour)| -> Element<'a, Message> {
                let picked = at == made.seed;
                let ground = crate::style::hex(*colour);
                let edge = if picked { theme.text } else { theme.outline };
                press(
                    format!("#{colour:06x}"),
                    Role::Option { chosen: picked },
                    theme.text,
                    Some(message(Event::Seed(at))),
                )
                .round(10.0, -1.0)
                .wrap(
                    button(Space::new())
                        .padding(0)
                        .width(SWATCH)
                        .height(SWATCH)
                        .on_press(message(Event::Seed(at)))
                        .style(move |_, _| button::Style {
                            background: Some(ground.into()),
                            border: Border {
                                color: edge,
                                width: if picked { 3.0 } else { 1.0 },
                                radius: 10.0.into(),
                            },
                            ..Default::default()
                        }),
                )
            });
            parts.push(row(swatches).spacing(8).into());
            parts.push(form::note(
                theme,
                tr("The theme is built on the colour you choose. Colours you changed by hand stay."),
            ));
        }
        if made.read.way != Way::Background {
            parts.push(
                form::switch(
                    tr("Use it as the background too"),
                    made.under,
                    Some(message(Event::Under(!made.under))),
                )
                .description(tr("Saving the theme puts the picture behind the window."))
                .view(self.cx.look),
            );
        }
        form::group(parts)
    }
}
