//! View Raw, Decode Base64 and Unit Converter, in Plugins: each adds a row
//! to a message's menu that shows, in a dialog, the message as written, the
//! base64 in it decoded, or its measures in the other system, with Copy.
//! Escape or a click outside closes it. Everything is worked out here, from
//! the message already loaded: nothing is sent.

use backcord_core::tweaks::{Tweak, base64_parts, conversions};
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Length, Task,
    widget::{column, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    pictures::Icon,
};

const WIDTH: f32 = 560.0;

/// What a row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Raw,
    Base64,
    Units,
}

/// The dialog while it's open: its title, its lines (a label and a value)
/// and what Copy copies.
#[derive(Debug, Default)]
pub struct Shown {
    pub title: &'static str,
    pub lines: Vec<(String, String)>,
    pub copied: String,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A tool on the message `item`.
    Open(Tool, String),
    Copy,
    Close,
}

fn message(event: Event) -> Message {
    Message::TextTool(event)
}

/// The rows a message's menu gets: those turned on that have something to
/// show in `body`.
pub fn rows(body: &str) -> Vec<(Tool, &'static str, Icon)> {
    let mut rows = Vec::new();
    if Tweak::ViewRaw.on() {
        rows.push((Tool::Raw, "View Raw", Icon::FileCode));
    }
    if Tweak::DecodeBase64.on() && !base64_parts(body).is_empty() {
        rows.push((Tool::Base64, "Decode Base64", Icon::Eye));
    }
    if Tweak::UnitConverter.on() && !conversions(body).is_empty() {
        rows.push((Tool::Units, "Convert Units", Icon::ArrowsUpDown));
    }
    rows
}

/// The dialog's title and lines for `tool` on `message`.
pub fn shown(tool: Tool, message: &backcord_core::chat::ChatMessage) -> Shown {
    match tool {
        Tool::Raw => {
            let author = backcord_core::discord::sender_user(&message.sender)
                .unwrap_or(&message.sender)
                .to_owned();
            let lines = vec![
                (tr("Message ID").to_owned(), message.id.clone()),
                (tr("Author").to_owned(), message.author.clone()),
                (tr("Author ID").to_owned(), author),
                (
                    tr("Sent (Unix time)").to_owned(),
                    message.timestamp.to_string(),
                ),
                (tr("Flags##message").to_owned(), message.flags.to_string()),
                (tr("Text").to_owned(), message.body.clone()),
            ];
            Shown {
                title: "View Raw",
                copied: message.body.clone(),
                lines,
            }
        }
        Tool::Base64 => {
            let parts = base64_parts(&message.body);
            Shown {
                title: "Decode Base64",
                copied: parts
                    .iter()
                    .map(|(_, text)| text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                lines: parts,
            }
        }
        Tool::Units => {
            let found = conversions(&message.body);
            Shown {
                title: "Convert Units",
                copied: found
                    .iter()
                    .map(|(from, to)| format!("{from} = {to}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
                lines: found,
            }
        }
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(tool, item) => {
            if let Some(found) = app.client.state().message(&item) {
                app.text_tool = Some(shown(tool, found));
            }
            Task::none()
        }
        Event::Copy => match &app.text_tool {
            Some(shown) => iced::clipboard::write(shown.copied.clone()),
            None => Task::none(),
        },
        Event::Close => {
            app.text_tool = None;
            Task::none()
        }
    }
}

/// The dialog, over everything.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let mut body: Vec<Element<'a, Message>> =
        vec![ctx.look.dialog_head(tr(shown.title), message(Event::Close))];
    for (label, value) in &shown.lines {
        body.push(
            column![
                text(label.as_str()).size(12).color(theme.muted),
                text(value.as_str())
                    .size(14)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(2)
            .width(Length::Fill)
            .into(),
        );
    }
    body.push(action(theme, tr("Copy"), Kind::Primary, Some(message(Event::Copy))).into());
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_follow_their_switches_and_the_text() {
        Tweak::ViewRaw.set(false);
        Tweak::DecodeBase64.set(true);
        Tweak::UnitConverter.set(true);
        let tools: Vec<Tool> = rows("walked 3 km")
            .into_iter()
            .map(|(tool, ..)| tool)
            .collect();
        assert_eq!(tools, [Tool::Units]);
        let tools: Vec<Tool> = rows("aGVsbG8gd29ybGQsIGZyaWVuZA==")
            .into_iter()
            .map(|(tool, ..)| tool)
            .collect();
        assert_eq!(tools, [Tool::Base64]);
        Tweak::DecodeBase64.set(false);
        Tweak::UnitConverter.set(false);
        assert!(rows("walked 3 km").is_empty());
    }
}
