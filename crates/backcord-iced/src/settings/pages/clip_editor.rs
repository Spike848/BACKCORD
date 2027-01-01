//! Edit Clip, as Discord's clip editor, in the Clips page in place of its
//! list: where the clip starts and ends (Crop Start, Crop End), which audio
//! tracks stay, a crop, a text and a picture laid over it, and Export,
//! which saves a new clip beside the first. What it does and how is the
//! core's (`backcord_core::clips::edit`); this holds the choices and shows
//! the picture they make.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use backcord_core::clips::edit::{self, Clip, Crop, Edit, Overlay};
use iced::{
    Alignment, Element, Task,
    widget::{column, row},
};

use crate::{
    app::Message,
    controls::{Kind, action, choices, slider},
    form::{self, switch},
    settings::{Event, Page, Settings},
};

/// The colours text and its stroke come in: Discord's own.
const PALETTE: [u32; 6] = [0xffffff, 0x000000, 0xed4245, 0xfee75c, 0x57f287, 0x5865f2];
/// Text's sizes, in pixels on a picture 1280 wide, which scale with it.
const TEXT_SIZES: [f32; 3] = [32.0, 48.0, 72.0];
/// The strokes' widths, in the same pixels.
const STROKES: [f32; 4] = [0.0, 2.0, 4.0, 7.0];
const REFERENCE_WIDTH: f32 = 1280.0;
/// The start and end move by tenths of a second.
const STEP: u64 = 100;
/// The picture shown is at most this wide.
const PREVIEW_WIDTH: u32 = 640;
/// And at most this tall, as a 9:16 crop is.
const PREVIEW_HEIGHT: f32 = 480.0;
/// The largest picture file taken for an overlay.
const MOST_IMAGE_BYTES: u64 = 10 << 20;
const TEXT_FIELD: &str = "clip-editor-text";
/// The editors opened, each one's number: what a picture, an image or an
/// export is for, so one of another clip's editor is left out.
static OPENED: AtomicU64 = AtomicU64::new(0);

struct TextLayer {
    text: String,
    size: usize,
    colour: usize,
    stroke: usize,
    outline: usize,
    x: u32,
    y: u32,
    overlay: Option<Overlay>,
}

struct ImageLayer {
    name: String,
    base: Overlay,
    x: u32,
    y: u32,
    /// Its width as a percentage of the picture's.
    width: u32,
}

/// A clip being edited.
pub struct ClipEditor {
    /// Its number among those opened ([`OPENED`]).
    id: u64,
    path: PathBuf,
    clip: Arc<Clip>,
    length: u64,
    tracks: Vec<String>,
    start: u64,
    end: u64,
    muted: Vec<usize>,
    crop: usize,
    text: Option<TextLayer>,
    image: Option<ImageLayer>,
    /// Why the last picture chosen wasn't taken.
    image_note: Option<String>,
    preview: Option<iced::advanced::image::Handle>,
    preview_size: (u32, u32),
    preview_note: Option<String>,
    previews: Previews,
    exporting: bool,
    result: Option<Result<PathBuf, String>>,
}

/// The pictures of the edit asked for: one is made at a time, and what
/// changed meanwhile asks for another once it's done.
#[derive(Default)]
struct Previews {
    /// The number of the one wanted last.
    asked: u64,
    making: bool,
}

impl Previews {
    /// The edit changed: the number of the picture to make now, unless one
    /// is being made.
    fn ask(&mut self) -> Option<u64> {
        self.asked += 1;
        (!std::mem::replace(&mut self.making, true)).then_some(self.asked)
    }

    /// Picture `number` came: whether it's the edit's as it stands, or
    /// another is to be asked for.
    fn came(&mut self, number: u64) -> bool {
        self.making = false;
        number == self.asked
    }
}

/// A picture's width, height and RGBA pixels.
type Picture = (u32, u32, Vec<u8>);

#[derive(Clone, Debug)]
pub enum EditorEvent {
    /// Crop Start and Crop End, in tenths of a second.
    Start(u32),
    End(u32),
    /// A slider let go: the picture is made again.
    Released,
    Track(usize),
    Crop(usize),
    AddText,
    RemoveText,
    Text(String),
    TextSize(usize),
    TextColour(usize),
    TextStroke(usize),
    TextOutline(usize),
    TextX(u32),
    TextY(u32),
    AddImage,
    /// The picture file chosen, for the editor with this number: its name
    /// and bytes, or why not.
    Picked(u64, Arc<Result<(String, Overlay), String>>),
    RemoveImage,
    ImageX(u32),
    ImageY(u32),
    ImageWidth(u32),
    /// The picture of the edit, for the editor and the request with these
    /// numbers.
    Preview(u64, u64, Arc<Result<Picture, String>>),
    Export,
    /// The export of the editor with this number.
    Exported(u64, Arc<Result<PathBuf, String>>),
}

impl EditorEvent {
    /// The editor a file chosen, a picture or an export is for, by number.
    fn editor(&self) -> Option<u64> {
        match self {
            Self::Picked(id, _) | Self::Preview(id, _, _) | Self::Exported(id, _) => Some(*id),
            _ => None,
        }
    }
}

fn crops() -> [Crop; 3] {
    [Crop::Original, Crop::Ratio(16, 9), Crop::Ratio(9, 16)]
}

/// Where a clip trimmed to end at `tenths` ends, in ms: a step after its
/// start at least, and never past the clip, which ends where it does even
/// when it's shorter than a step.
fn trimmed_end(tenths: u32, start: u64, length: u64) -> u64 {
    (u64::from(tenths) * STEP).max(start + STEP).min(length)
}

fn editor_message(event: EditorEvent) -> Message {
    Message::Settings(Event::Clips(super::ClipsEvent::Editor(event)))
}

/// A time as the sliders show it: minutes, seconds and tenths.
fn clock(ms: u64) -> String {
    format!("{}:{:02}.{}", ms / 60_000, ms / 1000 % 60, ms / 100 % 10)
}

impl ClipEditor {
    /// Opens `path` to edit, or says why not.
    pub fn open(path: PathBuf, clip: Arc<Clip>) -> Self {
        let length = clip.length_ms();
        let tracks = clip.tracks().into_iter().map(str::to_owned).collect();
        Self {
            id: OPENED.fetch_add(1, Ordering::Relaxed),
            path,
            clip,
            length,
            tracks,
            start: 0,
            end: length,
            muted: vec![],
            crop: 0,
            text: None,
            image: None,
            image_note: None,
            preview: None,
            preview_size: (0, 0),
            preview_note: None,
            previews: Previews::default(),
            exporting: false,
            result: None,
        }
    }

    fn overlays(&self) -> Vec<Overlay> {
        let mut overlays = vec![];
        if let Some(image) = &self.image {
            overlays.push(Overlay {
                x: image.x as f32 / 100.0,
                y: image.y as f32 / 100.0,
                scale: image.width as f32 / 100.0,
                ..image.base.clone()
            });
        }
        if let Some(layer) = &self.text
            && let Some(overlay) = &layer.overlay
        {
            overlays.push(Overlay {
                x: layer.x as f32 / 100.0,
                y: layer.y as f32 / 100.0,
                ..overlay.clone()
            });
        }
        overlays
    }

    fn edit(&self) -> Edit {
        Edit {
            start_ms: self.start,
            end_ms: self.end,
            muted: self.muted.clone(),
            crop: crops()[self.crop.min(2)],
            overlays: if self.clip.can_redraw() {
                self.overlays()
            } else {
                vec![]
            },
        }
    }

    /// Draws the text again after a choice about it changed.
    fn draw_text(&mut self) {
        let Some(layer) = self.text.as_mut() else {
            return;
        };
        use iced::advanced::graphics::text::font_system;
        let mut system = font_system().write().expect("font system");
        layer.overlay = crate::paint::caption(
            system.raw(),
            &layer.text,
            TEXT_SIZES[layer.size.min(2)],
            PALETTE[layer.colour.min(5)],
            (STROKES[layer.stroke.min(3)], PALETTE[layer.outline.min(5)]),
        )
        .map(|(width, height, rgba)| Overlay {
            width,
            height,
            rgba: rgba.into(),
            x: 0.5,
            y: 0.5,
            scale: width as f32 / REFERENCE_WIDTH,
        });
    }

    /// Asks for the picture at the start, as the edit makes it.
    pub(super) fn refresh(&mut self) -> Task<Message> {
        let Some(number) = self.previews.ask() else {
            return Task::none();
        };
        let (id, number, clip, edit, at) =
            (self.id, number, self.clip.clone(), self.edit(), self.start);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    clip.preview(&edit, at, PREVIEW_WIDTH)
                        .map_err(|error| format!("{error:#}"))
                })
                .await
                .unwrap_or_else(|error| Err(error.to_string()))
            },
            move |result| editor_message(EditorEvent::Preview(id, number, Arc::new(result))),
        )
    }
}

/// The reason a picture file isn't taken, in Discord's words.
fn image_problem(error: &str) -> &'static str {
    let tr = backcord_iced_kit::i18n::tr;
    match error {
        "large" => tr("That image file is too large."),
        "unsupported" => tr("That file isn't a supported image. Try a PNG, JPEG, or WebP."),
        "decode" => tr("Couldn't read that image."),
        _ => tr("Couldn't add that image. Please try again."),
    }
}

impl Settings {
    /// Opens the clip at `path` in the editor: read on a thread of its own.
    pub(super) fn edit_clip(path: PathBuf) -> Task<Message> {
        let read = path.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    Clip::open(&read)
                        .map(Arc::new)
                        .map_err(|error| format!("{error:#}"))
                })
                .await
                .unwrap_or_else(|error| Err(error.to_string()))
            },
            move |result| Message::Settings(Event::Clips(super::ClipsEvent::Opened(path, result))),
        )
    }

    pub(super) fn editor_event(&mut self, event: EditorEvent) -> Task<Message> {
        let Some(editor) = self.clip_editor.as_mut() else {
            return Task::none();
        };
        // What another clip's editor asked for stays out of this one.
        if event.editor().is_some_and(|id| id != editor.id) {
            return Task::none();
        }
        match event {
            EditorEvent::Start(tenths) => {
                editor.start = (u64::from(tenths) * STEP).min(editor.end.saturating_sub(STEP));
            }
            EditorEvent::End(tenths) => {
                editor.end = trimmed_end(tenths, editor.start, editor.length);
            }
            EditorEvent::Released => return editor.refresh(),
            EditorEvent::Track(index) => {
                if let Some(at) = editor.muted.iter().position(|&muted| muted == index) {
                    editor.muted.remove(at);
                } else {
                    editor.muted.push(index);
                }
            }
            EditorEvent::Crop(index) => {
                editor.crop = index.min(2);
                return editor.refresh();
            }
            EditorEvent::AddText => {
                editor.text = Some(TextLayer {
                    text: String::new(),
                    size: 1,
                    colour: 0,
                    stroke: 2,
                    outline: 1,
                    x: 50,
                    y: 85,
                    overlay: None,
                });
                return iced::widget::operation::focus(iced::widget::Id::new(TEXT_FIELD));
            }
            EditorEvent::RemoveText => {
                editor.text = None;
                return editor.refresh();
            }
            EditorEvent::Text(typed) => {
                if let Some(layer) = editor.text.as_mut() {
                    layer.text = typed;
                }
                editor.draw_text();
                return editor.refresh();
            }
            EditorEvent::TextSize(index) => {
                if let Some(layer) = editor.text.as_mut() {
                    layer.size = index.min(2);
                }
                editor.draw_text();
                return editor.refresh();
            }
            EditorEvent::TextColour(index) => {
                if let Some(layer) = editor.text.as_mut() {
                    layer.colour = index.min(5);
                }
                editor.draw_text();
                return editor.refresh();
            }
            EditorEvent::TextStroke(index) => {
                if let Some(layer) = editor.text.as_mut() {
                    layer.stroke = index.min(3);
                }
                editor.draw_text();
                return editor.refresh();
            }
            EditorEvent::TextOutline(index) => {
                if let Some(layer) = editor.text.as_mut() {
                    layer.outline = index.min(5);
                }
                editor.draw_text();
                return editor.refresh();
            }
            EditorEvent::TextX(x) => {
                if let Some(layer) = editor.text.as_mut() {
                    layer.x = x.min(100);
                }
            }
            EditorEvent::TextY(y) => {
                if let Some(layer) = editor.text.as_mut() {
                    layer.y = y.min(100);
                }
            }
            EditorEvent::AddImage => {
                let id = editor.id;
                return Task::perform(
                    async {
                        let file = crate::file_dialog::new()
                            .add_filter(
                                backcord_iced_kit::i18n::tr("Image"),
                                &["png", "jpg", "jpeg", "webp"],
                            )
                            .pick_file()
                            .await?;
                        Some(
                            tokio::task::spawn_blocking(move || {
                                let path = file.path();
                                if std::fs::metadata(path)
                                    .is_ok_and(|meta| meta.len() > MOST_IMAGE_BYTES)
                                {
                                    return Err("large".to_owned());
                                }
                                let supported = path.extension().is_some_and(|extension| {
                                    ["png", "jpg", "jpeg", "webp"]
                                        .iter()
                                        .any(|kind| extension.eq_ignore_ascii_case(kind))
                                });
                                if !supported {
                                    return Err("unsupported".to_owned());
                                }
                                let name = path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                let bytes =
                                    std::fs::read(path).map_err(|_| "generic".to_owned())?;
                                edit::image_overlay(&bytes)
                                    .map(|base| (name, base))
                                    .map_err(|_| "decode".to_owned())
                            })
                            .await
                            .unwrap_or_else(|_| Err("generic".to_owned())),
                        )
                    },
                    move |picked| match picked {
                        Some(picked) => editor_message(EditorEvent::Picked(id, Arc::new(picked))),
                        None => Message::Nothing,
                    },
                );
            }
            EditorEvent::Picked(_, picked) => match &*picked {
                Ok((name, base)) => {
                    editor.image_note = None;
                    let (x, y, width) = editor
                        .image
                        .as_ref()
                        .map_or((50, 50, 25), |image| (image.x, image.y, image.width));
                    editor.image = Some(ImageLayer {
                        name: name.clone(),
                        base: base.clone(),
                        x,
                        y,
                        width,
                    });
                    return editor.refresh();
                }
                Err(why) => editor.image_note = Some(image_problem(why).to_owned()),
            },
            EditorEvent::RemoveImage => {
                editor.image = None;
                return editor.refresh();
            }
            EditorEvent::ImageX(x) => {
                if let Some(image) = editor.image.as_mut() {
                    image.x = x.min(100);
                }
            }
            EditorEvent::ImageY(y) => {
                if let Some(image) = editor.image.as_mut() {
                    image.y = y.min(100);
                }
            }
            EditorEvent::ImageWidth(width) => {
                if let Some(image) = editor.image.as_mut() {
                    image.width = width.clamp(5, 100);
                }
            }
            EditorEvent::Preview(_, number, result) => {
                if !editor.previews.came(number) {
                    return editor.refresh();
                }
                {
                    match &*result {
                        Ok((width, height, rgba)) => {
                            let mut pixels = rgba.clone();
                            crate::paint::to_native(&mut pixels);
                            editor.preview = Some(iced::advanced::image::Handle::from_rgba(
                                *width, *height, pixels,
                            ));
                            editor.preview_size = (*width, *height);
                            editor.preview_note = None;
                        }
                        Err(why) => editor.preview_note = Some(why.clone()),
                    }
                }
            }
            EditorEvent::Export => {
                if editor.exporting {
                    return Task::none();
                }
                editor.exporting = true;
                editor.result = None;
                let (id, clip, edit) = (editor.id, editor.clip.clone(), editor.edit());
                let to = backcord_core::clips::edited_name(&editor.path);
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            clip.export(&edit, &to)
                                .map(|()| to)
                                .map_err(|error| format!("{error:#}"))
                        })
                        .await
                        .unwrap_or_else(|error| Err(error.to_string()))
                    },
                    move |result| editor_message(EditorEvent::Exported(id, Arc::new(result))),
                );
            }
            EditorEvent::Exported(_, result) => {
                editor.exporting = false;
                editor.result = Some((*result).clone());
            }
        }
        Task::none()
    }
}

impl<'a> Page<'a> {
    /// The editor's page, for the clip being edited.
    pub(in crate::settings) fn clip_editor_page(
        self,
        editor: &'a ClipEditor,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let name = editor
            .path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut parts: Vec<Element<'a, Message>> = vec![
            form::beside(
                form::title(theme, tr("Edit Clip")),
                action(
                    theme,
                    tr("Back"),
                    Kind::Ghost,
                    Some(Message::Settings(Event::Clips(
                        super::ClipsEvent::CloseEditor,
                    ))),
                )
                .small(),
            ),
            form::note(theme, name),
        ];
        // The picture the edit makes, at the start.
        if let Some(handle) = &editor.preview {
            let (width, height) = editor.preview_size;
            // As wide as the page has room for, and a tall one no taller
            // than the page shows at once.
            let (width, height) = (width as f32, height.max(1) as f32);
            parts.push(
                iced::widget::container(
                    iced::widget::image(handle.clone()).width(iced::Length::Fill),
                )
                .max_width(width * (PREVIEW_HEIGHT / height).min(1.0))
                .into(),
            );
        }
        if let Some(why) = &editor.preview_note {
            parts.push(form::error(theme, backcord_iced_kit::i18n::t(why.as_str())).into());
        }
        let tenths = |ms: u64| (ms / STEP) as u32;
        let maximum = tenths(editor.length);
        parts.push(form::group([
            slider(
                tr("Crop Start"),
                tenths(editor.start),
                maximum,
                move |value| editor_message(EditorEvent::Start(value)),
            )
            .step(1)
            .mark(false)
            .shown(clock(editor.start))
            .unit("")
            .on_release(editor_message(EditorEvent::Released))
            .view(theme),
            slider(tr("Crop End"), tenths(editor.end), maximum, move |value| {
                editor_message(EditorEvent::End(value))
            })
            .step(1)
            .mark(false)
            .shown(clock(editor.end))
            .unit("")
            .on_release(editor_message(EditorEvent::Released))
            .view(theme),
        ]));
        if !editor.tracks.is_empty() {
            let mut audio = vec![form::heading(theme, tr("Audio"))];
            for (index, track) in editor.tracks.iter().enumerate() {
                let label = match track.as_str() {
                    backcord_core::clips::STREAM_AUDIO => tr("Stream Audio"),
                    backcord_core::clips::SPEAKER => tr("Speaker"),
                    other => other,
                };
                audio.push(
                    switch(
                        label,
                        !editor.muted.contains(&index),
                        Some(editor_message(EditorEvent::Track(index))),
                    )
                    .view(self.cx.look),
                );
            }
            parts.push(form::group(audio));
        }
        let mut customize = vec![form::heading(theme, tr("Customize"))];
        if editor.clip.can_redraw() {
            let crop_names = [tr("Original"), "16:9", "9:16"];
            customize.push(form::note(theme, tr("Change crop")));
            customize.push(choices(theme, &crop_names, editor.crop, |index| {
                editor_message(EditorEvent::Crop(index))
            }));
            customize.push(self.text_controls(editor));
            customize.push(self.image_controls(editor));
            customize.push(form::note(
                theme,
                if editor.crop != 0 || editor.text.is_some() || editor.image.is_some() {
                    tr("With a crop, text or image, every picture is encoded again as H264 at the clip's bitrate, which takes a moment.")
                } else {
                    tr("Without a crop, text or image, the clip is cut without being encoded again, so it starts at the keyframe at or before Crop Start.")
                },
            ));
        } else {
            customize.push(form::note(
                theme,
                tr("BACKCORD can't draw on an AV1 clip, only cut it and choose its audio."),
            ));
        }
        parts.push(form::group(customize));
        let exporting = editor.exporting;
        let mut bottom = vec![
            action(
                theme,
                if exporting {
                    tr("Saving...")
                } else {
                    tr("Export")
                },
                Kind::Plain,
                (!exporting).then(|| editor_message(EditorEvent::Export)),
            )
            .into(),
        ];
        if let Some(Ok(path)) = &editor.result {
            bottom.push(
                action(
                    theme,
                    tr("Share Clip"),
                    Kind::Plain,
                    Some(Message::Settings(Event::Clips(super::ClipsEvent::Share(
                        path.clone(),
                    )))),
                )
                .into(),
            );
            bottom.push(
                action(
                    theme,
                    tr("Show in folder"),
                    Kind::Ghost,
                    Some(Message::Settings(Event::Clips(super::ClipsEvent::Show(
                        path.clone(),
                    )))),
                )
                .into(),
            );
        }
        parts.push(form::buttons(bottom));
        match &editor.result {
            Some(Ok(path)) => {
                let saved = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                parts.push(form::note(theme, tr("Clip saved")));
                parts.push(form::note(theme, saved));
            }
            Some(Err(why)) => {
                parts.push(form::error(theme, backcord_iced_kit::i18n::t(why)).into());
            }
            None => {}
        }
        form::page(parts)
    }

    fn text_controls(&self, editor: &'a ClipEditor) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let Some(layer) = &editor.text else {
            return action(
                theme,
                tr("Add text"),
                Kind::Plain,
                Some(editor_message(EditorEvent::AddText)),
            )
            .into();
        };
        let colours = [
            tr("White"),
            tr("Black"),
            tr("Red"),
            tr("Yellow"),
            tr("Green"),
            tr("Blue"),
        ];
        let sizes = [tr("Small"), tr("Medium##size"), tr("Large")];
        let strokes = [tr("None"), tr("Small"), tr("Medium##size"), tr("Large")];
        form::group([
            form::heading(theme, tr("Text settings")),
            form::field(
                theme,
                iced::widget::Id::new(TEXT_FIELD),
                tr("Text"),
                &layer.text,
            )
            .on_input(|typed| editor_message(EditorEvent::Text(typed)))
            .into(),
            form::note(theme, tr("Color")),
            choices(theme, &colours, layer.colour, |index| {
                editor_message(EditorEvent::TextColour(index))
            }),
            form::note(theme, tr("Size")),
            choices(theme, &sizes, layer.size, |index| {
                editor_message(EditorEvent::TextSize(index))
            }),
            form::note(theme, tr("Stroke width")),
            choices(theme, &strokes, layer.stroke, |index| {
                editor_message(EditorEvent::TextStroke(index))
            }),
            form::note(theme, tr("Stroke color")),
            choices(theme, &colours, layer.outline, |index| {
                editor_message(EditorEvent::TextOutline(index))
            }),
            slider(tr("Horizontal position"), layer.x, 100, |value| {
                editor_message(EditorEvent::TextX(value))
            })
            .step(1)
            .mark(false)
            .on_release(editor_message(EditorEvent::Released))
            .view(theme),
            slider(tr("Vertical position"), layer.y, 100, |value| {
                editor_message(EditorEvent::TextY(value))
            })
            .step(1)
            .mark(false)
            .on_release(editor_message(EditorEvent::Released))
            .view(theme),
            action(
                theme,
                tr("Remove Text"),
                Kind::Danger,
                Some(editor_message(EditorEvent::RemoveText)),
            )
            .small()
            .into(),
        ])
    }

    fn image_controls(&self, editor: &'a ClipEditor) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let mut parts: Vec<Element<'a, Message>> = vec![];
        let Some(layer) = &editor.image else {
            parts.push(
                action(
                    theme,
                    tr("Add image"),
                    Kind::Plain,
                    Some(editor_message(EditorEvent::AddImage)),
                )
                .into(),
            );
            if let Some(why) = &editor.image_note {
                parts.push(form::error(theme, why.clone()).into());
            }
            return column(parts).spacing(6).into();
        };
        parts.push(form::heading(theme, tr("Image settings")));
        parts.push(form::note(theme, layer.name.clone()));
        parts.push(
            slider(tr("Size"), layer.width, 100, |value| {
                editor_message(EditorEvent::ImageWidth(value))
            })
            .step(1)
            .mark(false)
            .on_release(editor_message(EditorEvent::Released))
            .view(theme),
        );
        parts.push(
            slider(tr("Horizontal position"), layer.x, 100, |value| {
                editor_message(EditorEvent::ImageX(value))
            })
            .step(1)
            .mark(false)
            .on_release(editor_message(EditorEvent::Released))
            .view(theme),
        );
        parts.push(
            slider(tr("Vertical position"), layer.y, 100, |value| {
                editor_message(EditorEvent::ImageY(value))
            })
            .step(1)
            .mark(false)
            .on_release(editor_message(EditorEvent::Released))
            .view(theme),
        );
        parts.push(
            row![
                action(
                    theme,
                    tr("Replace image"),
                    Kind::Plain,
                    Some(editor_message(EditorEvent::AddImage)),
                )
                .small(),
                action(
                    theme,
                    tr("Remove Image"),
                    Kind::Danger,
                    Some(editor_message(EditorEvent::RemoveImage)),
                )
                .small(),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        );
        if let Some(why) = &editor.image_note {
            parts.push(form::error(theme, why.clone()).into());
        }
        form::group(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The end goes no nearer the start than a step and no further than
    /// the clip, a clip shorter than a step too, never a panic.
    #[test]
    fn a_trimmed_end_stays_after_the_start_and_inside_the_clip() {
        assert_eq!(trimmed_end(50, 1_000, 9_000), 5_000);
        assert_eq!(trimmed_end(5, 1_000, 9_000), 1_100);
        assert_eq!(trimmed_end(500, 1_000, 9_000), 9_000);
        assert_eq!(trimmed_end(3, 0, 40), 40, "shorter than a step");
    }

    /// Each letter of a caption made a picture of its own, all at once.
    #[test]
    fn one_picture_of_the_edit_is_made_at_a_time() {
        let mut previews = Previews::default();
        let first = previews.ask().expect("made at once");
        assert!((0..10).all(|_| previews.ask().is_none()));
        assert!(!previews.came(first), "it changed since");
        let last = previews.ask().expect("the edit as it stands");
        assert!(previews.came(last));
        assert!(previews.ask().is_some());
    }
}
