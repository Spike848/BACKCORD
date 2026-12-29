//! Picture in Picture, in Plugins: the message's video playing goes in a
//! small window of its own that floats above other apps, and keeps playing
//! while BACKCORD is minimized. A click on it plays or pauses it; Return
//! to BACKCORD, or closing it, puts the video back in its cell. Another
//! channel opened stops the video, and takes the window with it.

use backcord_core::{application::Action, chat::VideoCommand};
use iced::{
    Color, Element, Length, Size, Task,
    widget::{Space, container, mouse_area, row, stack, text},
    window,
};

use crate::{
    app::{App, Message},
    playback::Clip,
    video::Video,
};

const FIRST: Size = Size::new(480.0, 270.0);
const LEAST: Size = Size::new(192.0, 108.0);

/// The window, while it's open.
pub struct Pip {
    pub id: window::Id,
    pub size: Size,
    /// Its display's scale factor, once told.
    pub scale: Option<f32>,
}

/// The window's pixels to the app's units.
fn scale(app: &App) -> f32 {
    app.scale_in(app.playback.pip.as_ref().and_then(|pip| pip.scale))
}

/// The pixels a window of `size` shows frames at.
pub(crate) fn pixels(app: &App, size: Size) -> (u32, u32) {
    let scale = scale(app);
    (
        ((size.width * scale).round() as u32).max(1),
        ((size.height * scale).round() as u32).max(1),
    )
}

/// Opens the window for the video playing; one open comes to the front.
pub fn open(app: &mut App) -> Task<Message> {
    if !backcord_core::extras::picture_in_picture() || app.client.state().video.is_none() {
        return Task::none();
    }
    if let Some(pip) = &app.playback.pip {
        return Task::batch([window::minimize(pip.id, false), window::gain_focus(pip.id)]);
    }
    let mut settings = app.window_settings();
    let places = app.layout.video_windows.unwrap_or_default();
    let kept = crate::video_windows::opens(app, places.pip, LEAST);
    let (first, at) = kept.map_or((FIRST, None), |(size, at)| (size, Some(at)));
    settings.size = first;
    settings.min_size = Some(LEAST);
    // With a place it shows once it's there, and softly once its place is
    // covered, by a picture it goes on top of only after.
    settings.visible = crate::video_windows::made_visible(at);
    settings.decorations = true;
    if !crate::video_windows::softly() {
        settings.level = window::Level::AlwaysOnTop;
    }
    settings.position = window::Position::Centered;
    let (id, opened) = window::open(settings);
    app.playback.pip = Some(Pip {
        id,
        size: first,
        scale: None,
    });
    app.playback.clip_full = false;
    let (width, height) = pixels(app, first);
    app.client
        .dispatch(Action::Video(VideoCommand::Size { width, height }));
    let opened = app
        .hide_opened(opened)
        .chain(crate::video_windows::shows(id, at))
        .chain(App::read_scale(id))
        .chain(crate::video_windows::settles(id, true));
    Task::batch([opened, app.sync()])
}

/// Closes it: the video goes back to its cell.
pub fn close(app: &mut App) -> Task<Message> {
    let Some(pip) = app.playback.pip.take() else {
        return Task::none();
    };
    back_in_cell(app);
    Task::batch([crate::video_windows::goes(pip.id), app.sync()])
}

fn back_in_cell(app: &mut App) {
    if app.client.state().video.is_some() {
        let (width, height) = app.playback.clip_cell;
        app.client
            .dispatch(Action::Video(VideoCommand::Size { width, height }));
    }
    // Its cell is out of sight: it pauses, as when the window was hidden.
    if !app.window_shows() {
        crate::playback::hide(app);
    }
}

pub fn is_pip(app: &App, id: window::Id) -> bool {
    app.playback.pip.as_ref().is_some_and(|pip| pip.id == id)
}

/// The desktop closed it.
pub fn closed(app: &mut App, id: window::Id) {
    if is_pip(app, id) {
        app.playback.pip = None;
        back_in_cell(app);
    }
}

/// It took another size: the frames are made at it.
pub fn resized(app: &mut App, size: Size) {
    if let Some(pip) = &mut app.playback.pip
        && pip.size != size
    {
        pip.size = size;
        let (width, height) = pixels(app, size);
        app.client
            .dispatch(Action::Video(VideoCommand::Size { width, height }));
    }
}

/// It opened on a display of this scale factor, or moved to one.
pub fn rescaled(app: &mut App, scale: f32) {
    if let Some(pip) = &mut app.playback.pip
        && pip.scale != Some(scale)
    {
        pip.scale = Some(scale);
        let size = pip.size;
        let (width, height) = pixels(app, size);
        app.client
            .dispatch(Action::Video(VideoCommand::Size { width, height }));
    }
}

/// The video stopped (another channel, or it was closed): the window goes.
pub fn sync(app: &mut App) -> Task<Message> {
    if app.playback.pip.is_some() && app.client.state().video.is_none() {
        return close(app);
    }
    Task::none()
}

pub fn title() -> String {
    format!(
        "{} - BACKCORD",
        backcord_iced_kit::i18n::tr("Picture in Picture")
    )
}

/// The window: the video fitted on black, a click plays or pauses it, and
/// Return to BACKCORD along the bottom.
pub fn view(app: &App) -> Element<'_, Message> {
    let state = app.client.state();
    let Some(video) = state.video.as_ref() else {
        return Space::new().into();
    };
    let source = format!("clip:{}/{}", video.item, video.index);
    let picture: Element<'_, Message> = if let Some(why) = &video.error {
        crate::playback::problem(why)
    } else if app.video.has(&source) {
        Video::new(&app.video, source, Color::BLACK)
            .scale(scale(app))
            .into()
    } else {
        container(
            text(backcord_iced_kit::i18n::tr("Loading..."))
                .size(14)
                .color(Color::WHITE),
        )
        .center(Length::Fill)
        .into()
    };
    let paused = if video.playing || video.error.is_some() {
        ""
    } else {
        backcord_iced_kit::i18n::tr("Paused")
    };
    let pill = |words: &'static str, message: Message| {
        mouse_area(
            container(text(words).size(12).color(Color::WHITE))
                .padding([4, 10])
                .style(|_| crate::style::rounded(crate::playback::CLIP_SHADE, 6)),
        )
        .on_press(message)
        .interaction(iced::mouse::Interaction::Pointer)
    };
    let other = app
        .playback
        .pip
        .as_ref()
        .and_then(|pip| crate::video_windows::to_other(pip.id))
        .map(|other| pill(backcord_iced_kit::i18n::tr("Move to other monitor"), other));
    let bar = container(
        row![
            text(paused)
                .size(12)
                .color(Color::WHITE)
                .width(Length::Fill),
            other,
            pill(
                backcord_iced_kit::i18n::tr("Return to BACKCORD"),
                Message::Clip(Clip::Pip(false)),
            ),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center),
    )
    .padding(8)
    .width(Length::Fill)
    .height(Length::Fill)
    .align_y(iced::Alignment::End);
    mouse_area(
        container(stack![container(picture).center(Length::Fill), bar])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| crate::style::fill(Color::BLACK)),
    )
    .on_press(Message::Clip(Clip::Toggle))
    .into()
}
