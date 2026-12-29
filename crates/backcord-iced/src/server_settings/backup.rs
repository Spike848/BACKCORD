//! Server Backup: a server's settings, roles, categories and channels saved
//! to a file, and what changed since one was made. It only reads, both
//! Discord and the file: nothing here puts anything back.

use std::path::PathBuf;

use backcord_core::{
    application::{BackupInput, BackupPage, BackupSeen},
    chat::{
        BackupChange, BackupChanged, BackupDifference, BackupItem, BackupValue, BackupWho,
        BackupWork,
    },
    clock,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Element, Length, Task,
    widget::{column, container, text},
};

use super::{Event, View, message, roles::check};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::SEMIBOLD,
    form,
};

/// The most characters of a value a line says.
const VALUE: usize = 120;

/// The system's dialog for the file: a new one to save the server `name`
/// to, or one saved before.
pub(super) fn pick(server: String, name: &str, save: bool) -> Task<Message> {
    let day = chrono::Local::now().format("%Y-%m-%d");
    // Without what a file's name can't have.
    let name: String = name
        .chars()
        .map(|letter| {
            if letter.is_alphanumeric() {
                letter
            } else {
                ' '
            }
        })
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let file = format!("{name} {day}.json").trim_start().to_owned();
    let folder = backcord_core::chat_export::downloads();
    Task::perform(
        async move {
            let mut asked = crate::file_dialog::new()
                .set_title(tr(if save {
                    "Save a Backup"
                } else {
                    "Compare with a Backup"
                }))
                .add_filter("JSON", &["json"]);
            if let Some(folder) = folder {
                asked = asked.set_directory(folder);
            }
            let picked = if save {
                asked.set_file_name(file).save_file().await
            } else {
                asked.pick_file().await
            };
            picked.map(|file| file.path().to_owned())
        },
        move |path: Option<PathBuf>| match path {
            Some(path) => message(Event::Backup(BackupInput::Run(
                server,
                if save {
                    BackupWork::Save(path)
                } else {
                    BackupWork::Compare(path)
                },
            ))),
            None => Message::Nothing,
        },
    )
}

/// Discord's key for a setting, as its pages call it.
fn label(key: &str) -> String {
    let known = match key {
        "name" => "Name",
        "description" => "Description",
        "icon" | "unicode_emoji" => "Icon",
        "banner" => "Banner",
        "splash" => "Invite Background",
        "verification_level" => "Verification Level",
        "explicit_content_filter" => "Sensitive content filters",
        "default_message_notifications" => "Default Notification Settings",
        "mfa_level" => "Two-factor for moderators",
        "afk_channel_id" => "Inactive Channel",
        "afk_timeout" => "Inactive Timeout",
        "system_channel_id" => "System Messages Channel",
        "system_channel_flags" => "System messages hidden",
        "rules_channel_id" => "Rules or guidelines channel",
        "public_updates_channel_id" => "Community Updates Channel",
        "preferred_locale" => "Server Primary Language",
        "premium_progress_bar_enabled" => "Show Boost progress bar",
        "color" | "colors" => "Color",
        "hoist" => "Display role members separately from online members",
        "mentionable" => "Allow anyone to @mention this role",
        "type" => "Channel type",
        "parent_id" => "Category",
        "topic" => "Channel topic",
        "nsfw" => "Age-Restricted Channel",
        "rate_limit_per_user" => "Slowmode",
        "bitrate" => "Bitrate",
        "user_limit" => "User limit",
        "rtc_region" => "Voice region",
        "video_quality_mode" => "Video quality",
        "default_auto_archive_duration" => "Hide After Inactivity",
        "default_thread_rate_limit_per_user" => "Slowmode in threads",
        "available_tags" => "Tags",
        "default_reaction_emoji" => "Default reaction",
        "default_sort_order" => "Default sort order",
        "default_forum_layout" => "Default layout",
        _ => return key.to_owned(),
    };
    tr(known).to_owned()
}

/// A value, as its setting's page says it.
fn value(key: &str, value: &BackupValue) -> String {
    let number = match value {
        BackupValue::None => return tr("Not set").to_owned(),
        BackupValue::Yes(on) => return tr(if *on { "On" } else { "Off" }).to_owned(),
        BackupValue::Picture => return tr("a picture").to_owned(),
        BackupValue::Text(words) => {
            let mut short: String = words.chars().take(VALUE).collect();
            if short.len() < words.len() {
                short.push('…');
            }
            return format!("“{short}”");
        }
        BackupValue::Number(number) => *number,
    };
    let named = match (key, number) {
        ("verification_level", 0) => "None",
        ("verification_level", 1) => "Low",
        ("verification_level", 2) => "Medium##level",
        ("verification_level", 3) => "High",
        ("verification_level", 4) => "Highest",
        ("default_message_notifications", 0) => "All messages",
        ("default_message_notifications", 1) => "Only @mentions",
        ("mfa_level", 0) => "Off",
        ("mfa_level", 1) => "On",
        ("video_quality_mode", 1) => "Auto",
        ("video_quality_mode", 2) => return "720p".to_owned(),
        ("type", kind) => return channel_kind(kind.unsigned_abs()),
        ("afk_timeout" | "rate_limit_per_user" | "default_thread_rate_limit_per_user", number) => {
            return tf("{} seconds", &[number.to_string()]);
        }
        ("default_auto_archive_duration", number) => {
            return tf("{} minutes", &[number.to_string()]);
        }
        ("bitrate", number) => return format!("{} kbps", number / 1000),
        _ => return number.to_string(),
    };
    tr(named).to_owned()
}

/// A channel's kind, by Discord's number.
fn channel_kind(kind: u64) -> String {
    tr(match kind {
        0 => "Text channel",
        2 => "Voice channel",
        4 => "Category",
        5 => "Announcement channel",
        13 => "Stage channel",
        15 => "Forum channel",
        16 => "Media channel",
        _ => "Channel",
    })
    .to_owned()
}

impl<'a> View<'a> {
    pub(super) fn backup_page(self, page: &'a BackupPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = page.busy.is_none();
        let button = |label: &'static str, kind: Kind, save: bool| -> Element<'a, Message> {
            action(
                theme,
                tr(label),
                kind,
                ready.then(|| message(Event::PickBackup(save))),
            )
            .into()
        };
        let mut parts = vec![
            column![
                form::headline(theme, tr("Server Backup")),
                form::note(
                    theme,
                    tr("Saves the server's settings, roles with their permissions, categories and channels in their order, with their settings and overrides, to a file on this PC. Messages, members, emoji and pictures aren't in it, nor channels you can't see."),
                ),
                form::note(
                    theme,
                    tr("Comparing shows what changed since a backup. BACKCORD only reads: nothing on Discord changes, and a backup can't be put back."),
                ),
            ]
            .spacing(form::TIGHT)
            .into(),
            form::buttons([
                button("Save a Backup", Kind::Primary, true),
                button("Compare with a Backup", Kind::Plain, false),
            ]),
        ];
        if let Some(work) = &page.busy {
            parts.push(form::note(
                theme,
                tr(match work {
                    BackupWork::Save(_) => "Saving the backup…",
                    BackupWork::Compare(_) => "Comparing with the backup…",
                }),
            ));
        }
        if let Some(why) = &page.error {
            parts.push(form::error(theme, t(why)).into());
        }
        if let Some(saved) = &page.saved {
            parts.push(form::note_in(
                tf(
                    "Saved to {0}, with roles: {1}, channels and categories: {2}.",
                    &[
                        saved.file.display().to_string(),
                        saved.roles.to_string(),
                        saved.channels.to_string(),
                    ],
                ),
                theme.secondary,
            ));
        }
        if let Some(seen) = &page.seen {
            parts.push(form::rule(theme));
            parts.push(self.backup_changes(seen));
        }
        form::page(parts)
    }

    /// What changed since a backup, thing by thing.
    fn backup_changes(self, seen: &'a BackupSeen) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let now = clock::now_ms() / 1000;
        let twelve_hour = self.cx.layout.prefs.twelve_hour_clock;
        let when = t(clock::calendar(seen.taken, now, twelve_hour));
        let file = seen.file.file_name().unwrap_or_default().to_string_lossy();
        let mut list = column![
            form::label(theme, tr("What changed since the backup")),
            form::note(theme, format!("{file} · {when}")),
        ]
        .spacing(form::TIGHT)
        .width(Length::Fill);
        if seen.changes.is_empty() {
            list = list.push(form::note(theme, tr("Nothing changed.")));
        }
        for change in seen.changes.iter().take(seen.shown) {
            list = list.push(self.backup_change(change));
        }
        if seen.changes.len() > seen.shown {
            list = list.push(
                container(action(
                    theme,
                    tr("Show More"),
                    Kind::Plain,
                    Some(message(Event::Backup(BackupInput::More))),
                ))
                .center_x(Length::Fill),
            );
        }
        list.into()
    }

    fn backup_change(self, change: &'a BackupChange) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let kind = match change.item {
            BackupItem::Server => tr("Server").to_owned(),
            BackupItem::Role => tr("Role").to_owned(),
            BackupItem::Category => tr("Category").to_owned(),
            BackupItem::Channel(kind) => channel_kind(kind),
        };
        let lines: Vec<String> = match &change.changed {
            BackupChanged::Added => vec![tr("Added").to_owned()],
            BackupChanged::Removed => vec![tr("Removed").to_owned()],
            BackupChanged::Changed(list) => list.iter().map(|one| self.difference(one)).collect(),
        };
        column![
            text(change.name.as_str())
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph),
            text(kind).size(12).color(theme.muted),
        ]
        .extend(lines.into_iter().map(|line| {
            text(line)
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into()
        }))
        .spacing(2)
        .padding([6, 0])
        .into()
    }

    /// One thing that's different, in a line.
    fn difference(self, difference: &BackupDifference) -> String {
        let right = |state: Option<bool>| {
            tr(match state {
                Some(true) => "Allowed",
                Some(false) => "Denied##right",
                None => "Not set",
            })
            .to_owned()
        };
        match difference {
            BackupDifference::Value { key, from, to } => tf(
                "{0}: it was {1}, now {2}",
                &[label(key), value(key, from), value(key, to)],
            ),
            BackupDifference::Moved => tr("Moved").to_owned(),
            BackupDifference::Permission { bit, given } => {
                let name = [check::name(*bit)];
                if *given {
                    tf("Gives now: {}", &name)
                } else {
                    tf("No longer gives: {}", &name)
                }
            }
            BackupDifference::Right { who, bit, from, to } => {
                let who = match who {
                    BackupWho::Role(name) => name.clone(),
                    BackupWho::Member(id) => self.member_name(id),
                };
                tf(
                    "{0}, {1}: it was {2}, now {3}",
                    &[who, check::name(*bit), right(*from), right(*to)],
                )
            }
        }
    }

    /// Someone's name, as far as it's known here.
    fn member_name(self, id: &str) -> String {
        self.cx
            .state
            .discord_names
            .as_ref()
            .and_then(|names| names.read().user_name(id).map(str::to_owned))
            .unwrap_or_else(|| id.to_owned())
    }
}
