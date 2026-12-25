//! Copy Emoji & Stickers (`state.copy_expressions`): a message's custom
//! emoji and stickers, each ticked or not, the server to add them to, and
//! Add. What it shows and holds is the core's.

use backcord_core::application::CopyInput;
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, row, text},
};

use super::{Event, View, message};
use crate::{
    app::Message,
    controls::{self, Kind, action, choices_within},
    dialog::buttons,
    elide::elide,
    form,
    pictures::Face,
    widgets::press::{Role, key_row},
};

const WIDTH: f32 = 480.0;

fn copy(input: CopyInput) -> Message {
    message(Event::CopyExpressions(input))
}

impl<'a> View<'a> {
    pub(super) fn copy_expressions_view(self) -> Option<Element<'a, Message>> {
        let dialog = self.cx.state.copy_expressions.as_ref()?;
        let theme = self.cx.look.theme;
        let close = copy(CopyInput::Close);
        let open = !dialog.busy;
        let mut body = vec![
            self.cx
                .look
                .dialog_head(tr("Copy Emoji & Stickers"), close.clone()),
        ];
        let mut list = column![].spacing(2);
        for (index, item) in dialog.items.iter().enumerate() {
            let picked = dialog.picked.contains(&index);
            let kind = if item.sticker {
                tr("Sticker")
            } else {
                tr("Emoji")
            };
            let picture = self
                .cx
                .face(Face::new(Some(item.picture.as_str()), &item.name, 32.0));
            let content = row![
                picture,
                column![
                    elide(item.name.as_str()).size(15).color(theme.text),
                    text(kind).size(13).color(theme.muted),
                ]
                .width(Length::Fill),
                self.cx.look.checkbox(picked, false),
            ]
            .spacing(12)
            .align_y(Alignment::Center);
            let pick = open.then(|| copy(CopyInput::Pick(index)));
            list = list.push(key_row(
                item.name.as_str(),
                Role::Switch(picked),
                theme.accent,
                pick.clone(),
                button(container(content).padding([4, 8]))
                    .padding(0)
                    .width(Length::Fill)
                    .on_press_maybe(pick)
                    .style(controls::lit_style(None, theme.hover, 6.0)),
            ));
        }
        body.push(list.into());
        body.push(form::heading(theme, tr("ADD TO")));
        if dialog.servers.is_empty() {
            body.push(form::note(
                theme,
                tr("You can't add emoji or stickers to any of your servers."),
            ));
        } else {
            let names: Vec<&str> = dialog
                .servers
                .iter()
                .map(|(_, name)| name.as_str())
                .collect();
            let current = dialog
                .server
                .as_ref()
                .and_then(|server| dialog.servers.iter().position(|(id, _)| id == server))
                .unwrap_or(usize::MAX);
            let ids: Vec<String> = dialog.servers.iter().map(|(id, _)| id.clone()).collect();
            body.push(choices_within(
                theme,
                &names,
                current,
                WIDTH - 40.0,
                move |at| copy(CopyInput::Server(ids[at].clone())),
            ));
        }
        if dialog.busy {
            body.push(form::note(theme, tr("Adding… one a second.")));
        }
        if let Some(result) = &dialog.result {
            body.push(form::note_in(t(result), theme.text));
        }
        let ready = open && !dialog.picked.is_empty() && dialog.server.is_some();
        body.push(buttons([
            action(theme, tr("Close"), Kind::Ghost, open.then(|| close.clone())).into(),
            action(
                theme,
                tr("Add"),
                Kind::Primary,
                ready.then(|| copy(CopyInput::Add)),
            )
            .into(),
        ]));
        let outside = if dialog.busy { Message::Nothing } else { close };
        Some(self.cx.look.framed(body, WIDTH, outside))
    }
}
