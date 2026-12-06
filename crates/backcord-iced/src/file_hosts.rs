//! External Upload, in Plugins: the composer's + offers Upload to Catbox
//! or Litterbox (`backcord_discord::file_hosts`), which uploads the chosen
//! file and writes its link in the message. One upload at a time; the
//! notice says how it went.

use std::path::PathBuf;

use backcord_core::backcord_discord::file_hosts::{HOSTS, upload};
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::app::{App, Message};

#[derive(Clone, Debug)]
pub enum Event {
    Choose,
    Chosen(Option<PathBuf>),
    Done(String, Result<String, String>),
}

fn message(event: Event) -> Message {
    Message::FileHost(event)
}

/// The host chosen in Settings, by its place in `HOSTS`.
pub fn host(prefs: &crate::layout::Prefs) -> usize {
    prefs.file_host.unwrap_or(0).min(HOSTS.len() - 1)
}

/// What the + says, with the host's name.
pub fn label(prefs: &crate::layout::Prefs) -> String {
    t(format!("Upload to {}", HOSTS[host(prefs)].0))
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
            Task::perform(
                async move {
                    rfd::AsyncFileDialog::new()
                        .set_title(title)
                        .pick_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                |path| message(Event::Chosen(path)),
            )
        }
        Event::Chosen(None) => Task::none(),
        Event::Chosen(Some(path)) => {
            if !app.layout.prefs.file_hosts.unwrap_or(false) || app.file_host_uploading.is_some() {
                return Task::none();
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let host = host(&app.layout.prefs);
            app.file_host_uploading = Some(name.clone());
            say(app, t(format!("Uploading {name} to {}…", HOSTS[host].0)));
            Task::batch([
                app.sync(),
                Task::perform(async move { upload(host, &path).await }, move |result| {
                    message(Event::Done(name, result))
                }),
            ])
        }
        Event::Done(name, result) => {
            app.file_host_uploading = None;
            match result {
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
