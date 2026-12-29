//! About: the build and BACKCORD's GitHub.

use iced::{
    Element,
    widget::{column, row, text},
};

use super::{AccountEvent, account_message};
use crate::settings::{Event, Page, build_tint};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::BOLD,
    form,
    pictures::Icon,
};

/// Where BACKCORD's code and releases are.
pub(super) const GITHUB: &str = "https://github.com/Spike848/BACKCORD";

impl<'a> Page<'a> {
    pub(in crate::settings) fn about_page(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let build = self.cx.build;
        let mut channel = row![
            text(build.channel.as_str())
                .size(14)
                .font(BOLD)
                .color(build_tint(theme, build.tone))
        ];
        if !build.details.is_empty() {
            channel = channel.push(
                crate::elide::elide(format!(" · {}", build.details))
                    .size(14)
                    .color(theme.muted),
            );
        }
        let card = form::card(
            theme,
            form::beside(
                column![
                    crate::elide::elide(build.headline.as_str())
                        .size(20)
                        .font(BOLD)
                        .color(theme.text),
                    channel
                ]
                .spacing(4),
                action(
                    theme,
                    if settings.copied {
                        backcord_iced_kit::i18n::tr("Copied")
                    } else {
                        backcord_iced_kit::i18n::tr("Copy version")
                    },
                    Kind::Plain,
                    Some(Message::Settings(Event::CopyVersion)),
                ),
            ),
        );
        let ink = crate::theme::rgb(theme.text);
        let github: Element<'a, Message> = action(
            theme,
            backcord_iced_kit::i18n::tr("GitHub"),
            Kind::Plain,
            Some(account_message(AccountEvent::Open(GITHUB))),
        )
        .icon(self.cx.look.icon(Icon::GitHub, 18, ink))
        .into();
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Updates")),
            card,
        ];
        parts.extend(self.updates_card());
        let other =
            crate::updates::other_part(theme, self.cx.layout, &settings.trying, self.cx.state);
        parts.extend(other.map(|other| form::card(theme, other)));
        if backcord_core::narrator::roberto_installed() {
            parts.push(form::title(theme, backcord_iced_kit::i18n::tr("Credits")));
            parts.push(form::card(
                theme,
                text(backcord_iced_kit::i18n::tr(
                    "Voice Narrator speaks with Loquendo TTS and its voice Roberto, © Loquendo S.p.A. (now Nuance), when Windows has it.",
                ))
                .size(14)
                .color(theme.secondary),
            ));
        }
        parts.push(form::buttons([github]));
        form::page(parts)
    }

    /// Beside the version: whether a newer one is out, Update and restart or
    /// Check for updates, how far an update has got, the automatic look, and
    /// going back, by itself or by hand, where this copy replaces itself.
    fn updates_card(self) -> Option<Element<'a, Message>> {
        use crate::{desktop::UpdateStatus, updates::Event as Updates};
        let shown = crate::updates::shown(self.cx.layout)?;
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let headline: String = match shown.status {
            UpdateStatus::Idle => tr("Look for a newer BACKCORD.").into(),
            UpdateStatus::Checking => tr("Checking for updates…").into(),
            UpdateStatus::Current => tr("BACKCORD is up to date.").into(),
            UpdateStatus::Available => t(format!("BACKCORD {} is available", shown.latest)),
            UpdateStatus::Skipped => t(format!("BACKCORD {} was skipped", shown.latest)),
            UpdateStatus::Failed => tr("Couldn't check for updates.").into(),
            UpdateStatus::Source => tr("A build from source doesn't update itself.").into(),
        };
        let mut words = column![text(headline).size(16).font(BOLD).color(theme.text)].spacing(4);
        let held = crate::updates::held_by_call(self.cx.state);
        let note = if held {
            tr(crate::updates::AFTER_CALL).to_owned()
        } else if shown.installing {
            t(shown.install_text.clone())
        } else if !shown.install_error.is_empty() {
            t(shown.install_error.clone())
        } else if shown.status == UpdateStatus::Failed {
            t(shown.error.clone())
        } else if shown.status == UpdateStatus::Available {
            t(shown.install_note.clone())
        } else if !shown.manager.is_empty() {
            t(format!("{} updates this copy.", shown.manager))
        } else {
            String::new()
        };
        if !note.is_empty() {
            let failed = !shown.installing && !shown.install_error.is_empty();
            words = words.push(text(note).size(14).color(if failed {
                theme.danger_text
            } else {
                theme.muted
            }));
        }
        let button: Element<'a, Message> = if held {
            action(
                theme,
                tr("Leave the call and restart"),
                Kind::Primary,
                Some(Message::Updates(Updates::RestartNow)),
            )
            .into()
        } else if shown.installing {
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                shown
                    .can_cancel
                    .then_some(Message::Updates(Updates::Cancel)),
            )
            .into()
        } else if shown.status == UpdateStatus::Available && shown.can_install {
            action(
                theme,
                tr("Update and restart"),
                Kind::Primary,
                Some(Message::Updates(Updates::Install)),
            )
            .into()
        } else if shown.status == UpdateStatus::Available {
            action(
                theme,
                tr("Download"),
                Kind::Primary,
                Some(Message::Updates(Updates::View)),
            )
            .into()
        } else {
            action(
                theme,
                tr("Check for updates"),
                Kind::Plain,
                (shown.status != UpdateStatus::Checking)
                    .then_some(Message::Updates(Updates::CheckNow)),
            )
            .into()
        };
        let mut body = column![form::beside(words, button)].spacing(12);
        if shown.status == UpdateStatus::Available && !shown.notes.is_empty() {
            body = body.push(text(shown.notes).size(14).color(theme.secondary));
        }
        let on = self.cx.layout.prefs.checks_updates();
        body = body.push(
            form::switch(
                tr("Check for updates automatically"),
                on,
                Some(Message::Settings(Event::Pref(super::Pref::CheckUpdates(
                    !on,
                )))),
            )
            .description(tr("A notification tells you when a new version is out."))
            .view(self.cx.look),
        );
        let nightlies = self.cx.layout.prefs.update_nightlies;
        body = body.push(
            form::switch(
                tr("Update nightlies"),
                nightlies,
                Some(Message::Settings(Event::Pref(super::Pref::Nightlies(
                    !nightlies,
                )))),
            )
            .description(tr(
                "Offer the nightly builds too, made from the newest code: first to have changes, and less tested.",
            ))
            .view(self.cx.look),
        );
        if shown.can_go_back {
            let back = self.cx.layout.prefs.update_goes_back;
            body = body.push(
                form::switch(
                    tr("Go back if a new version doesn't start"),
                    back,
                    Some(Message::Settings(Event::Pref(super::Pref::UpdateGoesBack(
                        !back,
                    )))),
                )
                .description(tr(
                    "If a new version crashes or doesn't open three times in a row, the one before comes back by itself. Until the new one has run for three minutes, BACKCORD keeps the old program beside it.",
                ))
                .view(self.cx.look),
            );
        }
        if shown.can_go_back && !shown.installing {
            body = body
                .push(form::rule(theme))
                .push(crate::updates::go_back_part(theme, &self.s.going_back));
        }
        Some(form::card(theme, body))
    }
}
