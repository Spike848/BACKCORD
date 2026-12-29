//! What this account's live stream shows in place of the whole of what's
//! shared: paused on a still picture, or a part of it, larger, for who
//! watches. Its lines in the stream's menu, and what they do; the worker's
//! side is `backcord_core`'s `stream_worker/showing.rs`.

use std::{path::PathBuf, sync::Arc};

use backcord_core::{
    application::Action,
    stream_worker::{Corner, Still, View},
    voice::{Command, SharePhase},
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{Element, Task};

use super::{popups::popup_row, stage};
use crate::{
    app::{App, Message},
    controls::Check,
    layout::{Voice, store},
    pictures::Icon,
};

#[derive(Clone, Debug)]
pub enum Event {
    /// Paused, or going on.
    Pause(bool),
    /// Pausing leaves the stream's sound going, or stops it too.
    Heard(bool),
    /// A picture to show while paused, from this computer.
    Pick,
    Picked(Option<PathBuf>),
    /// The plain card again.
    Plain,
    /// The part viewers see; none for the whole, the wheel this window's own
    /// again.
    View(Option<View>),
    /// It pauses by itself while the PC is locked, or no more.
    Locks(bool),
    /// This account's camera shows over it while it's on, or no more; in
    /// which corner, and how tall, in percent of the picture.
    Camera(bool),
    CameraCorner(Corner),
    CameraSize(u8),
}

/// How tall the camera may be over the stream, in percent of it.
const CAMERA_SIZES: [(u8, &str); 3] = [(15, "Small"), (25, "Medium##size"), (35, "Large")];

/// What a paused stream shows, as chosen.
fn still(voice: &Voice) -> Still {
    Still {
        picture: voice.stream_pause_picture.as_ref().map(PathBuf::from),
        heard: voice.stream_pause_heard,
    }
}

/// Windows was locked, or no longer is: a stream that was on pauses, where
/// that's chosen, and goes on after, unless it was paused or let go on by
/// hand meanwhile.
pub fn locked(app: &mut App, locked: bool) -> Task<Message> {
    let ours = app.call.lock_paused.take();
    let sharing = app.client.state().voice.sharing.as_ref();
    let Some(sharing) = sharing else {
        return Task::none();
    };
    let of = Arc::downgrade(&sharing.frames);
    if locked {
        if ours.is_some_and(|ours| ours.ptr_eq(&of)) {
            app.call.lock_paused = Some(of);
            return Task::none();
        }
        if !app.layout.voice.stream_pause_locked || sharing.showing.paused {
            return Task::none();
        }
        let paused = update(app, Event::Pause(true));
        app.call.lock_paused = Some(of);
        return paused;
    }
    if ours.is_some_and(|ours| ours.ptr_eq(&of)) {
        return update(app, Event::Pause(false));
    }
    Task::none()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let showing = app
        .client
        .state()
        .voice
        .sharing
        .as_ref()
        .map(|sharing| sharing.showing);
    let command = match event {
        Event::Pause(on) => {
            app.call.lock_paused = None;
            Command::PauseStream(on.then(|| still(&app.layout.voice)))
        }
        Event::Locks(on) => {
            app.layout.voice.stream_pause_locked = on;
            store(app.client.root(), "stream_pause_locked", on);
            return Task::none();
        }
        Event::Camera(_) | Event::CameraCorner(_) | Event::CameraSize(_) => {
            let root = app.client.root().to_owned();
            let voice = &mut app.layout.voice;
            match event {
                Event::Camera(on) => {
                    voice.stream_camera = on;
                    store(&root, "stream_camera", on);
                }
                Event::CameraCorner(corner) => {
                    voice.stream_camera_corner = Some(corner);
                    store(&root, "stream_camera_corner", corner);
                }
                Event::CameraSize(percent) => {
                    voice.stream_camera_size = Some(percent);
                    store(&root, "stream_camera_size", percent);
                }
                _ => {}
            }
            // The call's loop takes it up.
            backcord_core::stream_camera::choose(voice.stream_inset());
            return Task::none();
        }
        Event::Pick => {
            return Task::perform(
                async {
                    crate::file_dialog::new()
                        .set_title(tr("Picture while paused"))
                        .add_filter(tr("Images"), &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
                        .pick_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                |chosen| Message::Call(super::Event::OnAir(Event::Picked(chosen))),
            );
        }
        Event::Picked(None) => return Task::none(),
        // While it's paused, what's chosen shows at once.
        Event::Heard(on) => {
            app.layout.voice.stream_pause_heard = on;
            store(app.client.root(), "stream_pause_heard", on);
            if !showing.is_some_and(|showing| showing.paused) {
                return Task::none();
            }
            Command::PauseStream(Some(still(&app.layout.voice)))
        }
        Event::Picked(Some(_)) | Event::Plain => {
            let picture = match event {
                Event::Picked(path) => path.map(|path| path.to_string_lossy().into_owned()),
                _ => None,
            };
            store(app.client.root(), "stream_pause_picture", &picture);
            app.layout.voice.stream_pause_picture = picture;
            if !showing.is_some_and(|showing| showing.paused) {
                return Task::none();
            }
            Command::PauseStream(Some(still(&app.layout.voice)))
        }
        Event::View(view) => {
            // This window's own zoom would show another part than theirs.
            app.video.zoom_to(stage::OWN_SCREEN, 1.0, (0.0, 0.0));
            Command::StreamView(view)
        }
    };
    if showing.is_none() {
        return Task::none();
    }
    app.client.dispatch(Action::Voice(command));
    app.sync()
}

/// The stream menu's lines for them, while live.
pub fn rows<'a>(ctx: crate::ctx::Ctx<'a>) -> Vec<Element<'a, Message>> {
    let Some(sharing) = ctx.state.voice.sharing.as_ref() else {
        return Vec::new();
    };
    let press = |event: Event| Some(Message::Call(super::Event::OnAir(event)));
    let voice = &ctx.layout.voice;
    let (paused, heard) = (sharing.showing.paused, voice.stream_pause_heard);
    let near = sharing.showing.view.is_some();
    let picture = voice.stream_pause_picture.as_deref();
    let named = picture
        .and_then(|path| std::path::Path::new(path).file_name())
        .map(|name| name.to_string_lossy());
    let mut rows = vec![
        popup_row(
            ctx,
            tr("Pause stream"),
            Some(tr("Viewers see a still picture, nothing of what you share").into()),
            None,
            Check::Box(paused),
            press(Event::Pause(!paused)),
        ),
        popup_row(
            ctx,
            tr("Pause its sound too"),
            Some(tr("The stream's sound alone: your microphone stays as it is").into()),
            None,
            Check::Box(!heard),
            press(Event::Heard(!heard)),
        ),
        popup_row(
            ctx,
            tr("Picture while paused"),
            Some(named.unwrap_or_else(|| tr("A plain card with a pause sign").into())),
            Some(Icon::ImagePlus),
            Check::None,
            press(Event::Pick),
        ),
    ];
    if picture.is_some() {
        rows.push(popup_row(
            ctx,
            tr("Use the plain card"),
            None,
            None,
            Check::None,
            press(Event::Plain),
        ));
    }
    rows.push(popup_row(
        ctx,
        tr("Zoom for viewers"),
        Some(tr("Turn the wheel over your stream and drag it: they see that part").into()),
        None,
        Check::Box(near),
        press(Event::View((!near).then_some(View::WHOLE))),
    ));
    let hidden = ctx.call.areas.count();
    let words = if hidden == 0 {
        tr("Draw boxes over a password or an address: they go out blurred").into()
    } else {
        tf("Hidden parts: {}", &[hidden.to_string()]).into()
    };
    let showing = sharing.showing;
    let shows =
        sharing.phase == SharePhase::Live && !(sharing.blurred || showing.paused || showing.board);
    let open = super::Event::Areas(stage::areas::Event::Open(true));
    rows.push(popup_row(
        ctx,
        tr("Hide parts of the stream"),
        Some(words),
        Some(Icon::EyeOff),
        Check::None,
        shows.then_some(Message::Call(open)),
    ));
    // Only Windows says when it's locked.
    if cfg!(any(windows, test)) {
        let locks = voice.stream_pause_locked;
        rows.push(popup_row(
            ctx,
            tr("Pause while the PC is locked"),
            Some(tr("It goes on by itself once you're back").into()),
            None,
            Check::Box(locks),
            press(Event::Locks(!locks)),
        ));
    }
    rows
}

/// The camera menu's lines for the camera over the stream: whether, and
/// where. They never turn the camera on.
pub fn camera_rows<'a>(ctx: crate::ctx::Ctx<'a>) -> Vec<Element<'a, Message>> {
    if !stage::can_share(ctx) && ctx.state.voice.sharing.is_none() {
        return Vec::new();
    }
    let press = |event: Event| Some(Message::Call(super::Event::OnAir(event)));
    let voice = &ctx.layout.voice;
    let on = voice.stream_camera;
    let mut rows = vec![popup_row(
        ctx,
        tr("Show over my stream"),
        Some(tr("While your camera is on, who watches your stream sees it in a corner").into()),
        None,
        Check::Box(on),
        press(Event::Camera(!on)),
    )];
    if !on {
        return rows;
    }
    // A press takes the next one.
    let corner = voice.stream_camera_corner.unwrap_or_default();
    let (named, next) = match corner {
        Corner::TopLeft => ("Top left", Corner::TopRight),
        Corner::TopRight => ("Top right", Corner::BottomRight),
        Corner::BottomRight => ("Bottom right", Corner::BottomLeft),
        Corner::BottomLeft => ("Bottom left", Corner::TopLeft),
    };
    rows.push(popup_row(
        ctx,
        tr("Corner"),
        Some(tr(named).into()),
        None,
        Check::None,
        press(Event::CameraCorner(next)),
    ));
    let size = voice
        .stream_camera_size
        .unwrap_or(crate::layout::CAMERA_SIZE);
    let at = CAMERA_SIZES
        .iter()
        .position(|(percent, _)| *percent >= size)
        .unwrap_or(CAMERA_SIZES.len() - 1);
    let next = CAMERA_SIZES[(at + 1) % CAMERA_SIZES.len()].0;
    rows.push(popup_row(
        ctx,
        tr("Size"),
        Some(tr(CAMERA_SIZES[at].1).into()),
        None,
        Check::None,
        press(Event::CameraSize(next)),
    ));
    rows
}

/// What this account's own tile says of them, over its corner.
pub fn said(showing: backcord_core::voice::StreamShowing) -> Option<String> {
    if showing.paused {
        return Some(tr("Stream paused").to_owned());
    }
    showing.view.map(|view| {
        if view.zoom > 1.0 {
            let times = format!("{:.1}", view.zoom);
            backcord_iced_kit::i18n::t(format!("Viewers see it {times}× larger"))
        } else {
            tr("Viewers see all of it").to_owned()
        }
    })
}
