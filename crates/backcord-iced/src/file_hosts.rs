//! External Upload, in Plugins: the composer's + offers Upload to Catbox
//! or Litterbox (`backcord_discord::file_hosts`), which uploads the chosen
//! file and writes its link in the message. One upload at a time; the
//! notice says how it went.

use std::path::PathBuf;

use backcord_core::backcord_discord::file_hosts::{CustomHost, HOSTS, upload, upload_custom};
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::app::{App, Message};

#[derive(Clone, Debug)]
pub enum Event {
    /// The file dialog; the file chosen, for the conversation it was opened
    /// in.
    Choose,
    Chosen(String, Option<PathBuf>),
    Done(String, Result<String, String>),
}

fn message(event: Event) -> Message {
    Message::FileHost(event)
}

/// The host chosen in Settings, by its place in `HOSTS`; one past them
/// is the user's own host ([`custom`]).
pub fn host(prefs: &crate::layout::Prefs) -> usize {
    prefs.file_host.unwrap_or(0).min(HOSTS.len())
}

/// The user's own host, as Settings has it.
pub fn custom(prefs: &crate::layout::Prefs) -> CustomHost {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    CustomHost {
        url: text(&prefs.file_host_url),
        token: text(&prefs.file_host_token),
        field: text(&prefs.file_host_field),
        link: prefs
            .file_host_link
            .clone()
            .unwrap_or_else(|| backcord_core::backcord_discord::file_hosts::CUSTOM_LINK.to_owned()),
    }
}

/// The chosen host's name: its own, or the own host's domain.
pub fn host_name(prefs: &crate::layout::Prefs) -> String {
    match HOSTS.get(host(prefs)) {
        Some((name, _, _)) => (*name).to_owned(),
        None => {
            let url = prefs.file_host_url.as_deref().unwrap_or_default();
            let domain = url
                .split("://")
                .nth(1)
                .and_then(|rest| rest.split('/').next())
                .filter(|domain| !domain.is_empty());
            domain.map_or_else(|| tr("your own host").to_owned(), str::to_owned)
        }
    }
}

/// What the + says, with the host's name.
pub fn label(prefs: &crate::layout::Prefs) -> String {
    t(format!("Upload to {}", host_name(prefs)))
}

/// Uploads the file at `path` to the host chosen, `own` if it's one's own,
/// as Security's Image Metadata and Anonymous File Names have it.
async fn send(own: Option<CustomHost>, host: usize, path: PathBuf) -> Result<String, String> {
    let copy = crate::uploads::outgoing(path).await?;
    match own {
        Some(own) => upload_custom(&own, &copy.path, &copy.name).await,
        None => upload(host, &copy.path, &copy.name).await,
    }
}

fn say(app: &mut App, notice: String) {
    app.client.app.state.notice = Some(notice);
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Choose => {
            if app.file_host_uploading.is_some() {
                say(app, tr("An upload is already going.").to_owned());
                return app.sync();
            }
            let title = label(&app.layout.prefs);
            // The link goes in this conversation's draft, wherever the
            // window is once the file is chosen.
            let room = app.client.state().selected.clone().unwrap_or_default();
            Task::perform(
                async move {
                    rfd::AsyncFileDialog::new()
                        .set_title(title)
                        .pick_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                move |path| message(Event::Chosen(room, path)),
            )
        }
        Event::Chosen(_, None) => Task::none(),
        Event::Chosen(room, Some(path)) => {
            if !app.layout.prefs.file_hosts.unwrap_or(false) || app.file_host_uploading.is_some() {
                return Task::none();
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let host = host(&app.layout.prefs);
            let own = (host == HOSTS.len()).then(|| custom(&app.layout.prefs));
            app.file_host_uploading = Some(room);
            say(
                app,
                t(format!(
                    "Uploading {name} to {}…",
                    host_name(&app.layout.prefs)
                )),
            );
            Task::batch([
                app.sync(),
                Task::perform(send(own, host, path), move |result| {
                    message(Event::Done(name, result))
                }),
            ])
        }
        Event::Done(name, result) => {
            let room = app.file_host_uploading.take();
            let here = room
                .is_some_and(|room| app.client.state().selected.as_deref() == Some(room.as_str()));
            match result {
                Ok(link) if !here => {
                    // Another conversation's draft is open: the link would
                    // go in the wrong message, so it's copied instead.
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
                        t(format!("{name} is uploaded; its link is in your message.")),
                    );
                }
                Err(why) => say(app, t(format!("{name} didn't upload: {why}"))),
            }
            app.sync()
        }
    }
}
