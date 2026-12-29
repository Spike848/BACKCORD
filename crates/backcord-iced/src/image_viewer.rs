//! A message's picture shown large over the window: the core's full picture
//! once it comes (its preview until then, at the size it opened at, so the
//! full one only sharpens it), fitted beside the bars, its name and place
//! among the message's pictures above, Save and Close, round buttons either
//! side and the arrow keys stepping through the message's pictures, and a
//! note while the full one loads or why it can't. A right click offers what
//! the message's menu does for it. Escape, Close or a click outside closes
//! it.
//!
//! Saving a file, from here, a file's card or a menu, asks where with the
//! system's dialog, suggesting only the file's own name.

use std::cell::RefCell;

use backcord_core::{
    application::{Action, AppState},
    chat::{Attachment, LinkUse},
};
use backcord_iced_kit::widgets::{Zoomed, held_pan};
use iced::{
    Alignment, Color, Element, Length, Padding, Rectangle, Size, Task, Vector,
    widget::{Space, button, container, row, stack, text},
};

use crate::{
    animated::Showing,
    app::{App, Message},
    ctx::{Ctx, Cx, Focus, Request},
    media::{Fit, Shot},
    menus::{Menu, MenuAct, MenuRow},
    pictures::Icon,
    style::rounded,
    viewer::{GROUND, Viewer},
    widgets::{
        RightPress,
        ghost::{self, Leave},
    },
};

/// Room kept beside and above and below a picture, with the bars.
const SIDES: f32 = 160.0;
const ENDS: f32 = 128.0;
/// The round buttons that step through pictures, and their gap from the
/// window's edge.
const STEP: f32 = 48.0;
const STEP_GAP: f32 = 20.0;
/// A step button's ground, and under the pointer.
const STEP_GROUND: Color = Color::from_rgba(1.0, 1.0, 1.0, 0x1a as f32 / 255.0);
const STEP_LIT: Color = Color::from_rgba(1.0, 1.0, 1.0, 0x33 as f32 / 255.0);
/// The note's ink, on its pill.
const NOTE_INK: Color = Color::from_rgba(1.0, 1.0, 1.0, 0xd9 as f32 / 255.0);
/// How much a step of the zoom (a key, a button, a notch of the wheel)
/// zooms in or out, how far a click on the fitted picture zooms in, and
/// how far past fitting the window it zooms at most.
const ZOOM_STEP: f32 = 1.25;
const CLICK_ZOOM: f32 = 2.0;
const MOST_ZOOM: f32 = 8.0;

#[derive(Clone, Debug)]
pub enum Event {
    /// A message's picture clicked: the message's item, the attachment.
    Open(String, usize),
    /// The pointer came onto a message's picture: it's fetched for the
    /// viewer ahead of a click.
    Ahead(String, usize),
    Close,
    Step(isize),
    /// Save a message's attachment, or copy its picture.
    Save(String, usize),
    Copy(String, usize),
    /// A right click on a message's picture or video, in the timeline or
    /// here: its menu at the pointer.
    Menu(String, usize, bool),
    /// Where Save's dialog said to put the attachment.
    Saved(String, usize, Option<std::path::PathBuf>),
    /// Save All Attachments: the folder picked for a message's files, and
    /// where each goes in it, by its place.
    SavedAll(String, Vec<(usize, std::path::PathBuf)>),
    /// A message's GIF's star: adds it to the favourite GIFs or takes it
    /// out.
    FavoriteGif(String, usize),
    /// The pointer came onto a GIF's star: the favourites are asked for,
    /// if they haven't come.
    WantFavorites,
    /// Zoom In and Zoom Out (their buttons, + and -), and back to fitting
    /// the window (0), about the middle.
    ZoomIn,
    ZoomOut,
    ZoomFit,
    /// The wheel turned over the picture, by notches (up zooms in), the
    /// pointer this far from the middle; a click there; the picture,
    /// zoomed, dragged to sit this far from the middle.
    Wheel(f32, Vector),
    ZoomClick(Vector),
    Pan(Vector),
    /// Image Colour Picker's eyedropper: picking, or no longer.
    SmallToolsPick,
}

/// What the window keeps of the viewer: the size it opened at, for its
/// message's item and attachment, which the full picture coming keeps.
#[derive(Default)]
pub struct Viewed {
    pub size: Option<(String, usize, Size)>,
    /// How far it's zoomed, which another picture starts again.
    zoom: Zoom,
    /// Image Colour Picker: picking, and the colour picked (`small_tools.rs`).
    pub small_tools_pick: crate::small_tools::Pick,
    /// The last step went back, so the picture before is fetched ahead; and
    /// the last one fetched so.
    back: bool,
    ahead: Option<(String, usize)>,
    /// The frames of the moving picture the last view played.
    showing: RefCell<Option<Showing>>,
}

/// How far past fitting the window the picture is zoomed (1 fits), and how
/// far its middle sits from the middle of the room it has.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Zoom {
    level: f32,
    pan: Vector,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            level: 1.0,
            pan: Vector::ZERO,
        }
    }
}

impl Zoom {
    /// Zoomed to `level` (held between fitting and the most) keeping the
    /// point `at` from the middle where it is, for a picture `fitted`
    /// across when it fits, in a room `room` across.
    fn to(self, level: f32, at: Vector, fitted: Size, room: Size) -> Self {
        let level = level.clamp(1.0, MOST_ZOOM);
        if level <= 1.0 {
            return Self::default();
        }
        let scale = level / self.level;
        // From where it's drawn: a window made larger since holds it nearer.
        let from = held_pan(
            self.pan,
            Size::new(fitted.width * self.level, fitted.height * self.level),
            room,
        );
        let pan = at - (at - from) * scale;
        Self {
            level,
            pan: held_pan(
                pan,
                Size::new(fitted.width * level, fitted.height * level),
                room,
            ),
        }
    }
}

impl Viewed {
    /// A step `by` pictures: the next one that way is fetched ahead.
    pub fn stepped(&mut self, by: isize) {
        self.back = by < 0;
    }

    /// What's done in the viewer; Save and a picture's menu are the
    /// root's (`App::image_event`).
    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Open(item, index) => {
                self.zoom = Zoom::default();
                self.back = false;
                self.ahead = None;
                cx.dispatch(Action::ViewImage { item, index });
                return iced::widget::operation::focus(crate::app::NOBODY);
            }
            Event::Ahead(item, index) => cx.dispatch(Action::ImageAhead { item, index }),
            Event::Close => {
                cx.dispatch(Action::CloseImage);
                self.size = None;
                self.zoom = Zoom::default();
                self.small_tools_pick = Default::default();
                cx.request(Request::Focus(Focus::Default));
            }
            Event::Step(step) => {
                self.zoom = Zoom::default();
                cx.dispatch(Action::StepImage(step));
            }
            Event::ZoomIn | Event::ZoomOut | Event::ZoomFit => {
                let level = match event {
                    Event::ZoomIn => self.zoom.level * ZOOM_STEP,
                    Event::ZoomOut => self.zoom.level / ZOOM_STEP,
                    _ => 1.0,
                };
                self.zoom_to(level, Vector::ZERO, cx);
            }
            Event::Wheel(notches, at) => {
                self.zoom_to(self.zoom.level * ZOOM_STEP.powf(notches), at, cx);
            }
            Event::SmallToolsPick => {
                self.small_tools_pick = crate::small_tools::Pick {
                    on: !self.small_tools_pick.on,
                    picked: None,
                };
                cx.touch();
            }
            // Picking, a click copies the colour under it.
            Event::ZoomClick(at) if self.small_tools_pick.on => {
                return self.small_tools_pick_at(at, cx);
            }
            Event::ZoomClick(at) => {
                let level = if self.zoom.level > 1.0 {
                    1.0
                } else {
                    CLICK_ZOOM
                };
                self.zoom_to(level, at, cx);
            }
            Event::Pan(pan) => {
                if self.zoom.level > 1.0 {
                    self.zoom.pan = pan;
                    cx.touch();
                }
            }
            Event::Saved(item, index, path) => {
                if let Some(path) = path {
                    cx.dispatch(Action::SaveAttachment { item, index, path });
                }
            }
            Event::SavedAll(item, files) => {
                for (index, path) in files {
                    cx.dispatch(Action::SaveAttachment {
                        item: item.clone(),
                        index,
                        path,
                    });
                }
            }
            Event::Copy(item, index) => cx.dispatch(Action::CopyAttachment { item, index }),
            Event::FavoriteGif(item, index) => {
                cx.dispatch(Action::FavoriteMessageGif { item, index });
            }
            Event::WantFavorites => cx.dispatch(Action::LoadFavoriteGifs),
            Event::Save(..) | Event::Menu(..) => {}
        }
        Task::none()
    }

    /// Image Colour Picker: copies the code of the colour at the point
    /// `at` from the middle of the picture's box, and keeps it to show.
    fn small_tools_pick_at(&mut self, at: Vector, cx: &mut Cx<'_>) -> Task<Message> {
        let state = cx.state();
        let picked = state.viewer.as_ref().and_then(|viewer| {
            let attachment = state.message(&viewer.item)?.attachments.get(viewer.index)?;
            let fitted = fitted(self.natural(viewer, attachment), cx.window);
            let picture = full_picture(viewer).or(attachment.preview.as_ref())?;
            // The picture is drawn the zoom's times its fitted size, its
            // middle the pan from the box's, held as it's drawn: the window
            // may have another size since it was dragged there.
            let across = fitted.width * self.zoom.level;
            let down = fitted.height * self.zoom.level;
            let pan = held_pan(
                self.zoom.pan,
                Size::new(across, down),
                backcord_iced_kit::viewer::room(cx.window),
            );
            let x = 0.5 + (at.x - pan.x) / across;
            let y = 0.5 + (at.y - pan.y) / down;
            // One that plays: the frame on screen, not its first.
            let showing = self.showing.borrow();
            let frame = showing
                .as_ref()
                .filter(|showing| showing.is(picture))
                .and_then(Showing::frame);
            match frame {
                Some(frame) => crate::small_tools::frame_colour_at(&frame, x, y),
                None => crate::small_tools::colour_at(picture, x, y),
            }
        });
        let Some(colour) = picked else {
            return Task::none();
        };
        self.small_tools_pick.picked = Some(colour);
        cx.touch();
        iced::clipboard::write(crate::small_tools::hex(colour))
    }

    /// How far past fitting the window the picture is zoomed, and where
    /// its middle sits.
    #[cfg(test)]
    pub fn zoom(&self) -> (f32, Vector) {
        (self.zoom.level, self.zoom.pan)
    }

    /// The moving picture the last view played.
    #[cfg(test)]
    pub fn showing(&self) -> Option<Showing> {
        self.showing.borrow().clone()
    }

    /// Zooms to `level` about the point `at` from the middle, for the
    /// picture being viewed.
    fn zoom_to(&mut self, level: f32, at: Vector, cx: &mut Cx<'_>) {
        let state = cx.state();
        let Some(natural) = state.viewer.as_ref().and_then(|viewer| {
            let attachment = state.message(&viewer.item)?.attachments.get(viewer.index)?;
            Some(self.natural(viewer, attachment))
        }) else {
            return;
        };
        let zoom = self.zoom.to(
            level,
            at,
            fitted(natural, cx.window),
            backcord_iced_kit::viewer::room(cx.window),
        );
        if zoom != self.zoom {
            self.zoom = zoom;
            cx.touch();
        }
    }

    /// The viewed picture's size before it's fitted: the one kept, else
    /// what's known of it.
    fn natural(
        &self,
        viewer: &backcord_core::application::Viewer,
        attachment: &Attachment,
    ) -> Size {
        natural_of(&self.size, viewer, attachment)
    }

    /// Keeps the size the viewer opened at, once its picture is known, so
    /// the full picture coming doesn't move it. A viewer whose message the
    /// core let go of (a busy channel lets the oldest go) closes, its full
    /// picture with it, and gives the keys back.
    pub fn sync(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        let state = cx.state();
        // Closed elsewhere, its eyedropper goes with it, as with Close.
        let Some(viewer) = state.viewer.as_ref() else {
            self.size = None;
            self.zoom = Zoom::default();
            self.small_tools_pick = Default::default();
            return Task::none();
        };
        if state.message(&viewer.item).is_none() {
            cx.dispatch(Action::CloseImage);
            self.size = None;
            self.small_tools_pick = Default::default();
            cx.request(Request::Focus(Focus::Default));
            return Task::none();
        }
        if self
            .size
            .as_ref()
            .is_some_and(|(item, index, _)| *item == viewer.item && *index == viewer.index)
        {
            return Task::none();
        }
        let Some(attachment) = state
            .message(&viewer.item)
            .and_then(|message| message.attachments.get(viewer.index))
        else {
            return Task::none();
        };
        let full = full_picture(viewer).map(|picture| (picture.width, picture.height));
        if full.is_none() && attachment.dimensions.is_none() && attachment.preview.is_none() {
            return Task::none();
        }
        self.size = Some((
            viewer.item.clone(),
            viewer.index,
            natural_size(full, attachment),
        ));
        Task::none()
    }

    /// The viewer's keys: Escape closes it, + and - zoom in and out and 0
    /// fits the picture to the window again, as in Discord's viewer. The
    /// arrows are the window's (`App::layer_key`), which passes over the
    /// covered pictures.
    pub fn key(&mut self, key: &iced::keyboard::Key, cx: &mut Cx<'_>) -> Task<Message> {
        use iced::keyboard::{Key, key::Named};
        match key.as_ref() {
            Key::Named(Named::Escape) => self.update(Event::Close, cx),
            Key::Character("+" | "=") => self.update(Event::ZoomIn, cx),
            Key::Character("-" | "_") => self.update(Event::ZoomOut, cx),
            Key::Character("0") => self.update(Event::ZoomFit, cx),
            _ => Task::none(),
        }
    }
}

/// The pictures of a message the viewer goes through: all but those
/// covered as a spoiler or sensitive, by their place among its files.
fn open_images(ctx: crate::ctx::Ctx<'_>, message: &backcord_core::chat::ChatMessage) -> Vec<usize> {
    (0..message.attachments.len())
        .filter(|&at| {
            message.attachments[at].image && !crate::message::attachments::covered(ctx, message, at)
        })
        .collect()
}

/// Once the picture viewed came, the one the next step goes to is fetched,
/// the way the last step went, so it shows at once; never a covered one.
pub fn fetch_ahead(app: &mut App) {
    let ctx = app.ctx();
    let step = if app.viewer.back { -1 } else { 1 };
    let next = ctx.state.viewer.as_ref().and_then(|viewer| {
        full_picture(viewer)?;
        let message = ctx.state.message(&viewer.item)?;
        let open = open_images(ctx, message);
        let at = open.iter().position(|at| *at == viewer.index)?;
        let next = open[(at as isize + step).rem_euclid(open.len() as isize) as usize];
        (!viewer.pictures.contains_key(&next)).then(|| (viewer.item.clone(), next))
    });
    let Some((item, index)) = next else {
        return;
    };
    let wanted = Some((item.clone(), index));
    if app.viewer.ahead != wanted {
        app.viewer.ahead = wanted;
        app.client.dispatch(Action::ImageAhead { item, index });
    }
}

/// How far the core steps for the viewer to go `by` pictures on: it
/// counts the covered ones too, which are passed over.
pub fn step_over(ctx: crate::ctx::Ctx<'_>, by: isize) -> isize {
    let Some((viewer, message)) = ctx
        .state
        .viewer
        .as_ref()
        .and_then(|viewer| Some((viewer, ctx.state.message(&viewer.item)?)))
    else {
        return by;
    };
    let open = open_images(ctx, message);
    let Some(at) = open.iter().position(|at| *at == viewer.index) else {
        return by;
    };
    let next = open[(at as isize + by).rem_euclid(open.len() as isize) as usize];
    let place = |until: usize| {
        message.attachments[..until]
            .iter()
            .filter(|attachment| attachment.image)
            .count() as isize
    };
    place(next) - place(viewer.index)
}

/// Asks where to save a message's attachment, suggesting its own name.
pub fn save(item: String, index: usize, state: &AppState) -> Task<Message> {
    if state.preview {
        return Task::none();
    }
    let attachment = state
        .message(&item)
        .and_then(|message| message.attachments.get(index));
    // Save Tenor GIFs as GIFs, in Plugins: the .gif rather than its video.
    if let Some(gif) = attachment.and_then(crate::chat_extras::save_gif) {
        return gif;
    }
    let name = attachment
        .map(|attachment| suggested_name(&attachment.name))
        .unwrap_or_else(|| "attachment".into());
    Task::perform(
        async move {
            crate::file_dialog::new()
                .set_title(backcord_iced_kit::i18n::tr("Save attachment"))
                .set_file_name(name)
                .save_file()
                .await
                .map(|file| file.path().to_owned())
        },
        move |path| Message::Image(Event::Saved(item.clone(), index, path)),
    )
}

/// Save All Attachments: asks for a folder and saves every file of the
/// message there, each under its own name, numbered where two would meet
/// or one is already there.
pub fn save_all(item: String, state: &AppState) -> Task<Message> {
    if state.preview {
        return Task::none();
    }
    let names: Vec<String> = state
        .message(&item)
        .map(|message| {
            message
                .attachments
                .iter()
                .map(|attachment| suggested_name(&attachment.name))
                .collect()
        })
        .unwrap_or_default();
    if names.is_empty() {
        return Task::none();
    }
    Task::perform(
        async move {
            let folder = crate::file_dialog::new()
                .set_title(backcord_iced_kit::i18n::tr("Save all attachments in"))
                .pick_folder()
                .await?;
            let folder = folder.path().to_owned();
            Some(
                spread_names(&names, |name| folder.join(name).exists())
                    .into_iter()
                    .map(|name| folder.join(name))
                    .enumerate()
                    .collect::<Vec<_>>(),
            )
        },
        move |files| match files {
            Some(files) => Message::Image(Event::SavedAll(item, files)),
            None => Message::Nothing,
        },
    )
}

/// Each name once: a name met before, or `taken`, gets " (2)", " (3)"…
/// before its extension.
fn spread_names(names: &[String], taken: impl Fn(&str) -> bool) -> Vec<String> {
    let mut used: Vec<String> = Vec::with_capacity(names.len());
    for name in names {
        let (stem, extension) = match name.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
            _ => (name.as_str(), String::new()),
        };
        let mut candidate = name.clone();
        let mut number = 2;
        // Windows takes `È.png` and `è.png` for one file.
        while used
            .iter()
            .any(|seen| seen.to_lowercase() == candidate.to_lowercase())
            || taken(&candidate)
        {
            candidate = format!("{stem} ({number}){extension}");
            number += 1;
        }
        used.push(candidate);
    }
    used
}

/// Reverse Image Search's engines, as its submenu lists them: the name and
/// the address the picture's own goes after.
pub const IMAGE_SEARCHES: [(&str, &str); 4] = [
    ("Google Lens", "https://lens.google.com/uploadbyurl?url="),
    (
        "Bing",
        "https://www.bing.com/images/search?view=detailv2&iss=sbi&q=imgurl:",
    ),
    (
        "Yandex",
        "https://yandex.com/images/search?rpt=imageview&url=",
    ),
    ("TinEye", "https://tineye.com/search?url="),
];

/// The page that searches the picture at `link` with the engine at
/// `engine` of `IMAGE_SEARCHES`.
pub fn image_search(engine: u8, link: &str) -> Option<String> {
    let (_, address) = IMAGE_SEARCHES.get(usize::from(engine))?;
    let mut encoded = String::with_capacity(link.len() * 3);
    for byte in link.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    Some(format!("{address}{encoded}"))
}

/// The picture being viewed, over everything.
pub fn view<'a>(viewed: &'a Viewed, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View {
        s: &viewed.size,
        zoom: viewed.zoom,
        pick: viewed.small_tools_pick,
        showing: &viewed.showing,
        cx,
    }
    .view()
}

/// The size kept and what the viewer reads, as its parts draw them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Option<(String, usize, Size)>,
    zoom: Zoom,
    pick: crate::small_tools::Pick,
    showing: &'a RefCell<Option<Showing>>,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    /// The picture being viewed, over everything.
    fn view(self) -> Option<Element<'a, Message>> {
        *self.showing.borrow_mut() = None;
        let state = self.cx.state;
        let viewer = state.viewer.as_ref()?;
        let message = state.message(&viewer.item)?;
        let attachment = message.attachments.get(viewer.index)?;
        let loaded = viewer.pictures.get(&viewer.index);
        let full = full_picture(viewer);
        let note = match loaded {
            Some(Some(Err(error))) => *error,
            Some(None) => backcord_iced_kit::i18n::tr("Loading the full image..."),
            _ => "",
        };
        let natural = natural_of(self.s, viewer, attachment);
        let fitted = fitted(natural, self.cx.look.window);
        let shown = full.or(attachment.preview.as_ref());
        let zoomed = self.zoom.level > 1.0;
        // Zoomed, the picture already loaded is drawn larger, the room
        // around it its own; fitted, it's drawn as everywhere else, with
        // the wheel and a click over it to zoom.
        let still = shown
            .filter(|picture| picture.width > 0 && picture.height > 0)
            .filter(|_| zoomed);
        let (picture, size): (Element<'a, Message>, Size) = match still {
            Some(picture) => {
                let pictures = self.cx.pictures;
                let still = pictures
                    .previews
                    .borrow_mut()
                    .get(picture, crate::pictures::shared);
                // Zoomed back out, the fitted picture shows again at once:
                // drawn from this one until its copy at the fitted size
                // comes, and a moving one at the frame it was at.
                pictures.fitter.borrow_mut().drew(picture, false, &still);
                let room = backcord_iced_kit::viewer::room(self.cx.look.window);
                // Image Lens: its lens over the picture, with Alt held.
                let lens =
                    crate::image_extras::lens(&self.cx.layout.prefs).filter(|_| !self.pick.on);
                let zoomed = if self.cx.plays && picture.animation.is_some() {
                    // It plays on, larger, from the frame it was at.
                    let at = drawn_at(fitted, self.zoom, room);
                    let moving = pictures.players.zoomed(picture, room, at).cut();
                    *self.showing.borrow_mut() = Some(moving.showing());
                    stack![
                        moving.still(Some(still.clone())),
                        self.wheel(None, fitted, room).live()
                    ]
                    .into()
                } else {
                    pictures.players.keep(picture);
                    self.zoomed(Some(still.clone()), fitted, room)
                };
                let picture = match lens {
                    Some((zoom, size)) => stack![
                        zoomed,
                        crate::image_lens::Lens::new(
                            still,
                            Size::new(
                                fitted.width * self.zoom.level,
                                fitted.height * self.zoom.level
                            ),
                            self.zoom.pan,
                            room,
                            zoom,
                            size,
                        )
                        .showing(self.showing.borrow().clone())
                    ]
                    .into(),
                    None => zoomed,
                };
                (picture, room)
            }
            None => {
                let shot = self.cx.shot(Shot {
                    fit: Fit::Contain,
                    ground: false,
                    ..Shot::new(shown, fitted)
                });
                if self.cx.plays
                    && let Some(picture) = shown
                    && picture.animation.is_some()
                    && picture.width > 0
                    && picture.height > 0
                {
                    let at = crate::media::contained((picture.width, picture.height), fitted);
                    let players = &self.cx.pictures.players;
                    *self.showing.borrow_mut() = Some(players.showing(picture, at));
                }
                let picture = match shown {
                    Some(picture) => {
                        let mut layers = stack![shot, self.zoomed(None, fitted, fitted)];
                        // Image Lens: its lens over the picture, with Alt held.
                        if let Some((zoom, size)) = crate::image_extras::lens(&self.cx.layout.prefs)
                            && !self.pick.on
                            && picture.width > 0
                            && picture.height > 0
                        {
                            let handle = self
                                .cx
                                .pictures
                                .previews
                                .borrow_mut()
                                .get(picture, crate::pictures::shared);
                            layers = layers.push(
                                crate::image_lens::Lens::new(
                                    handle,
                                    fitted,
                                    Vector::ZERO,
                                    fitted,
                                    zoom,
                                    size,
                                )
                                .showing(self.showing.borrow().clone()),
                            );
                        }
                        layers.into()
                    }
                    None => shot,
                };
                (picture, fitted)
            }
        };
        // It opens out of where it was pressed in its message.
        let (window, pressed) = (self.cx.look.window, self.cx.pressed.get());
        let part = |at: f32, room: f32, side: f32| {
            (0.5 + (at - room / 2.0) / side.max(1.0)).clamp(-1.0, 2.0)
        };
        let picture: Element<'a, Message> = crate::widgets::motion::grow_from(
            picture,
            part(pressed.x, window.width, size.width),
            part(pressed.y, window.height, size.height),
        );
        // Closed, it goes back into its place there; one stepped to since, or
        // opened from elsewhere, only fades.
        let back = ghost::pressed_place(pressed).map_or(Leave::Fade, Leave::Into);
        let key = crate::widgets::motion::key(&(&viewer.item, viewer.index));
        let picture = ghost::leaves_apart(picture, "viewed", key, back);
        let (item, index) = (viewer.item.clone(), viewer.index);
        let picture = RightPress::new(picture, move |_| {
            Message::Image(Event::Menu(item.clone(), index, false))
        });
        let images = open_images(self.cx, message);
        let place = images.iter().position(|index| *index == viewer.index);
        let zoom_button = |icon: Icon, label: &'static str, event: Event| -> Element<'a, Message> {
            self.cx
                .look
                .face_button(
                    self.cx.look.glyph(icon, 20, Color::WHITE),
                    32.0,
                    backcord_iced_kit::i18n::tr(label),
                    Message::Image(event),
                )
                .below()
                .into()
        };
        let mut buttons: Vec<Element<'a, Message>> = vec![
            zoom_button(Icon::ZoomOut, "Zoom Out", Event::ZoomOut),
            zoom_button(Icon::ZoomIn, "Zoom In", Event::ZoomIn),
        ];
        // Image Colour Picker's eyedropper, lit while picking.
        if crate::small_tools::picker(&self.cx.layout.prefs) {
            let ink = if self.pick.on {
                self.cx.look.theme.link
            } else {
                Color::WHITE
            };
            buttons.insert(
                0,
                self.cx
                    .look
                    .face_button(
                        self.cx.look.glyph(Icon::Eyedropper, 20, ink),
                        32.0,
                        backcord_iced_kit::i18n::tr("Pick Colour"),
                        Message::Image(Event::SmallToolsPick),
                    )
                    .below()
                    .into(),
            );
        }
        // Image Markup: drawn on, for a reply to its message.
        if crate::image_markup::draws_on(state, &self.cx.layout.prefs, &viewer.item, viewer.index) {
            buttons.push(
                self.cx
                    .look
                    .face_button(
                        self.cx.look.glyph(Icon::Pencil, 20, Color::WHITE),
                        32.0,
                        backcord_iced_kit::i18n::tr("Draw and Reply"),
                        crate::image_markup::message(crate::image_markup::Event::Draw(
                            viewer.item.clone(),
                            viewer.index,
                        )),
                    )
                    .below()
                    .into(),
            );
        }
        if !state.preview {
            buttons.push(
                self.cx
                    .look
                    .face_button(
                        self.cx.look.glyph(Icon::Download, 20, Color::WHITE),
                        32.0,
                        backcord_iced_kit::i18n::tr("Save"),
                        Message::Image(Event::Save(viewer.item.clone(), viewer.index)),
                    )
                    .below()
                    .into(),
            );
        }
        buttons.push(
            self.cx
                .look
                .face_button(
                    self.cx.look.glyph(Icon::X, 20, Color::WHITE),
                    32.0,
                    backcord_iced_kit::i18n::tr("Close"),
                    Message::Image(Event::Close),
                )
                .below()
                .into(),
        );
        let name = backcord_core::security::shown_name(&attachment.name).into_owned();
        let mut shown =
            Viewer::new(GROUND, picture, size, Message::Image(Event::Close)).title(name, buttons);
        if images.len() > 1
            && let Some(place) = place
        {
            shown = shown
                .subtitle(format!("{} / {}", place + 1, images.len()))
                .over(self.step_buttons());
        }
        if !note.is_empty() {
            shown = shown.over(
                container(
                    container(
                        text(backcord_iced_kit::i18n::t(note))
                            .size(14)
                            .color(NOTE_INK),
                    )
                    .padding([0, 12])
                    .height(32)
                    .align_y(Alignment::Center)
                    .style(|_| rounded(crate::style::SMOKE, 6)),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(Padding::ZERO.bottom(20))
                .align_x(Alignment::Center)
                .align_y(Alignment::End),
            );
        }
        // Picking: what a click does, then the colour it copied.
        if self.pick.on {
            let mut chip = row![].spacing(8).align_y(Alignment::Center);
            let words = match self.pick.picked {
                Some(colour) => {
                    let ink = Color::from_rgb8(colour[0], colour[1], colour[2]);
                    chip = chip.push(
                        container(Space::new())
                            .width(16)
                            .height(16)
                            .style(move |_| rounded(ink, 4)),
                    );
                    backcord_iced_kit::i18n::t(format!(
                        "{} copied",
                        crate::small_tools::hex(colour)
                    ))
                }
                None => {
                    backcord_iced_kit::i18n::tr("Click a point of the picture to copy its colour")
                        .to_owned()
                }
            };
            chip = chip.push(text(words).size(14).color(NOTE_INK));
            shown = shown.over(
                container(
                    container(chip)
                        .padding([0, 12])
                        .height(32)
                        .align_y(Alignment::Center)
                        .style(|_| rounded(crate::style::SMOKE, 6)),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(Padding::ZERO.bottom(60))
                .align_x(Alignment::Center)
                .align_y(Alignment::End),
            );
        }
        Some(shown.view(self.cx.look))
    }

    /// What takes the wheel, clicks and drags over the picture, drawing it
    /// zoomed when given `still`, in a box `size` across.
    fn zoomed(
        self,
        still: Option<iced::advanced::image::Handle>,
        fitted: Size,
        size: Size,
    ) -> Element<'a, Message> {
        self.wheel(still, fitted, size).into()
    }

    fn wheel(
        self,
        still: Option<iced::advanced::image::Handle>,
        fitted: Size,
        size: Size,
    ) -> Zoomed<'a, Message> {
        Zoomed::new(
            still,
            fitted,
            size,
            self.zoom.level,
            self.zoom.pan,
            |notches, at| Message::Image(Event::Wheel(notches, at)),
            |at| Message::Image(Event::ZoomClick(at)),
            |pan| Message::Image(Event::Pan(pan)),
        )
    }

    /// The round buttons either side that step to the previous and next
    /// picture.
    fn step_buttons(self) -> Element<'a, Message> {
        let step = |icon: Icon, label: &'static str, by: isize| {
            let face = crate::widgets::press::key_button(
                label,
                self.cx.look.theme.text,
                STEP / 2.0,
                Some(Message::Image(Event::Step(by))),
                button(self.cx.look.glyph(icon, 28, Color::WHITE).boxed(STEP))
                    .padding(0)
                    .width(STEP)
                    .height(STEP)
                    .on_press(Message::Image(Event::Step(by)))
                    .style(crate::controls::lit_style(
                        Some(STEP_GROUND),
                        STEP_LIT,
                        STEP / 2.0,
                    )),
            );
            iced::widget::tooltip(
                face,
                crate::controls::tip(self.cx.look.theme, label),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6)
        };
        container(
            row![
                step(
                    Icon::ChevronLeft,
                    backcord_iced_kit::i18n::tr("Previous picture"),
                    -1
                ),
                Space::new().width(Length::Fill),
                step(
                    Icon::ChevronRight,
                    backcord_iced_kit::i18n::tr("Next picture"),
                    1
                )
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding([0.0, STEP_GAP])
        .align_y(Alignment::Center)
        .into()
    }
}

/// The address of the message `item`'s attachment `index`; empty for none.
fn attachment_link(state: &AppState, item: &str, index: usize) -> std::sync::Arc<str> {
    state
        .message(item)
        .and_then(|message| message.attachments.get(index))
        .and_then(|attachment| attachment.url.clone())
        .unwrap_or_default()
}

/// The viewed picture at its viewing size, once it's come.
fn full_picture(
    viewer: &backcord_core::application::Viewer,
) -> Option<&std::sync::Arc<backcord_core::chat::Picture>> {
    match viewer.pictures.get(&viewer.index) {
        Some(Some(Ok(picture))) => Some(picture),
        _ => None,
    }
}

/// The viewed picture's size before it's fitted: `kept`, the size the
/// viewer opened at, else what's known of it.
fn natural_of(
    kept: &Option<(String, usize, Size)>,
    viewer: &backcord_core::application::Viewer,
    attachment: &Attachment,
) -> Size {
    kept.as_ref()
        .filter(|(item, index, _)| *item == viewer.item && *index == viewer.index)
        .map(|(_, _, size)| *size)
        .unwrap_or_else(|| {
            let full = full_picture(viewer).map(|picture| (picture.width, picture.height));
            natural_size(full, attachment)
        })
}

/// A message's menu for one of its pictures or videos, at the pointer:
/// in the timeline, its rows and then these; in the viewer or a video
/// full screen, these.
pub(crate) fn media_menu(app: &mut App, item: String, index: usize, video: bool) -> Task<Message> {
    let at = app.pressed.get();
    let preview = app.client.state().preview;
    let link = attachment_link(app.client.state(), &item, index);
    let mut rows = media_rows(index, video, preview, !link.is_empty());
    crate::small_tools::pick_row(&app.layout.prefs, &mut rows, index, video);
    crate::compose_extras::save_row(app, &mut rows, index, video);
    crate::reply_extras::media_row(app, &mut rows, &item, index);
    crate::outside_services::ocr_row(&app.layout.prefs, &mut rows, index, video);
    crate::image_compare::rows(app, &mut rows, &item, index, video);
    crate::image_markup::media_row(app, &mut rows, &item, index);
    crate::picker::gif_tags::media_row(app, &mut rows, &item, index);
    // A picture a click uncovered goes back under its cover.
    if !video
        && app.client.state().viewer.is_none()
        && app
            .timeline
            .revealed
            .contains(&crate::message::reveal_key(&item, index))
    {
        rows.push(
            MenuRow::new(
                MenuAct::CoverMedia,
                backcord_iced_kit::i18n::tr("Hide Again"),
                Icon::EyeOff,
            )
            .key(index.to_string()),
        );
    }
    if app.client.state().viewer.is_some() || app.playback.clip_full {
        if rows.is_empty() {
            return Task::none();
        }
        app.win.menu = Some(Menu {
            item: Some(item),
            ..Menu::new(at, rows).folding("media")
        });
        crate::menu_folds::refold(app);
        return iced::widget::operation::focus(crate::app::NOBODY);
    }
    // A picture or video of one of several messages picked opens the
    // menu of them all, as a click on their text does.
    if let Some(task) = crate::timeline::picks::open_if_picked(app, &item, at) {
        return task;
    }
    // In the timeline, or the thread beside, the message's own rows
    // come first.
    let Some(row) = crate::timeline::row_of(app, &item) else {
        return Task::none();
    };
    let task = crate::menus::open_menu(app, row, at);
    // A message with no rows of its own still offers the picture's.
    if app.win.menu.is_none() && !rows.is_empty() {
        app.win.menu = Some(Menu {
            item: Some(item),
            ..Menu::new(at, rows)
        });
        return iced::widget::operation::focus(crate::app::NOBODY);
    }
    if let Some(menu) = &mut app.win.menu {
        let mut extra = rows.into_iter();
        if let Some(first) = extra.next() {
            // Before Delete and Copy Message ID.
            let at = menu
                .rows
                .iter()
                .position(|row| row.separated)
                .unwrap_or(menu.rows.len());
            let mut inserted = vec![MenuRow {
                separated: true,
                ..first
            }];
            inserted.extend(extra);
            menu.rows.splice(at..at, inserted);
        }
    }
    crate::menu_folds::refold(app);
    task
}

/// What a media row of a menu does to the message `item`'s attachment
/// `index`.
pub fn media_act(app: &mut App, act: MenuAct, item: String, index: usize) -> Task<Message> {
    let link = attachment_link(app.client.state(), &item, index);
    let focus = crate::composer::refocus(app);
    match act {
        MenuAct::CopyImage => Task::batch([focus, app.image_event(Event::Copy(item, index))]),
        MenuAct::SaveMedia => Task::batch([focus, save(item, index, app.client.state())]),
        MenuAct::SetAsAvatar | MenuAct::SetAsBanner => {
            app.client.dispatch(Action::SetPictureFrom {
                item,
                index,
                kind: if act == MenuAct::SetAsAvatar {
                    backcord_core::chat::ProfilePicture::Avatar
                } else {
                    backcord_core::chat::ProfilePicture::Banner
                },
            });
            Task::batch([focus, app.sync()])
        }
        MenuAct::CoverMedia => {
            app.timeline
                .revealed
                .remove(&crate::message::reveal_key(&item, index));
            focus
        }
        MenuAct::CopyMediaLink => {
            Task::batch([focus, crate::links::use_link(app, &link, LinkUse::Copy)])
        }
        MenuAct::OpenMediaLink => {
            Task::batch([focus, crate::links::use_link(app, &link, LinkUse::Open)])
        }
        MenuAct::SearchImage(engine) => Task::batch([
            focus,
            crate::links::use_link(app, &link, LinkUse::Search(engine)),
        ]),
        // Image Text (OCR): the picture's text, read and copied.
        MenuAct::OutsideServicesReadText => {
            Task::batch([focus, crate::outside_services::ocr_start(app, &item, index)])
        }
        // Image Compare: the first picture, or the one compared with it.
        MenuAct::ImageComparePick => {
            Task::batch([focus, crate::image_compare::pick(app, &item, index)])
        }
        MenuAct::ImageCompareWith => {
            Task::batch([focus, crate::image_compare::with(app, &item, index)])
        }
        // Image Markup: drawn on, for a reply to its message.
        MenuAct::DrawAndReply => Task::batch([
            focus,
            crate::image_markup::update(app, crate::image_markup::Event::Draw(item, index)),
        ]),
        // Image Colour Picker: the viewer, opened if it isn't, picking.
        MenuAct::SmallToolsPickColour => {
            let open = if app.client.state().viewer.is_none() {
                app.image_event(Event::Open(item, index))
            } else {
                Task::none()
            };
            app.viewer.small_tools_pick = crate::small_tools::Pick {
                on: true,
                picked: None,
            };
            Task::batch([focus, open])
        }
        _ => focus,
    }
}

/// The rows a picture's or video's menu adds: Copy Image (a picture with an
/// address), Save, Copy Link and Open Link (with one), each carrying the
/// attachment's place.
pub fn media_rows(index: usize, video: bool, preview: bool, link: bool) -> Vec<MenuRow> {
    let key = index.to_string();
    let mut rows = Vec::new();
    let row = |act, label, icon| MenuRow::new(act, label, icon).key(key.clone());
    if link && !video && !preview {
        rows.push(row(
            MenuAct::CopyImage,
            backcord_iced_kit::i18n::tr("Copy Image"),
            Icon::Image,
        ));
    }
    if !preview {
        rows.push(row(
            MenuAct::SaveMedia,
            if video {
                backcord_iced_kit::i18n::tr("Save Video")
            } else {
                backcord_iced_kit::i18n::tr("Save Image")
            },
            Icon::Download,
        ));
    }
    // Fast PFP: a picture as the avatar or the banner.
    if link && !video && !preview && backcord_core::extras::fast_pfp() {
        rows.push(row(
            MenuAct::SetAsAvatar,
            backcord_iced_kit::i18n::tr("Set as Avatar"),
            Icon::User,
        ));
        rows.push(row(
            MenuAct::SetAsBanner,
            backcord_iced_kit::i18n::tr("Set as Banner"),
            Icon::Image,
        ));
    }
    if link {
        rows.push(row(
            MenuAct::CopyMediaLink,
            backcord_iced_kit::i18n::tr("Copy Link"),
            Icon::Chain,
        ));
        rows.push(row(
            MenuAct::OpenMediaLink,
            backcord_iced_kit::i18n::tr("Open Link"),
            Icon::Link,
        ));
        if !video && !preview && backcord_core::extras::reverse_image_search() {
            let engines = IMAGE_SEARCHES
                .iter()
                .enumerate()
                .map(|(engine, (name, _))| {
                    MenuRow::plain(MenuAct::SearchImage(engine as u8), *name).key(key.clone())
                })
                .collect();
            rows.push(MenuRow {
                submenu: engines,
                ..row(
                    MenuAct::SearchImage(0),
                    backcord_iced_kit::i18n::tr("Search Image"),
                    Icon::Search,
                )
            });
        }
    }
    rows
}

/// Where a picture `fitted` across, zoomed, is drawn in its room, as
/// [`Zoomed`] draws one.
fn drawn_at(fitted: Size, zoom: Zoom, room: Size) -> Rectangle {
    let drawn = Size::new(fitted.width * zoom.level, fitted.height * zoom.level);
    let pan = held_pan(zoom.pan, drawn, room);
    Rectangle::new(
        iced::Point::new(
            ((room.width - drawn.width) / 2.0 + pan.x).round(),
            ((room.height - drawn.height) / 2.0 + pan.y).round(),
        ),
        drawn,
    )
}

/// A picture `natural` across shrunk to fit a window `window` across, beside
/// the bars, keeping its shape, as it shows unzoomed.
fn fitted(natural: Size, window: Size) -> Size {
    let room = Size::new(
        (window.width - SIDES).max(1.0),
        (window.height - ENDS).max(1.0),
    );
    let scale = 1f32
        .min(room.width / natural.width)
        .min(room.height / natural.height);
    Size::new(
        (natural.width * scale).round().max(1.0),
        (natural.height * scale).round().max(1.0),
    )
}

/// A picture's full size where it's known, else the size its full picture
/// is fetched at, else its preview's.
fn natural_size(full: Option<(u32, u32)>, attachment: &Attachment) -> Size {
    let known = attachment
        .dimensions
        .map(|(width, height)| fit(width, height));
    // On a sharp display its full picture comes with more pixels than it
    // shows at; Original Images shows it at as many as it has.
    let sharper = known.filter(|known| {
        !backcord_core::extras::original_images()
            && full.is_some_and(|full| {
                full.0 >= known.0 && full.1 >= known.1 && crate::animated::same_shape(full, *known)
            })
    });
    let (width, height) = sharper
        .or(full)
        .or(known)
        .or_else(|| {
            attachment
                .preview
                .as_ref()
                .map(|preview| (preview.width, preview.height))
        })
        .unwrap_or((1, 1));
    Size::new(width.max(1) as f32, height.max(1) as f32)
}

/// The size the core fetches a picture at for viewing: shrunk to fit the
/// core's viewing size.
fn fit(width: u32, height: u32) -> (u32, u32) {
    use backcord_core::chat::{VIEW_HEIGHT, VIEW_WIDTH};
    let scale = f64::min(
        1.0,
        f64::min(
            f64::from(VIEW_WIDTH) / f64::from(width.max(1)),
            f64::from(VIEW_HEIGHT) / f64::from(height.max(1)),
        ),
    );
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// The name a saved file is offered under: the file's own name without a
/// folder, made safe as every saved file's is
/// ([`backcord_core::saved_files::safe_name`]), so a sender can't choose the
/// folder, hide the file or reverse how its extension reads.
pub fn suggested_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    backcord_core::saved_files::safe_name(name, "attachment")
}

#[cfg(test)]
mod tests {
    #[test]
    fn saved_files_get_their_own_names_and_searches_carry_the_picture() {
        let names = [
            "cat.png",
            "cat.png",
            "CAT.PNG",
            "notes",
            "notes",
            "taken.txt",
        ]
        .map(String::from);
        assert_eq!(
            super::spread_names(&names, |name| name == "taken.txt"),
            [
                "cat.png",
                "cat (2).png",
                "CAT (3).PNG",
                "notes",
                "notes (2)",
                "taken (2).txt"
            ]
        );
        let accents = ["È.png", "è.png"].map(String::from);
        assert_eq!(
            super::spread_names(&accents, |_| false),
            ["È.png", "è (2).png"]
        );
        assert_eq!(
            super::image_search(3, "https://cdn.x/a b.png?ex=1&hm=2").as_deref(),
            Some("https://tineye.com/search?url=https%3A%2F%2Fcdn.x%2Fa%20b.png%3Fex%3D1%26hm%3D2")
        );
        assert_eq!(super::image_search(9, "x"), None);
    }

    use super::*;

    #[test]
    fn a_saved_files_name_keeps_only_its_own_safe_name() {
        assert_eq!(suggested_name("../../etc/passwd"), "passwd");
        assert_eq!(suggested_name(".hidden"), "hidden");
        assert_eq!(suggested_name("cat\u{202e}gnp.exe"), "catgnp.exe");
        assert_eq!(suggested_name(""), "attachment");
        assert_eq!(suggested_name("..\\..\\evil.bat"), "evil.bat");
        assert_eq!(suggested_name("aux.png"), "_aux.png");
    }

    #[test]
    fn a_picture_menu_offers_what_its_address_allows() {
        let labels = |rows: Vec<MenuRow>| -> Vec<String> {
            rows.into_iter().map(|row| row.label.into_owned()).collect()
        };
        assert_eq!(
            labels(media_rows(0, false, false, true)),
            ["Copy Image", "Save Image", "Copy Link", "Open Link"]
        );
        assert_eq!(
            labels(media_rows(0, true, false, true)),
            ["Save Video", "Copy Link", "Open Link"]
        );
        assert_eq!(labels(media_rows(0, false, false, false)), ["Save Image"]);
        assert_eq!(
            labels(media_rows(0, false, true, true)),
            ["Copy Link", "Open Link"]
        );
    }
}
