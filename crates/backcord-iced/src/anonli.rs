//! Anon.li Drop, in Settings › Security: the composer's + offers Upload
//! with Anon.li Drop, which uploads the chosen file encrypted end to end
//! (`backcord_discord::anonli`) and writes its link in the message, the key
//! after its `#`. One upload at a time; the notice says how it went.

use std::path::PathBuf;

use backcord_core::backcord_discord::anonli;
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::app::{App, Message};

#[derive(Clone, Debug)]
pub enum Event {
    /// The file dialog; the file chosen, for the conversation it was opened
    /// in.
    Choose,
    Chosen(String, Option<PathBuf>),
    /// The upload ended: the file's name, and its link or why not.
    Done(String, Result<String, String>),
}

fn message(event: Event) -> Message {
    Message::AnonLi(event)
}

/// Whether Anon.li Drop is on with a key, so the + offers it.
pub fn ready(prefs: &crate::layout::Prefs) -> bool {
    prefs.anonli.unwrap_or(false)
        && prefs
            .anonli_api_key
            .as_deref()
            .is_some_and(anonli::valid_key)
}

/// The days a drop lasts, as Settings chose them.
pub fn days(prefs: &crate::layout::Prefs) -> u8 {
    anonli::EXPIRY_DAYS[prefs
        .anonli_days
        .unwrap_or(0)
        .min(anonli::EXPIRY_DAYS.len() - 1)]
}

/// Uploads the file at `path`, as Security's Image Metadata and Anonymous
/// File Names have it.
async fn send(key: String, path: PathBuf, days: u8) -> Result<String, String> {
    let copy = crate::uploads::outgoing(path).await?;
    anonli::upload(&key, &copy.path, &copy.name, days, 0).await
}

fn say(app: &mut App, notice: String) {
    app.client.app.state.notice = Some(notice);
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Choose => {
            if app.anonli_uploading.is_some() {
                say(app, tr("An Anon.li upload is already going.").to_owned());
                return app.sync();
            }
            // The link goes in this conversation's draft, wherever the
            // window is once the file is chosen.
            let room = app.client.state().selected.clone().unwrap_or_default();
            Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title(tr("Upload with Anon.li Drop"))
                        .pick_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                move |path| message(Event::Chosen(room, path)),
            )
        }
        Event::Chosen(_, None) => Task::none(),
        Event::Chosen(room, Some(path)) => {
            if !ready(&app.layout.prefs) || app.anonli_uploading.is_some() {
                return Task::none();
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            app.anonli_uploading = Some(room);
            say(app, t(format!("Uploading {name} to Anon.li…")));
            let key = app.layout.prefs.anonli_api_key.clone().unwrap_or_default();
            let days = days(&app.layout.prefs);
            Task::batch([
                app.sync(),
                Task::perform(send(key, path, days), move |result| {
                    message(Event::Done(name, result))
                }),
            ])
        }
        Event::Done(name, result) => {
            let room = app.anonli_uploading.take();
            let here = room
                .is_some_and(|room| app.client.state().selected.as_deref() == Some(room.as_str()));
            match result {
                Ok(link) if !here => {
                    // Another conversation's draft is open: the link, which
                    // has the file's key, would go in the wrong message, so
                    // it's copied instead.
                    say(
                        app,
                        t(format!(
                            "{name} is uploaded; you'd left its conversation, so its link is copied: {link}"
                        )),
                    );
                    return Task::batch([iced::clipboard::write(link), app.sync()]);
                }
                Ok(link) => {
                    crate::composer::insert(
                        app,
                        crate::composer::Writing::Draft,
                        &format!("{link} "),
                    );
                    say(
                        app,
                        t(format!(
                            "{name} is on Anon.li; its link is in your message."
                        )),
                    );
                }
                Err(why) => say(app, t(format!("{name} didn't upload to Anon.li: {why}"))),
            }
            app.sync()
        }
    }
}
