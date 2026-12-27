//! The dialogs of the stage the call is on, as Discord's: Start Stage with
//! its topic, who sees it and whether it tells @everyone; Edit Topic; and
//! End Stage's question, whose Leave Quietly leaves it going for the others.
//! The core keeps both (`AppState::stage`).

use backcord_core::application::{STAGE_TOPIC_LIMIT, StageInput};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, Length, widget::text};

use super::{Event, View, message};
use crate::{
    app::Message,
    call::stage_channel::TOPIC_FIELD,
    controls::{self, Kind, action},
    dialog::buttons,
    form,
};

/// The dialogs' width.
const WIDTH: f32 = 440.0;

fn act(input: StageInput) -> Message {
    message(Event::Stage(input))
}

impl<'a> View<'a> {
    /// Start Stage, or Edit Topic while it's live.
    pub(super) fn stage_topic_view(self) -> Option<Element<'a, Message>> {
        let editor = self.cx.state.stage.editor.as_ref()?;
        let stage = self.cx.app.call_stage()?;
        let theme = self.cx.look.theme;
        let close = act(StageInput::EditTopic(false));
        // Gone live meanwhile, it's the topic that changes.
        let starting = editor.starting && stage.topic.is_none();
        let mut input = controls::field(
            theme,
            TOPIC_FIELD,
            tr("What's your stage about?"),
            &editor.topic,
            false,
            !editor.busy,
        )
        .width(Length::Fill);
        if !editor.busy {
            input = input.on_input(|topic| act(StageInput::WriteTopic(topic)));
            if editor.ready() {
                input = input.on_submit(act(StageInput::SaveTopic));
            }
        }
        let written = editor.topic.chars().count();
        let mut body = vec![
            self.cx.look.dialog_head(
                if starting {
                    tr("Start Stage")
                } else {
                    tr("Edit Topic")
                },
                close.clone(),
            ),
            form::label(theme, tr("Stage topic")),
            input.into(),
            text(format!("{written}/{STAGE_TOPIC_LIMIT}"))
                .size(12)
                .color(theme.muted)
                .into(),
        ];
        if starting {
            // The channel's event that's due: ticked, the stage is its.
            if let Some(due) = &editor.due {
                body.push(
                    form::switch(
                        t(format!("Start the event \"{}\"", due.name)),
                        editor.for_event,
                        (!editor.busy).then(|| act(StageInput::ForEvent(!editor.for_event))),
                    )
                    .view(self.cx.look),
                );
            }
            body.push(form::note(
                theme,
                tr("Only people in this server see this Stage."),
            ));
            if stage.may_notify {
                body.push(
                    form::switch(
                        tr("Notify @everyone"),
                        editor.notify,
                        (!editor.busy).then(|| act(StageInput::Notify(!editor.notify))),
                    )
                    .view(self.cx.look),
                );
            }
        }
        if let Some(error) = &editor.error {
            body.push(form::error(theme, t(error.clone())).into());
        }
        body.push(buttons(vec![
            action(theme, tr("Cancel"), Kind::Ghost, Some(close.clone())).into(),
            action(
                theme,
                if starting {
                    tr("Start Stage")
                } else {
                    tr("Save")
                },
                Kind::Primary,
                editor.ready().then(|| act(StageInput::SaveTopic)),
            )
            .into(),
        ]));
        Some(self.cx.look.framed(body, WIDTH, close))
    }

    /// Whether to end the stage for everyone, or only leave it.
    pub(super) fn stage_end_view(self) -> Option<Element<'a, Message>> {
        if !self.cx.state.stage.ending {
            return None;
        }
        let theme = self.cx.look.theme;
        let close = act(StageInput::AskEnd(false));
        let mut body = vec![
            self.cx
                .look
                .dialog_head(tr("End this Stage?"), close.clone()),
            form::note(
                theme,
                tr("It ends for everyone listening. Leave Quietly leaves it going for the others."),
            ),
        ];
        // Discord ends the event with its stage.
        if let Some(event) = self.cx.app.call_stage().and_then(|stage| stage.event) {
            body.push(form::note(
                theme,
                t(format!("Its event \"{}\" ends too.", event.name)),
            ));
        }
        body.push(buttons(vec![
            action(theme, tr("Cancel"), Kind::Ghost, Some(close.clone())).into(),
            action(
                theme,
                tr("Leave Quietly"),
                Kind::Plain,
                Some(Message::Call(crate::call::Event::Leave)),
            )
            .into(),
            action(
                theme,
                tr("End Stage"),
                Kind::Danger,
                Some(act(StageInput::End)),
            )
            .into(),
        ]));
        Some(self.cx.look.framed(body, WIDTH, close))
    }
}
