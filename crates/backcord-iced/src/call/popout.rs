//! A stream watched or someone's camera popped out of the call into a
//! window of its own, as Discord's Pop Out Stream and Pop Out User: the
//! desktop's own window, moved and resized as any, which can float above
//! other apps (Stay on Top), its video fitted in it. Closing it, or Return
//! to BACKCORD, gives the tile back to the call alone. As many at once as
//! are watched, each in its own window.

use iced::{
    Alignment, Background, Color, Element, Length, Size, Task, gradient,
    widget::{Space, container, row, stack, text},
    window,
};

use super::{Event, flight};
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

/// A window popped out, while it's open.
pub struct Popout {
    pub id: window::Id,
    /// The video it shows: `stream:` and the streamer's id, or a
    /// participant's id for their camera.
    pub key: String,
    /// It floats above other windows.
    pub on_top: bool,
    /// Its size in the app's units, as last told.
    pub size: Size,
    /// Where its window is, as last told, on a desktop that says
    /// (`video_windows`).
    pub at: Option<[i32; 2]>,
    /// Its display's scale factor, once told: it may be on another display
    /// than BACKCORD's window.
    pub scale: Option<f32>,
    /// It's meant to be over its whole screen, it is (`flight`), and its
    /// window has the screen.
    pub full: bool,
    pub over: bool,
    pub taken: bool,
    /// On its way there or back, and the way it went there.
    pub flight: Option<flight::Flying>,
    pub path: Option<backcord_iced_kit::widgets::flight::Path>,
    /// Its window's size before it took the screen.
    pub before: Option<Size>,
    /// Its window is in front, with the keys.
    pub focused: bool,
}

impl Popout {
    /// Where its window is among the others: on top as chosen, and over the
    /// whole screen only while it's in front, so another app can come over
    /// it.
    pub fn level(&self) -> window::Level {
        if self.on_top || self.taken && self.focused {
            window::Level::AlwaysOnTop
        } else {
            window::Level::Normal
        }
    }

    /// Its window's own size, the one it goes back to while it has the
    /// screen or is on its way.
    pub fn own_size(&self) -> Size {
        self.before
            .filter(|_| self.taken || self.flight.is_some())
            .unwrap_or(self.size)
    }
}

/// Pops `key`'s video out into its own window; one already out comes to the
/// front.
pub fn pop_out(app: &mut App, key: String) -> Task<Message> {
    let (size, at) = kept(app).map_or((FIRST, None), |(size, at)| (size, Some(at)));
    pop_out_at(app, key, size, at)
}

/// Where the last one was left, for the first of those out: another beside
/// it goes where the desktop puts a new window, rather than right over it.
fn kept(app: &App) -> Option<(Size, [i32; 2])> {
    let places = app
        .layout
        .video_windows
        .filter(|_| app.call.popouts.is_empty())?;
    crate::video_windows::opens(app, places.popout, LEAST)
}

/// [`pop_out`], its window of `size` and `at` a place, if it has one: the
/// one it had, made again.
pub(crate) fn pop_out_at(
    app: &mut App,
    key: String,
    size: Size,
    at: Option<[i32; 2]>,
) -> Task<Message> {
    // Minimized, a window has no size.
    let size = if size.width < 1.0 || size.height < 1.0 {
        FIRST
    } else {
        size
    };
    if let Some(popout) = app.call.popouts.iter().find(|popout| popout.key == key) {
        return Task::batch([
            window::minimize(popout.id, false),
            window::gain_focus(popout.id),
        ]);
    }
    let mut settings = app.window_settings();
    settings.size = size;
    settings.min_size = Some(LEAST);
    // One with a place shows once it's there, and one that comes softly once
    // its place is covered.
    settings.visible = crate::video_windows::made_visible(at);
    settings.decorations = true;
    settings.position = if at.is_none() && app.call.popouts.is_empty() {
        window::Position::Centered
    } else {
        window::Position::Default
    };
    let (id, opened) = window::open(settings);
    tracing::info!(key, "a video popped out");
    app.call.popouts.push(Popout {
        id,
        key,
        on_top: false,
        size,
        at,
        scale: None,
        full: false,
        over: false,
        taken: false,
        flight: None,
        path: None,
        before: None,
        focused: false,
    });
    crate::call::stage::place_videos(app);
    app.hide_opened(opened)
        .chain(crate::video_windows::shows(id, at))
        .chain(App::read_scale(id))
        .chain(crate::video_windows::settles(id, false))
}

/// The popped out window `id` closes and its video is back in the call
/// alone.
pub fn pop_in(app: &mut App, id: window::Id) -> Task<Message> {
    if !is_popout(app, id) {
        return Task::none();
    }
    closed(app, id);
    crate::video_windows::goes(id)
}

/// The popped out window `id`.
fn found(app: &App, id: window::Id) -> Option<&Popout> {
    app.call.popouts.iter().find(|popout| popout.id == id)
}

/// Whether `id` is a popped out window.
pub fn is_popout(app: &App, id: window::Id) -> bool {
    found(app, id).is_some()
}

/// The desktop closed it: nothing to close.
pub fn closed(app: &mut App, id: window::Id) {
    if is_popout(app, id) {
        app.call.popouts.retain(|popout| popout.id != id);
        // Closed on its way, no frame of it lifts the still picture.
        crate::desktop::desktop().lift_curtain();
        crate::call::stage::place_videos(app);
    }
}

/// It took another size.
pub fn resized(app: &mut App, id: window::Id, size: Size) {
    let popout = app.call.popouts.iter_mut().find(|popout| popout.id == id);
    if let Some(popout) = popout
        && popout.size != size
    {
        popout.size = size;
        crate::call::stage::place_videos(app);
    }
}

/// It opened on a display of this scale factor, or moved to one.
pub fn rescaled(app: &mut App, id: window::Id, scale: f32) {
    let popout = app.call.popouts.iter_mut().find(|popout| popout.id == id);
    if let Some(popout) = popout
        && popout.scale != Some(scale)
    {
        popout.scale = Some(scale);
        crate::call::stage::place_videos(app);
    }
}

/// Stay on Top, or Remove From Top: it floats above other apps' windows, or
/// takes its turn among them.
pub fn stay_on_top(app: &mut App, id: window::Id, on: bool) -> Task<Message> {
    let popout = app.call.popouts.iter_mut().find(|popout| popout.id == id);
    let Some(popout) = popout else {
        return Task::none();
    };
    popout.on_top = on;
    window::set_level(id, popout.level())
}

/// Its window came in front, or another did.
pub fn focused(app: &mut App, id: window::Id, focused: bool) -> Task<Message> {
    let popout = app.call.popouts.iter_mut().find(|popout| popout.id == id);
    let Some(popout) = popout else {
        return Task::none();
    };
    popout.focused = focused;
    if popout.taken {
        window::set_level(id, popout.level())
    } else {
        Task::none()
    }
}

/// It goes over its whole screen, or back into its window.
pub fn fill(app: &mut App, id: window::Id, on: bool) {
    let popout = app.call.popouts.iter_mut().find(|popout| popout.id == id);
    if let Some(popout) = popout {
        popout.full = on;
    }
}

/// The one over its whole screen with the keys, if any, which Escape brings
/// back.
pub fn filled(app: &App) -> Option<window::Id> {
    let mut popouts = app.call.popouts.iter();
    let popout = popouts.find(|popout| popout.full && popout.focused)?;
    Some(popout.id)
}

/// After the call changed: a video gone (the stream ended or is no longer
/// watched, its camera off, the call over) takes its window with it.
pub fn popout_sync(app: &mut App) -> Task<Message> {
    let gone: Vec<window::Id> = app
        .call
        .popouts
        .iter()
        .filter(|popout| source(app, &popout.key).is_none())
        .map(|popout| popout.id)
        .collect();
    Task::batch(gone.into_iter().map(|id| pop_in(app, id)))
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
            // Turned off here (Disable Video), it isn't made.
            .filter(|person| {
                person.local || !crate::call::popups::person::video_hidden(app, &person.person)
            })
            .map(|person| person.user.clone()),
    }
}

/// The size in pixels of the window `key`'s video is popped out into, for
/// the video made for it.
pub fn pixels(app: &App, key: &str) -> Option<(u32, u32)> {
    let popout = app.call.popouts.iter().find(|popout| popout.key == key)?;
    let scale = app.scale_in(popout.scale);
    Some((
        (popout.size.width * scale).round() as u32,
        (popout.size.height * scale).round() as u32,
    ))
}

/// The popped out window `id`'s title.
pub fn title(app: &App, id: window::Id) -> String {
    let name = found(app, id)
        .and_then(|popout| source(app, &popout.key))
        .unwrap_or_default();
    format!("{name} - BACKCORD")
}

/// The popped out window `id`: its video fitted in black, and under the pointer
/// its name over a shade, Stay on Top (or Remove From Top), Move to other
/// monitor with two of them, Full screen and Return to BACKCORD. A double click takes it over the whole screen, or
/// back.
pub fn popout_view(app: &App, id: window::Id) -> Element<'_, Message> {
    let Some(popout) = found(app, id) else {
        return Space::new().into();
    };
    let name = source(app, &popout.key).unwrap_or_default();
    let content = crate::call::stage::frame_in(
        app,
        &popout.key,
        None,
        None,
        true,
        app.scale_in(popout.scale),
    )
    .unwrap_or_else(|| {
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
    let (full_icon, full_label) = if popout.full {
        (
            Icon::Minimize,
            backcord_iced_kit::i18n::tr("Exit full screen"),
        )
    } else {
        (Icon::Maximize, backcord_iced_kit::i18n::tr("Full screen"))
    };
    let fill = Message::Call(Event::PopoutFull(id, !popout.full));
    let other = crate::video_windows::to_other(id)
        .filter(|_| !popout.full)
        .map(|other| {
            let label = backcord_iced_kit::i18n::tr("Move to other monitor");
            tile::glass_button(app.look(), Icon::Monitor, label, other)
        });
    let bar = container(
        row![
            container(
                crate::elide::elide(name)
                    .size(14)
                    .font(BOLD)
                    .color(Color::WHITE)
            )
            .width(Length::Fill)
            .clip(true),
            tile::glass_button(
                app.look(),
                top_icon,
                top_label,
                Message::Call(Event::PopoutOnTop(id, top)),
            ),
            other,
            tile::glass_button(app.look(), full_icon, full_label, fill.clone()),
            tile::glass_button(
                app.look(),
                Icon::X,
                backcord_iced_kit::i18n::tr("Return to BACKCORD"),
                Message::Call(Event::PopIn(id)),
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
    let flying = popout.flight.as_ref();
    let over =
        backcord_iced_kit::widgets::flight::controls(over, flying.map(|flying| &flying.flight));
    let screen = stack![iced::widget::mouse_area(Hover::new(base, over)).on_double_click(fill)]
        .width(Length::Fill)
        .height(Length::Fill);
    let look = backcord_iced_kit::widgets::flight::Look {
        room: popout.size,
        fill: Color::BLACK,
        behind: Color::BLACK,
        fades: false,
        // No window of BACKCORD's behind it, only what the desktop shows.
        bare: true,
    };
    flight::whole(flying, flight::flies(flying, screen, look))
}
