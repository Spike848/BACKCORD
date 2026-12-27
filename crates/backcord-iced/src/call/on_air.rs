//! What this account's live stream shows in place of the whole of what's
//! shared: paused on a still picture, or a part of it, larger, for who
//! watches. Its lines in the stream's menu, and what they do; the worker's
//! side is `backcord_core`'s `stream_worker/showing.rs`.

use std::path::PathBuf;

use backcord_core::{
    application::Action,
    stream_worker::{Still, View},
    voice::Command,
};
use backcord_iced_kit::i18n::tr;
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
}

/// What a paused stream shows, as chosen.
fn still(voice: &Voice) -> Still {
    Still {
        picture: voice.stream_pause_picture.as_ref().map(PathBuf::from),
        heard: voice.stream_pause_heard,
    }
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
        Event::Pause(on) => Command::PauseStream(on.then(|| still(&app.layout.voice))),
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
