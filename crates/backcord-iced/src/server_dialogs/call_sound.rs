//! Upload a Sound and Edit Sound from the call's soundboard
//! (`state.call_sound`), as Phoenix's: for a new sound the server it goes
//! to, among those this account may add sounds to, and its file; then its
//! name, its emoji and its volume.

use backcord_core::application::{CallSoundInput, SOUND_NAME_LIMIT, SoundInput};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    widget::{container, row},
};

use super::{Event, NARROW, View, message};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    dialog::buttons,
    form,
};

fn input(input: SoundInput) -> Message {
    message(Event::CallSound(CallSoundInput::Form(input)))
}

/// The system's dialog for a sound's file: Discord takes MP3 and Ogg.
pub(super) fn pick_file() -> Task<Message> {
    Task::perform(
        async {
            rfd::AsyncFileDialog::new()
                .set_title(tr("Upload a Sound"))
                .add_filter("MP3, Ogg", &["mp3", "ogg"])
                .pick_file()
                .await
                .map(|file| file.path().to_string_lossy().into_owned())
        },
        |path| match path {
            Some(path) => input(SoundInput::File(path)),
            None => Message::Nothing,
        },
    )
}

impl<'a> View<'a> {
    pub(super) fn call_sound_view(self) -> Option<Element<'a, Message>> {
        let open = self.cx.state.call_sound.as_ref()?;
        let draft = open.page.form.as_ref()?;
        let theme = self.cx.look.theme;
        let ready = !open.page.busy;
        let new = draft.id.is_none();
        let close = input(SoundInput::Close);
        let mut body = vec![
            self.cx.look.dialog_head(
                if new {
                    tr("Upload a Sound")
                } else {
                    tr("Edit Sound")
                }
                .to_owned(),
                close.clone(),
            ),
        ];
        if new {
            let servers = &open.servers;
            let names: Vec<String> = servers
                .iter()
                .map(|id| {
                    self.cx
                        .state
                        .servers
                        .iter()
                        .find(|server| &server.id == id)
                        .map_or_else(|| id.clone(), |server| server.name.clone())
                })
                .collect();
            if names.is_empty() {
                body.push(form::note(theme, tr("No Servers Available")));
            } else {
                let chosen = open
                    .server
                    .as_ref()
                    .and_then(|id| servers.iter().position(|known| known == id));
                let ids = servers.clone();
                let list = form::dropdown(
                    names,
                    chosen,
                    self.s.sound_server_open,
                    message(Event::CallSoundList),
                    move |at| message(Event::CallSound(CallSoundInput::Server(ids[at].clone()))),
                )
                .enabled(ready)
                .view(self.cx.look);
                body.push(form::group([
                    form::heading(theme, tr("Server")),
                    if chosen.is_none() {
                        iced::widget::column![list, form::note(theme, tr("Select a Server"))]
                            .spacing(4)
                            .into()
                    } else {
                        list
                    },
                ]));
            }
            let chosen = draft
                .file
                .as_deref()
                .and_then(|path| std::path::Path::new(path).file_name())
                .map_or_else(
                    || tr("Choose a file").to_owned(),
                    |name| name.to_string_lossy().into_owned(),
                );
            body.push(form::group([
                form::heading(theme, tr("File")),
                row![
                    container(form::note::<Message>(theme, chosen)).width(Length::Fill),
                    action(
                        theme,
                        tr("Browse"),
                        Kind::Plain,
                        ready.then(|| message(Event::PickCallSound)),
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            ]));
        }
        body.push(form::group([
            form::heading(theme, tr("Sound Name")),
            form::entry(theme, "call-sound-name", "", &draft.name)
                .on_input_maybe(ready.then_some(|name: String| {
                    input(SoundInput::Name(
                        name.chars().take(SOUND_NAME_LIMIT).collect(),
                    ))
                }))
                .into(),
        ]));
        body.push(form::group([
            form::heading(theme, tr("Related Emoji")),
            form::entry(theme, "call-sound-emoji", "", &draft.emoji)
                .on_input_maybe(ready.then_some(|emoji: String| input(SoundInput::Emoji(emoji))))
                .into(),
        ]));
        body.push(
            controls::slider(tr("Sound Volume"), u32::from(draft.volume), 100, |volume| {
                input(SoundInput::Volume(u8::try_from(volume).unwrap_or(100)))
            })
            .view(theme),
        );
        if let Some(error) = &open.page.error {
            body.push(form::error(theme, backcord_iced_kit::i18n::t(error)).into());
        }
        let may_save = ready && open.server.is_some() && draft.action().is_some();
        body.push(buttons([
            action(
                theme,
                tr("Never mind"),
                Kind::Ghost,
                ready.then(|| close.clone()),
            )
            .into(),
            action(
                theme,
                if new { tr("Upload") } else { tr("Save") },
                Kind::Primary,
                may_save.then(|| input(SoundInput::Save)),
            )
            .into(),
        ]));
        Some(self.cx.look.framed(body, NARROW, close))
    }
}
