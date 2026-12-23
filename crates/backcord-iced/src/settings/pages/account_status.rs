//! Account Status, as Discord's page has it: the account's standing (all
//! good, limited, very limited, at risk or suspended) with what it means
//! and Discord's Terms of Service and Community Guidelines, the violations
//! still counting and those expired, each with what Discord did, until
//! when it counts and whether a review can be asked for (here, on
//! Discord's web form, or by confirming the age), and the age group. The
//! core reads the standing (`AppState::security`) each time the page
//! shows.

use backcord_core::application::AccountDialog;
use backcord_core::chat::{Appeal, StandingState, Violation};
use iced::{
    Element, Length,
    widget::{column, text},
};

use super::account_security::{SecurityEvent, security};
use crate::settings::Page;
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::BOLD,
    form,
};

/// Discord's rules, and its pages on how they're enforced and on asking
/// for a review on the web.
const TERMS: &str = "https://discord.com/terms";
const GUIDELINES: &str = "https://discord.com/guidelines";
const WARNING_SYSTEM: &str = "https://support.discord.com/hc/articles/18210965981847";
const WEB_REVIEW: &str = "https://support.discord.com/hc/requests/new";

impl<'a> Page<'a> {
    pub(in crate::settings) fn account_status_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let shown = &self.cx.state.security;
        let link = |words: &'static str, page: &str, kind| -> Element<'a, Message> {
            action(
                theme,
                tr(words),
                kind,
                Some(security(SecurityEvent::Link(page.to_owned()))),
            )
            .into()
        };
        let mut parts = vec![form::title(theme, tr("Account Status"))];
        if !self.linked() && !self.cx.state.preview {
            parts.push(form::note(
                theme,
                tr("Link a Discord account to see this page."),
            ));
            return form::page(parts);
        }
        if let Some(notice) = &shown.notice {
            parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::t(notice.clone()),
            ));
        }
        let standing = &shown.standing;
        if standing.error.is_some() {
            parts.push(form::beside(
                form::error(theme, tr("Something went wrong...")),
                action(
                    theme,
                    tr("Retry"),
                    Kind::Plain,
                    Some(security(SecurityEvent::LoadStanding)),
                ),
            ));
        }
        let Some(standing) = standing.value.as_ref() else {
            if shown.standing.error.is_none() {
                parts.push(form::coming(theme, tr("Loading...")));
            }
            return form::page(parts);
        };
        let (state, means) = match standing.state {
            StandingState::AllGood => (
                tr("Your account is all good"),
                tr(
                    "Thank you for upholding Discord's Terms of Service and Community Guidelines. If you have a violation, it will appear here.",
                ),
            ),
            StandingState::Limited => (
                tr("Your account is limited"),
                tr("You may lose access to some parts of Discord if you break the rules again."),
            ),
            StandingState::VeryLimited => (
                tr("Your account is very limited"),
                tr(
                    "You can't use some parts of Discord. You may be suspended if you break the rules again.",
                ),
            ),
            StandingState::AtRisk => (
                tr("Your account is at risk"),
                tr(
                    "You broke Discord's rules. You will be permanently suspended if you break them again.",
                ),
            ),
            StandingState::Suspended => (
                tr("Your account is suspended"),
                tr(
                    "Due to serious policy violations, your account is permanently suspended. You can no longer use Discord.",
                ),
            ),
        };
        let ink = if standing.state == StandingState::AllGood {
            crate::style::good(theme)
        } else {
            theme.danger_text
        };
        parts.push(form::card(
            theme,
            column![
                text(state).size(18).font(BOLD).color(ink),
                form::note(theme, means),
                form::buttons(vec![
                    link("Terms of Service", TERMS, Kind::Plain),
                    link("Community Guidelines", GUIDELINES, Kind::Plain),
                ]),
            ]
            .spacing(10),
        ));
        let now = backcord_core::clock::now_ms();
        let (active, expired): (Vec<&Violation>, Vec<&Violation>) = standing
            .violations
            .iter()
            .partition(|violation| violation.active(now));
        let mut list = vec![
            form::heading(
                theme,
                backcord_iced_kit::i18n::t(format!("ACTIVE VIOLATIONS — {}", active.len())),
            ),
            form::note(
                theme,
                tr("These affect your account status until they expire."),
            ),
        ];
        if active.is_empty() {
            list.push(form::note(
                theme,
                tr(
                    "Your account doesn't have any active violations. If you break Discord's rules, we'll let you know about it here.",
                ),
            ));
        }
        list.extend(
            active
                .iter()
                .map(|violation| self.violation(violation, true)),
        );
        parts.push(form::group(list));
        let mut list = vec![
            form::heading(
                theme,
                backcord_iced_kit::i18n::t(format!("EXPIRED VIOLATIONS — {}", expired.len())),
            ),
            form::note(theme, tr("These no longer affect your account status.")),
        ];
        if expired.is_empty() {
            list.push(form::note(
                theme,
                tr("Your account doesn't have any expired violations."),
            ));
        }
        list.extend(
            expired
                .iter()
                .map(|violation| self.violation(violation, false)),
        );
        parts.push(form::group(list));
        parts.push(form::buttons(vec![link(
            "Learn how Discord enforces its rules",
            WARNING_SYSTEM,
            Kind::Ghost,
        )]));
        parts.extend(self.age_rows());
        form::page(parts)
    }

    /// A violation's card: the rule broken, when, what Discord did, until
    /// when it counts, and asking for a review.
    fn violation(self, violation: &'a Violation, active: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let day = |ms: u64| backcord_core::clock::profile_day(ms / 1000);
        let headline = match &violation.server {
            Some(server) => t(format!(
                "Your server {} broke Discord's rules for {}",
                server, violation.description
            )),
            None => t(format!(
                "You broke Discord's rules for {}",
                violation.description
            )),
        };
        let mut card = column![text(headline).size(16).font(BOLD).color(theme.text)].spacing(6);
        if let Some(at) = violation.at {
            card = card.push(text(t(day(at))).size(14).color(theme.muted));
        }
        if !violation.actions.is_empty() {
            card = card.push(
                text(tr("WHAT THIS MEANS FOR YOU"))
                    .size(12)
                    .font(BOLD)
                    .color(theme.muted),
            );
            for done in &violation.actions {
                card = card.push(text(done.as_str()).size(14).color(theme.text));
            }
        }
        if active && let Some(expires) = violation.expires {
            card = card.push(form::note(
                theme,
                t(format!(
                    "This violation affects your account status until {}",
                    day(expires)
                )),
            ));
        }
        let ask = |words: &'static str, message| {
            form::beside(
                form::note(theme, tr("Did we make a mistake?")),
                action(theme, tr(words), Kind::Plain, Some(message)),
            )
        };
        match violation.appeal {
            Appeal::InApp => {
                card = card.push(ask(
                    "Let us know",
                    security(SecurityEvent::EditFor(
                        AccountDialog::Review,
                        violation.id.clone(),
                    )),
                ));
            }
            Appeal::Web => {
                card = card.push(ask(
                    "Request a review",
                    security(SecurityEvent::Link(WEB_REVIEW.to_owned())),
                ));
            }
            Appeal::AgeCheck => {
                card = card.push(form::beside(
                    form::note(
                        theme,
                        tr("Confirm you meet the minimum age requirement in your region"),
                    ),
                    action(
                        theme,
                        tr("Confirm Age"),
                        Kind::Plain,
                        Some(security(SecurityEvent::Edit(Some(
                            AccountDialog::VerifyAge,
                        )))),
                    ),
                ));
            }
            Appeal::Pending => {
                card = card.push(form::note(
                    theme,
                    tr("You requested a review of this violation."),
                ));
            }
            Appeal::Upheld => {
                card = card.push(form::note(
                    theme,
                    tr("Discord reviewed this violation and kept it."),
                ));
            }
            Appeal::Removed => {
                card = card.push(form::note(
                    theme,
                    tr("Discord removed this violation after a review."),
                ));
            }
            Appeal::No if active => {
                card = card.push(form::note(theme, tr("This violation can't be reviewed.")));
            }
            Appeal::No => {}
        }
        if let Some(explainer) = &violation.explainer {
            card = card.push(form::buttons(vec![
                action(
                    theme,
                    tr("Learn more about this policy"),
                    Kind::Ghost,
                    Some(security(SecurityEvent::Link(explainer.clone()))),
                )
                .into(),
            ]));
        }
        form::card(theme, card.width(Length::Fill))
    }
}
