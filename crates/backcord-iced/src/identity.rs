//! Identity, the incognito button beside Help on the title bar: a dialog
//! that makes this account's profile over at random (`backcord_core::identity`):
//! a gamer's username, with the password, and a display name, bio,
//! pronouns, banner colour and an avatar drawn here.

use backcord_core::application::{Action, IdentityInput};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, Task, widget::text};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    form,
};

/// The dialog's width.
const WIDTH: f32 = 480.0;
/// The password's field.
const PASSWORD: &str = "identity-password";

/// The dialog while it's open, and the password written in it.
#[derive(Debug, Default)]
pub struct Panel {
    pub open: bool,
    pub password: String,
}

#[derive(Clone, Debug)]
pub enum Event {
    Toggle,
    Close,
    Password(String),
    Randomize,
}

fn message(event: Event) -> Message {
    Message::Identity(event)
}

/// Whether the dialog is open.
pub fn open(panel: &Panel) -> bool {
    panel.open
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Toggle => {
            app.identity.open = !app.identity.open;
            if !app.identity.open {
                // Closed from the title bar: as Close does, so the last
                // result isn't shown again when it opens.
                app.identity.password.clear();
                app.client
                    .dispatch(Action::Identity(IdentityInput::Dismiss));
            }
        }
        Event::Close => {
            app.identity.open = false;
            app.identity.password.clear();
            app.client
                .dispatch(Action::Identity(IdentityInput::Dismiss));
        }
        Event::Password(typed) => app.identity.password = typed,
        Event::Randomize => {
            let password = std::mem::take(&mut app.identity.password);
            app.client
                .dispatch(Action::Identity(IdentityInput::Randomize { password }));
        }
    }
    Task::none()
}

/// The dialog, over the window.
pub fn view<'a>(panel: &'a Panel, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    if !panel.open {
        return None;
    }
    let theme = ctx.look.theme;
    let state = &ctx.state.identity;
    let mut body: Vec<Element<'a, Message>> = vec![
        ctx.look.dialog_head(tr("Identity"), message(Event::Close)),
        form::heading(theme, tr("MODE")),
        action(theme, tr("Random"), Kind::Primary, None::<Message>).into(),
        form::note(
            theme,
            tr(
                "Changes your profile at random at every press: display name, avatar (drawn here, nobody else's), bio, pronouns and banner colour. With your password the username changes too, to a free gamer-style one; Discord lets you change it only a couple of times an hour.",
            ),
        ),
        form::field(
            theme,
            PASSWORD,
            tr("Password (only to change the username)"),
            &panel.password,
        )
        .secure(true)
        .on_input(|typed| message(Event::Password(typed)))
        .into(),
    ];
    if state.busy {
        body.push(form::note(theme, tr("Changing your identity...")));
    }
    match &state.last {
        None => {}
        Some(Err(error)) => body.push(form::error(theme, t(error)).into()),
        Some(Ok(done)) => {
            let line = match &done.username {
                Some(username) => t(format!("You're now @{} · {}", username, done.display_name)),
                None => t(format!("You're now {}", done.display_name)),
            };
            body.push(text(line).size(15).color(theme.text).into());
            for note in &done.notes {
                body.push(form::error(theme, t(note)).into());
            }
        }
    }
    let ready = !state.busy && ctx.state.discord_linked;
    body.push(form::buttons([
        action(theme, tr("Close"), Kind::Plain, Some(message(Event::Close))).into(),
        action(
            theme,
            tr("Randomize"),
            Kind::Primary,
            ready.then(|| message(Event::Randomize)),
        )
        .into(),
    ]));
    let width = WIDTH.min(ctx.look.window.width - 40.0).max(320.0);
    Some(ctx.look.framed(body, width, message(Event::Close)))
}
