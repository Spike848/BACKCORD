//! A stream watched or someone's camera popped out of the call into a
//! window of its own, as Discord's Pop Out Stream and Pop Out User: the
//! desktop's own window, moved and resized as any, which can float above
//! other apps (Stay on Top), its video fitted in it. Closing it, or Return
//! to BACKCORD, gives the tile back to the call alone. One at a time: a
//! second pops the first back in.

use iced::{
    Alignment, Background, Color, Element, Length, Size, Task, gradient,
    widget::{Space, container, row, stack, text},
    window,
};

use super::Event;
use crate::{
    app::{App, Message},
    fonts::BOLD,
    pictures::Icon,
    tile::{self, NOTE},
    widgets::Hover,
};

/// The window's first size, a 16:9 picture, and its least.
const FIRST: Size = Size::new(640.0, 360.0);
const LEAST: Size = Size::new(256.0, 144.0);

/// The window popped out, while it's open.
pub struct Popout {
    pub id: window::Id,
    /// The video it shows: `stream:` and the streamer's id, or a
    /// participant's id for their camera.
    pub key: String,
    /// It floats above other windows.
    pub on_top: bool,
    /// Its size in the app's units, as last told.
    pub size: Size,
}

/// Pops `key`'s video out into its own window; one already out comes to the
/// front, and another popped out goes back in first.
pub fn pop_out(app: &mut App, key: String) -> Task<Message> {
    let mut tasks = Vec::new();
    if let Some(popout) = &app.call.popout {
        if popout.key == key {
            return window::gain_focus(popout.id);
        }
        tasks.push(pop_in(app));
    }
    let mut settings = app.window_settings();
    settings.size = FIRST;
    settings.min_size = Some(LEAST);
    settings.visible = true;
    settings.decorations = true;
    settings.position = window::Position::Centered;
    let (id, opened) = window::open(settings);
    tracing::info!(key, "a video popped out");
    app.call.popout = Some(Popout {
        id,
        key,
        on_top: false,
        size: FIRST,
    });
    crate::call::stage::place_videos(app);
    tasks.push(opened.discard());
    Task::batch(tasks)
}

/// The popped out window closes and its video is back in the call alone.
pub fn pop_in(app: &mut App) -> Task<Message> {
    let Some(popout) = app.call.popout.take() else {
        return Task::none();
    };
    crate::call::stage::place_videos(app);
    window::close(popout.id)
}

/// Whether `id` is the popped out window.
pub fn is_popout(app: &App, id: window::Id) -> bool {
    app.call
        .popout
        .as_ref()
        .is_some_and(|popout| popout.id == id)
}

/// The desktop closed it: nothing to close.
pub fn closed(app: &mut App, id: window::Id) {
    if is_popout(app, id) {
        app.call.popout = None;
        crate::call::stage::place_videos(app);
    }
}

/// It took another size.
pub fn resized(app: &mut App, size: Size) {
    if let Some(popout) = &mut app.call.popout
        && popout.size != size
    {
        popout.size = size;
        crate::call::stage::place_videos(app);
    }
}

/// Stay on Top, or Remove From Top: it floats above other apps' windows, or
/// takes its turn among them.
pub fn stay_on_top(app: &mut App, on: bool) -> Task<Message> {
    let Some(popout) = &mut app.call.popout else {
        return Task::none();
    };
    popout.on_top = on;
    window::set_level(
        popout.id,
        if on {
            window::Level::AlwaysOnTop
        } else {
            window::Level::Normal
        },
    )
}

/// After the call changed: a video gone (the stream ended or is no longer
/// watched, its camera off, the call over) takes its window with it.
pub fn popout_sync(app: &mut App) -> Task<Message> {
    let Some(popout) = &app.call.popout else {
        return Task::none();
    };
    if source(app, &popout.key).is_none() {
        return pop_in(app);
    }
    Task::none()
}

/// What `key` shows, by whose it is: the window's title, while it's there
/// to show.
fn source(app: &App, key: &str) -> Option<String> {
    let voice = &app.client.state().voice;
    if !voice.active() {
        return None;
    }
    match key.strip_prefix("stream:") {
        Some(user) => voice
            .watching
            .iter()
            .find(|watching| watching.user == user)
            .map(|watching| backcord_iced_kit::i18n::t(format!("{}'s screen", watching.name))),
        None => voice
            .participants
            .iter()
            .find(|person| person.id == key && person.video.is_some())
            .map(|person| person.user.clone()),
    }
}

/// Its size in the window's pixels, for the video made for it.
pub fn pixels(app: &App) -> Option<(String, (u32, u32))> {
    let popout = app.call.popout.as_ref()?;
    let scale = app.device_scale();
    Some((
        popout.key.clone(),
        (
            (popout.size.width * scale).round() as u32,
            (popout.size.height * scale).round() as u32,
        ),
    ))
}

/// The popped out window's title.
pub fn title(app: &App) -> String {
    let name = app
        .call
        .popout
        .as_ref()
        .and_then(|popout| source(app, &popout.key))
        .unwrap_or_default();
    format!("{name} - BACKCORD")
}

/// The popped out window: its video fitted in black, and under the pointer
/// its name over a shade, Stay on Top (or Remove From Top) and Return to
/// BACKCORD.
pub fn popout_view(app: &App) -> Element<'_, Message> {
    let Some(popout) = &app.call.popout else {
        return Space::new().into();
    };
    let name = source(app, &popout.key).unwrap_or_default();
    let content = crate::call::stage::frame(app, &popout.key, None, false).unwrap_or_else(|| {
        container(
            text(backcord_iced_kit::i18n::tr("Loading..."))
                .size(14)
                .color(NOTE),
        )
        .center(Length::Fill)
        .into()
    });
    let base = container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .center(Length::Fill)
        .style(|_| crate::style::fill(Color::BLACK));
    let shade = Background::Gradient(
        gradient::Linear::new(0.0)
            .add_stop(0.0, Color::TRANSPARENT)
            .add_stop(1.0, tile::SHADE)
            .into(),
    );
    let (top_icon, top_label, top) = if popout.on_top {
        (
            Icon::PinOff,
            backcord_iced_kit::i18n::tr("Remove From Top"),
            false,
        )
    } else {
        (Icon::Pin, backcord_iced_kit::i18n::tr("Stay on Top"), true)
    };
    let bar = container(
        row![
            container(
                text(name)
                    .size(14)
                    .font(BOLD)
                    .color(Color::WHITE)
                    .wrapping(text::Wrapping::None)
            )
            .width(Length::Fill)
            .clip(true),
            tile::glass_button(
                app.look(),
                top_icon,
                top_label,
                Message::Call(Event::PopoutOnTop(top)),
            ),
            tile::glass_button(
                app.look(),
                Icon::X,
                backcord_iced_kit::i18n::tr("Return to BACKCORD"),
                Message::Call(Event::PopIn),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(8)
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(shade),
        ..Default::default()
    });
    let over = container(bar)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Start);
    stack![Hover::new(base, over)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}
