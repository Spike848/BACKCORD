//! Modify Attachment: a file waiting to go with the next message, from its
//! tile's pencil, as Discord's attachment modal has it: its Filename, its
//! Description (Alt Text) for a picture, and Mark as spoiler where the room
//! has spoilers, then Cancel and Save. Save hands them to the core
//! (`Action::ModifyStaged`), which sends the name and the description with
//! the file. What's being written is the window's, from Open to Save or
//! Close; Escape or a click outside closes it.

use backcord_core::application::Action;
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Task,
    widget::{operation, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
};

const WIDTH: f32 = 440.0;
const NAME_FIELD: &str = "attachment-name";
const DESCRIPTION_FIELD: &str = "attachment-description";
/// The longest description Discord takes.
pub const DESCRIPTION_MOST: usize = 1024;

/// The dialog while it's open: which file (the thread beside's with
/// `aside`), and what's written.
#[derive(Debug, PartialEq)]
pub struct Shown {
    pub aside: bool,
    pub index: usize,
    pub name: String,
    pub description: String,
    pub spoiler: bool,
    /// A picture, which takes a description.
    image: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A tile's pencil: the file at this place of the next message, the
    /// thread beside's with `true`.
    Open(bool, usize),
    Close,
    Name(String),
    Description(String),
    Spoiler(bool),
    Save,
}

fn message(event: Event) -> Message {
    Message::ModifyAttachment(event)
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(aside, index) => {
            let state = app.client.state();
            let staged = if aside {
                state.aside_staged()
            } else {
                state.staged()
            };
            let Some(file) = staged.get(index) else {
                return Task::none();
            };
            app.modify_attachment = Some(Shown {
                aside,
                index,
                name: file.name.clone(),
                description: file.description.clone(),
                spoiler: file.spoiler,
                image: file.image,
            });
            operation::focus(NAME_FIELD)
        }
        Event::Close => {
            app.modify_attachment = None;
            crate::composer::refocus(app)
        }
        Event::Save => {
            let Some(shown) = app.modify_attachment.take() else {
                return Task::none();
            };
            app.client.dispatch(Action::ModifyStaged {
                aside: shown.aside,
                index: shown.index,
                name: shown.name,
                description: shown.description,
                spoiler: shown.spoiler,
            });
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Name(name) => {
            if let Some(shown) = &mut app.modify_attachment {
                shown.name = name;
            }
            Task::none()
        }
        Event::Description(description) => {
            if let Some(shown) = &mut app.modify_attachment {
                shown.description = description.chars().take(DESCRIPTION_MOST).collect();
            }
            Task::none()
        }
        Event::Spoiler(on) => {
            if let Some(shown) = &mut app.modify_attachment {
                shown.spoiler = on;
            }
            Task::none()
        }
    }
}

/// The dialog, while it's open.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let spoilers = if shown.aside {
        ctx.state.aside_can_mark_spoilers()
    } else {
        ctx.state.can_mark_spoilers()
    };
    let mut body = vec![
        ctx.look
            .dialog_head(tr("Modify Attachment"), message(Event::Close)),
        form::heading(theme, tr("Filename")),
        form::field(theme, NAME_FIELD, "", &shown.name)
            .padding([8.0, 10.0])
            .on_input(|name| message(Event::Name(name)))
            .on_submit(message(Event::Save))
            .into(),
    ];
    if shown.image {
        body.push(form::heading(theme, tr("Description (Alt Text)")));
        body.push(
            form::field(
                theme,
                DESCRIPTION_FIELD,
                tr("Add a description"),
                &shown.description,
            )
            .padding([8.0, 10.0])
            .on_input(|description| message(Event::Description(description)))
            .on_submit(message(Event::Save))
            .into(),
        );
        body.push(
            text(tr(
                "Image descriptions are used to describe images for screen readers.",
            ))
            .size(12)
            .color(theme.muted)
            .into(),
        );
    }
    if spoilers {
        body.push(
            form::switch(
                tr("Mark as spoiler"),
                shown.spoiler,
                Some(message(Event::Spoiler(!shown.spoiler))),
            )
            .view(ctx.look),
        );
    }
    body.push(buttons([
        action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Close)),
        )
        .into(),
        action(theme, tr("Save"), Kind::Primary, Some(message(Event::Save))).into(),
    ]));
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}
