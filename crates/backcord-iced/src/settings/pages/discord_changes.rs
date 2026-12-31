//! What Discord changed: what BACKCORD noticed by itself that's new in what
//! Discord sends (`backcord_discord::changes`), the newest first, to copy
//! where it gets fixed. Names and shapes alone, so the report has nothing of
//! anyone's; nothing is sent, and nothing but this page tells of it.

use backcord_core::{
    application::Action,
    backcord_discord::changes::{self, Change},
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Alignment, Element, Font, Length, Task,
    widget::{column, container, row, text},
};

use super::super::{Event as SettingsEvent, Page, Settings};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    fonts::BOLD,
    form,
    theme::Theme,
};

#[derive(Clone, Debug)]
pub enum Event {
    Copy,
    Clear,
}

fn send(event: Event) -> Option<Message> {
    Some(Message::Settings(SettingsEvent::DiscordChanges(event)))
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn discord_changes_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let title = form::title(theme, tr("What Discord changed"));
        let about = form::note(
            theme,
            tr(
                "BACKCORD notices by itself when Discord sends something it doesn't know, or no longer sends what it needs. Only names and types are kept, on this computer: no messages, names of people, ids or passwords. Nothing is sent.",
            ),
        );
        let list = changes::list();
        if list.is_empty() {
            return form::page([
                title,
                about,
                form::note(theme, tr("Nothing noticed so far.")),
            ]);
        }
        let buttons = form::buttons([
            action(theme, tr("Copy Report"), Kind::Primary, send(Event::Copy)).into(),
            action(theme, tr("Clear"), Kind::Plain, send(Event::Clear)).into(),
        ]);
        let since = self.s.changes_looked;
        let cards = list
            .into_iter()
            .map(|change| card(theme, &change, change.first > since));
        form::page([title, about, buttons, form::group(cards)])
    }
}

/// A change: what it is, its names and types, and when it was seen.
fn card<'a>(theme: &Theme, change: &Change, new: bool) -> Element<'a, Message> {
    let mut title = row![
        text(tr(change.what.title()))
            .size(16)
            .font(BOLD)
            .color(theme.text)
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if new {
        title = title.push(form::new_tag(theme));
    }
    let build = match change.build {
        0 => "-".to_owned(),
        build => build.to_string(),
    };
    let seen = tf(
        "First seen: {}. Last seen: {}. Times: {}. Discord build: {}",
        &[
            when(change.first),
            when(change.last),
            change.count.to_string(),
            build,
        ],
    );
    let ground = theme.sidebar;
    let code = |code: String| {
        text(code)
            .size(13)
            .font(Font::MONOSPACE)
            .wrapping(text::Wrapping::WordOrGlyph)
            .color(theme.secondary)
    };
    let mut about = column![title, code(change.what.detail())]
        .spacing(4)
        .width(Length::Fill);
    if !change.fields.is_empty() {
        about = about.push(code(tf("Fields: {}", &[change.fields_text()])));
    }
    container(about.push(text(seen).size(12).color(theme.muted)))
        .padding(16)
        .width(Length::Fill)
        .style(move |_| crate::style::rounded(ground, 8))
        .into()
}

/// A day and time, here, as Backup's copies show theirs.
fn when(ms: u64) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|at| {
            at.with_timezone(&chrono::Local)
                .format("%d/%m/%Y %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

impl Settings {
    pub(in crate::settings) fn discord_changes(
        &self,
        event: Event,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        match event {
            Event::Copy => {
                let report = changes::report(&cx.build.version, &changes::list());
                cx.dispatch(Action::Notice(
                    "Report copied. Nothing was sent.".to_owned(),
                ));
                return iced::clipboard::write(report);
            }
            Event::Clear => {
                changes::clear();
                cx.touch();
            }
        }
        Task::none()
    }
}
