//! Discord's "Ready to video chat?", before the camera goes on in a call
//! (its buttons, its menu, its keybind): the camera's preview, which
//! camera, Always preview video, and Turn On Camera. The preview's camera
//! is let go before the call's opens.

use backcord_core::{application::Action, camera::Preview, picture::Feed, voice::Command};
use iced::{
    Alignment, Color, Element, Length, Task,
    widget::{Space, column, container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind},
    dialog::dialog,
    fonts::BOLD,
    form,
    pictures::Icon,
};

/// The preview's key among the window's video sources.
pub const KEY: &str = "camera:call-preview";

/// The dialog's width, and its preview's: 16:9 within its padding.
const WIDTH: f32 = 480.0;
const PADDING: f32 = 20.0;

/// The camera filming for the preview, or that couldn't start.
#[derive(Default)]
pub struct CameraPreview {
    camera: Option<(Preview, Feed)>,
    /// The camera's list is open.
    choosing: bool,
}

impl CameraPreview {
    /// The preview's pictures, for the window's video sources.
    pub fn feed(&self) -> Option<&Feed> {
        self.camera.as_ref().map(|(_, feed)| feed)
    }

    /// Its camera is still opening.
    pub fn opening(&self) -> bool {
        self.camera
            .as_ref()
            .is_some_and(|(camera, _)| camera.opening())
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Turn On Camera, or Cancel.
    Confirm,
    Cancel,
    /// Always preview video, on or off.
    Always(bool),
    /// The camera's list opened or closed, and a camera chosen from it.
    Choosing,
    Choose(usize),
}

/// Whether turning the camera on asks first: Always preview video, on
/// unless turned off.
pub fn asks(app: &App) -> bool {
    app.layout.voice.camera_preview.unwrap_or(true)
}

/// Whether the dialog shows: open, in a call.
pub fn view_open(app: &App) -> bool {
    app.call.camera_preview.is_some() && app.client.state().voice.active()
}

/// Opens the dialog, its camera filming.
pub fn open(app: &mut App) {
    // The cameras to choose from, listed as it opens.
    app.client.dispatch(Action::Voice(Command::Devices));
    let mut preview = CameraPreview::default();
    let camera = app.client.state().voice.camera.clone();
    film(app, &mut preview, camera);
    app.call.camera_preview = Some(preview);
    crate::call::stage::place_videos(app);
}

/// Starts `camera`, or the first, for the preview, at the size it shows.
fn film(app: &App, preview: &mut CameraPreview, camera: Option<String>) {
    preview.camera = None;
    let scale = app.device_scale();
    let width = WIDTH - 2.0 * PADDING;
    let feed = Feed::new();
    feed.show_at(Some((
        (width * scale).round() as u32,
        (width * 9.0 / 16.0 * scale).round() as u32,
    )));
    let camera = Preview::open(camera, Box::new(feed.sink()));
    preview.camera = Some((camera, feed));
}

/// Closes it, letting its camera go.
pub fn close(app: &mut App) {
    if app.call.camera_preview.take().is_some() {
        crate::call::stage::place_videos(app);
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Cancel => close(app),
        // The preview's camera goes before the call's opens.
        Event::Confirm => {
            close(app);
            app.client.dispatch(Action::Voice(Command::Video(true)));
            return app.sync();
        }
        Event::Always(on) => {
            app.layout.voice.camera_preview = Some(on);
            crate::layout::store(app.client.root(), "camera_preview", on);
        }
        Event::Choosing => {
            if let Some(preview) = &mut app.call.camera_preview {
                preview.choosing = !preview.choosing;
            }
        }
        Event::Choose(index) => {
            let Some(mut preview) = app.call.camera_preview.take() else {
                return Task::none();
            };
            preview.choosing = false;
            let cameras = &app.client.state().voice.cameras;
            if let Some(id) = cameras.get(index).map(|device| device.id.clone()) {
                app.client
                    .dispatch(Action::Voice(Command::Camera(id.clone())));
                // `film` lets the one filming go before the next opens. The
                // one just chosen: the call says it has it only later.
                film(app, &mut preview, Some(id));
            }
            app.call.camera_preview = Some(preview);
            crate::call::stage::place_videos(app);
            return app.sync();
        }
    }
    Task::none()
}

fn message(event: Event) -> Message {
    Message::Call(crate::call::Event::CameraPreview(event))
}

/// The dialog, while it's open in a call.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let preview = app
        .call
        .camera_preview
        .as_ref()
        .filter(|_| view_open(app))?;
    let state = app.client.state();
    let theme = &app.theme;
    let grey = crate::tile::NOTE;
    let picture = crate::call::stage::frame(app, KEY, None, None).unwrap_or_else(|| {
        let failed = preview
            .camera
            .as_ref()
            .and_then(|(camera, _)| camera.failed());
        let note = if let Some(why) = failed {
            backcord_iced_kit::i18n::t(why)
        } else if preview.camera.is_some() {
            backcord_iced_kit::i18n::tr("Starting your camera...").into()
        } else {
            backcord_iced_kit::i18n::tr("Your camera is off.").into()
        };
        column![
            app.look().glyph(Icon::Video, 30, grey),
            text(note).size(14).color(grey).center(),
        ]
        .spacing(10)
        .padding(12)
        .align_x(Alignment::Center)
        .into()
    });
    let width = WIDTH.min(app.window.width - 48.0);
    let inner = width - 2.0 * PADDING;
    let picture = container(picture)
        .center_x(inner)
        .height(inner * 9.0 / 16.0)
        .align_y(Alignment::Center)
        .clip(true)
        .style(|_| crate::style::rounded(Color::BLACK, 8));
    let (cameras, chosen) =
        crate::call::device_rows(&state.voice.cameras, state.voice.camera.as_deref());
    let always = asks(app);
    let body = column![
        text(backcord_iced_kit::i18n::tr("Ready to video chat?"))
            .size(20)
            .font(BOLD)
            .color(theme.text),
        picture,
        // Which camera, once they're listed.
        (!cameras.is_empty()).then(|| column![
            text(backcord_iced_kit::i18n::tr("Camera"))
                .size(14)
                .font(BOLD)
                .color(theme.secondary),
            form::dropdown(
                cameras,
                chosen,
                preview.choosing,
                message(Event::Choosing),
                |index| message(Event::Choose(index)),
            )
            .view(app.look()),
        ]
        .spacing(8)),
        form::switch(
            backcord_iced_kit::i18n::tr("Always preview video"),
            always,
            Some(message(Event::Always(!always))),
        )
        .description(backcord_iced_kit::i18n::tr(
            "Pops up preview modal every time you turn on video",
        ))
        .view(app.look()),
    ];
    let foot = row![
        Space::new().width(Length::Fill),
        Element::from(controls::action(
            theme,
            backcord_iced_kit::i18n::tr("Cancel"),
            Kind::Ghost,
            Some(message(Event::Cancel)),
        )),
        Element::from(controls::action(
            theme,
            backcord_iced_kit::i18n::tr("Turn On Camera"),
            Kind::Primary,
            Some(message(Event::Confirm)),
        )),
    ]
    .spacing(8);
    // The picture is taller than a small window leaves it.
    let body = crate::dialog::footed(body, foot, 16.0, PADDING);
    Some(dialog(theme, body, width, message(Event::Cancel)))
}
