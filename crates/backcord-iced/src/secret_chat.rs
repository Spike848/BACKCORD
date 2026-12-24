//! Encrypted Messages' dialog, from a Discord chat's menu while it's on in
//! Settings › Security: the chat's password, shown or hidden, and whether
//! what's sent there goes encrypted; Save, Remove Password and Cancel. The
//! core keeps them (`Action::SecretChat`); what's being written is the
//! window's, from Open to Save or Close.

use backcord_core::application::Action;
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Task,
    widget::{operation, row, text},
};

use crate::{
    app::{App, Message},
    chatwin::Secret,
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
    pictures::Icon,
};

const WIDTH: f32 = 460.0;
const PASSWORD_FIELD: &str = "secret-chat-password";
/// A password shorter than this is refused: it would be guessed.
pub const SHORTEST: usize = 8;

/// The dialog while it's open: the chat's room, what's written, and
/// whether it had a password before.
#[derive(Debug, PartialEq)]
pub struct Shown {
    pub room: String,
    pub password: String,
    pub send: bool,
    pub reveal: bool,
    pub had: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    Open(String),
    Close,
    Password(String),
    Send(bool),
    Reveal,
    Save,
    Remove,
}

fn message(event: Event) -> Message {
    Message::SecretChat(event)
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        // It would be this window's alone, and the main one, which keeps
        // them, would go on in the clear.
        Event::Open(_) if crate::chatwin::is_child() => {
            app.client.app.state.notice =
                Some(tr("Set encryption passwords in BACKCORD's main window.").to_owned());
            Task::none()
        }
        Event::Open(room) => {
            let kept = backcord_core::security::secret_chat(&room);
            app.secret_chat = Some(Shown {
                room,
                had: kept.is_some(),
                send: kept.as_ref().is_none_or(|(_, send)| *send),
                password: kept.map(|(password, _)| password).unwrap_or_default(),
                reveal: false,
            });
            operation::focus(PASSWORD_FIELD)
        }
        Event::Close => {
            app.secret_chat = None;
            crate::composer::refocus(app)
        }
        Event::Password(password) => {
            if let Some(shown) = &mut app.secret_chat {
                shown.password = password;
            }
            Task::none()
        }
        Event::Send(on) => {
            if let Some(shown) = &mut app.secret_chat {
                shown.send = on;
            }
            Task::none()
        }
        Event::Reveal => {
            if let Some(shown) = &mut app.secret_chat {
                shown.reveal = !shown.reveal;
            }
            Task::none()
        }
        Event::Save => {
            let Some(shown) = app
                .secret_chat
                .take_if(|shown| shown.password.chars().count() >= SHORTEST)
            else {
                return Task::none();
            };
            let secret = Secret {
                room: shown.room,
                password: Some(shown.password),
                send: shown.send,
            };
            keep(app, secret);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Remove => {
            let Some(shown) = app.secret_chat.take() else {
                return Task::none();
            };
            let secret = Secret {
                room: shown.room,
                password: None,
                send: false,
            };
            keep(app, secret);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
    }
}

/// Hands a chat's password to the chat windows, then to the core.
fn keep(app: &mut App, secret: Secret) {
    crate::chatwin::tell_secret(&secret);
    app.client.dispatch(Action::SecretChat {
        room: secret.room,
        password: secret.password,
        send: secret.send,
    });
}

/// The dialog, while it's open.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let short = shown.password.chars().count() < SHORTEST;
    let (eye, eye_label) = if shown.reveal {
        (Icon::EyeOff, tr("Hide"))
    } else {
        (Icon::Eye, tr("Show"))
    };
    let mut body = vec![
        ctx.look
            .dialog_head(tr("Encryption Password"), message(Event::Close)),
        form::note(
            theme,
            tr(
                "Everyone who should read this chat sets the same password in BACKCORD. Discord only sees the encrypted text; without the password nobody can read it, not even you.",
            ),
        ),
        form::heading(theme, tr("PASSWORD")),
        row![
            form::field(
                theme,
                PASSWORD_FIELD,
                tr("At least 8 characters"),
                &shown.password
            )
            .secure(!shown.reveal)
            .padding([8.0, 10.0])
            .on_input(|password| message(Event::Password(password)))
            .on_submit(message(Event::Save)),
            ctx.look
                .icon_button(eye, eye_label, message(Event::Reveal))
                .size(36.0, 20),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into(),
    ];
    if short && !shown.password.is_empty() {
        body.push(form::error(theme, tr("Use at least 8 characters.")).into());
    }
    body.push(
        form::switch(
            tr("Encrypt the messages I send here"),
            shown.send,
            Some(message(Event::Send(!shown.send))),
        )
        .description(tr(
            "Off, BACKCORD only reads the encrypted messages others send.",
        ))
        .view(ctx.look),
    );
    body.push(
        text(tr(
            "Encrypted messages don't ping anyone, and Discord's search can't find them.",
        ))
        .size(12)
        .color(theme.muted)
        .into(),
    );
    let mut answers: Vec<Element<'a, Message>> = Vec::new();
    if shown.had {
        answers.push(
            action(
                theme,
                tr("Remove Password"),
                Kind::Danger,
                Some(message(Event::Remove)),
            )
            .into(),
        );
    }
    answers.push(
        action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Close)),
        )
        .into(),
    );
    answers.push(
        action(
            theme,
            tr("Save"),
            Kind::Primary,
            (!short).then(|| message(Event::Save)),
        )
        .into(),
    );
    body.push(buttons(answers));
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}
