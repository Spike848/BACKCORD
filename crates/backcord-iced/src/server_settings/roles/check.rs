//! Who loses what, over Roles and Members: for a role's unsaved
//! permissions, a role about to be deleted, or roles taken from members,
//! who loses each permission, who gains it, who keeps it through another
//! role, and the channels that stop or start showing. The core works it out
//! (`role_check.rs`); this only says it, and never holds a save back.

use backcord_core::{
    application::{ROLE_PERMISSIONS, RoleCheckPanel, RoleInput, ServerSettings, SettingsPage},
    chat::{RoleChanged, RoleCheck, RoleCheckAsk},
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Element, Length,
    widget::{Space, column, container, row, text},
};

use super::{DIALOG, input};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::{BOLD, SEMIBOLD},
    form,
    server_settings::View,
    widgets::scroll_view,
};

/// The most names a line says before it counts the rest.
const NAMED: usize = 10;
/// What the panel leaves of the window's height, and its title and buttons.
const ROOM: f32 = 240.0;

/// What opens the panel, for a button beside what it's about.
pub(in crate::server_settings) fn open(ask: RoleCheckAsk) -> Message {
    input(RoleInput::Check(Some(ask)))
}

/// Names on a line, the rest of them counted.
fn named(names: &[String]) -> String {
    let mut line = names
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > NAMED {
        line.push(' ');
        line.push_str(&tf("and {} more", &[(names.len() - NAMED).to_string()]));
    }
    line
}

/// What becomes of a permission, in lines.
fn lines(changed: &RoleChanged) -> Vec<String> {
    let mut lines = Vec::new();
    if !changed.lose.is_empty() {
        lines.push(tf("Lose it: {}", &[named(&changed.lose)]));
    }
    if !changed.gain.is_empty() {
        lines.push(tf("Gain it: {}", &[named(&changed.gain)]));
    }
    if !changed.keep.is_empty() {
        let kept: Vec<String> = changed
            .keep
            .iter()
            .map(|(name, from)| {
                let from = from.as_deref().unwrap_or(tr("Server Owner"));
                format!("{name} ({from})")
            })
            .collect();
        lines.push(tf("Keep it through another role: {}", &[named(&kept)]));
    }
    if lines.is_empty() {
        lines.push(
            match changed.given {
                Some(true) => tr("The role gives it now."),
                _ => tr("The role no longer gives it."),
            }
            .to_owned(),
        );
    }
    lines
}

/// A permission's name by its bit's number.
fn title(bit: u32) -> &'static str {
    ROLE_PERMISSIONS
        .iter()
        .flat_map(|group| group.permissions)
        .find(|info| info.bit == bit)
        .map_or("", |info| tr(info.title))
}

/// A permission's name, or its number when it's one BACKCORD doesn't know.
pub(in crate::server_settings) fn name(bit: u32) -> String {
    match title(bit) {
        "" => tf("Permission {}", &[bit.to_string()]),
        title => title.to_owned(),
    }
}

impl<'a> View<'a> {
    /// The panel, over the page's other dialogs, which wait under it.
    pub(in crate::server_settings) fn role_check(
        self,
        core: &'a ServerSettings,
        panel: &'a RoleCheckPanel,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let found: Element<'a, Message> = match &panel.result {
            None => form::coming(theme, tr("Loading...")),
            Some(Err(why)) => form::error(theme, t(why)).into(),
            Some(Ok(found)) => self.role_checked(core, &panel.ask, found),
        };
        // Someone else changed the role while this was open.
        let ask = match (&panel.ask, &core.page) {
            (RoleCheckAsk::Permissions { .. }, Some(SettingsPage::Roles(page))) => {
                page.permissions_ask().filter(|ask| *ask != panel.ask)
            }
            _ => None,
        };
        let again = ask.map(|ask| {
            action(
                theme,
                tr("Changed since: check again"),
                Kind::Plain,
                Some(open(ask)),
            )
        });
        let close = input(RoleInput::Check(None));
        let body = column![
            text(tr("Who loses what"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            container(scroll_view(found)).max_height((look.window.height - ROOM).max(80.0)),
            row![
                Space::new().width(Length::Fill),
                again,
                action(theme, tr("Close"), Kind::Primary, Some(close.clone())),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .padding(16);
        crate::dialog::panel(theme, body.into(), DIALOG, None, close)
    }

    /// What was found, permission by permission, then the channels.
    fn role_checked(
        self,
        core: &'a ServerSettings,
        ask: &RoleCheckAsk,
        found: &'a RoleCheck,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let role = match (&core.page, ask.role()) {
            (Some(SettingsPage::Roles(page)), Some(role)) => page
                .role(role)
                .map(|role| (role, page.is_everyone(&role.id))),
            _ => None,
        };
        let count = |many: usize| many.to_string();
        let who = match (role, &found.failed) {
            (Some((_, true)), _) => {
                tr("Everyone has this role: what other roles give isn't counted.").to_owned()
            }
            (_, Some(why)) => tf("Discord didn't say who has this role: {}", &[t(why)]),
            (Some((role, _)), None) if role.members > found.checked as u64 => tf(
                "{} people have this role. Discord lists only some of them: checked {}.",
                &[role.members.to_string(), count(found.checked)],
            ),
            _ => tf("{} people checked", &[count(found.checked)]),
        };
        let line = |words: String| {
            text(words)
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
        };
        let part = |heading: &'static str, words: Vec<String>| {
            column![
                text(heading)
                    .size(14)
                    .font(SEMIBOLD)
                    .color(theme.text)
                    .width(Length::Fill)
            ]
            .extend(words.into_iter().map(|words| line(words).into()))
            .spacing(2)
        };
        let mut parts = column![line(who)].spacing(12).width(Length::Fill);
        for changed in &found.permissions {
            parts = parts.push(part(title(changed.bit), lines(changed)));
        }
        let (gone, come) = if ask.role().is_some() {
            (
                tr("Channels that disappear for those with only this role"),
                tr("Channels that appear for those with only this role"),
            )
        } else {
            (
                tr("Channels some of them no longer see"),
                tr("Channels some of them start to see"),
            )
        };
        for (heading, channels) in [(gone, &found.hidden), (come, &found.shown)] {
            if !channels.is_empty() {
                parts = parts.push(part(heading, vec![named(channels)]));
            }
        }
        if found.permissions.is_empty() && found.hidden.is_empty() && found.shown.is_empty() {
            parts = parts.push(line(tr("Nothing changes for anyone.").to_owned()));
        }
        parts.into()
    }
}
