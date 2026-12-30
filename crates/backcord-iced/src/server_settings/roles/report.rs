//! The two lists over Roles that change nothing: roles with a lot of power,
//! each with what it lets its holders do, and roles nobody uses. The core
//! works them out (`role_report.rs`); a click on one opens the role, and
//! what can't be known is said first.

use backcord_core::application::{
    RoleFinding, RoleFindings, RoleInput, RoleReport, RoleWhy, ServerSettings,
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Element, Length,
    widget::{Space, column, container, row, text},
};

use super::{DIALOG, Event, check, input, link, local};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::{BOLD, SEMIBOLD},
    form,
    server_settings::View,
    widgets::scroll_view,
};

/// The most channels a line names before it counts the rest.
const NAMED: usize = 5;
/// What the panel leaves of the window's height, and its title and buttons.
const ROOM: f32 = 240.0;

/// Channels' names on a line, the rest of them counted.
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

/// Permissions' names by their bits' numbers.
fn titles(bits: &[u32]) -> String {
    let titles: Vec<String> = bits.iter().map(|bit| check::name(*bit)).collect();
    titles.join(", ")
}

/// Why a role is listed, in words.
fn why(why: &RoleWhy) -> String {
    match why {
        RoleWhy::Can(words) => tr(words).to_owned(),
        RoleWhy::Channels(names, bits) => {
            tf("Only in {}: {}", &[named(names), titles(bits)])
        }
        RoleWhy::Everyone => {
            tr("Every member has this role, also those who just joined.").to_owned()
        }
        RoleWhy::Bot => tr("A bot's role: whoever runs the bot can do this.").to_owned(),
        RoleWhy::Unheld => {
            tr("Nobody holds it, and no channel's permissions name it.").to_owned()
        }
        RoleWhy::UnheldIn(names) => tf(
            "Nobody holds it, but it's in the permissions of {}.",
            &[named(names)],
        ),
        RoleWhy::GivesNothing => tr(
            "It has no colour and no place of its own in the member list, and gives nothing that everyone doesn't have.",
        )
        .to_owned(),
    }
}

impl<'a> View<'a> {
    /// What opens each list, over the roles.
    pub(super) fn role_reports(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let open = |label, report| {
            link(
                theme,
                label,
                theme.link,
                Some(input(RoleInput::Report(Some(report)))),
            )
        };
        row![
            open(tr("Roles with a lot of power"), RoleReport::Powerful),
            open(tr("Roles nobody uses"), RoleReport::Unused),
        ]
        .spacing(16)
        .wrap()
        .into()
    }

    /// One of the lists, over the roles.
    pub(in crate::server_settings) fn role_report(
        self,
        core: &'a ServerSettings,
        report: RoleReport,
        found: &RoleFindings,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let (title, says, none) = match report {
            RoleReport::Powerful => (
                tr("Roles with a lot of power"),
                tr(
                    "What each lets the people who hold it do. BACKCORD can't tell who needs it: that's yours to judge. This list changes nothing.",
                ),
                tr("No role can do more than write and talk."),
            ),
            RoleReport::Unused => (
                tr("Roles nobody uses"),
                tr(
                    "This list changes and deletes nothing. It can't know whether a bot gives a role, whether AutoMod, onboarding, an emoji or a command names it, or when it was last used: check before you delete one.",
                ),
                tr("Every role is held and gives something."),
            ),
        };
        let note = |words: String| {
            text(words)
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
        };
        let mut list = column![note(says.to_owned())]
            .spacing(12)
            .width(Length::Fill);
        if found.managed > 0 {
            list = list.push(note(tf(
                "Not listed, as Discord or an app gives them: {}",
                &[found.managed.to_string()],
            )));
        }
        if found.parts.is_empty() {
            list = list.push(note(none.to_owned()));
        }
        for &(heading, ref roles) in &found.parts {
            list = list.push(form::heading(theme, tr(heading)));
            for role in roles {
                list = list.push(self.role_finding(role));
            }
        }
        // The rooms are Channel Health's, which asks Discord nothing.
        let rooms = (report == RoleReport::Unused).then(|| {
            action(
                theme,
                tr("Channels nobody uses"),
                Kind::Plain,
                Some(local(Event::Health(core.server.clone()))),
            )
        });
        let close = input(RoleInput::Report(None));
        let body = column![
            text(title).size(20).font(BOLD).color(theme.text),
            container(scroll_view(list)).max_height((look.window.height - ROOM).max(80.0)),
            row![
                rooms,
                Space::new().width(Length::Fill),
                action(theme, tr("Close"), Kind::Primary, Some(close.clone())),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .padding(16);
        crate::dialog::panel(theme, body.into(), DIALOG, None, close)
    }

    /// A role listed: its name, which opens it, how many hold it, and why.
    fn role_finding(self, role: &RoleFinding) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let line = |words: String| {
            text(words)
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
        };
        let held = (!role.why.contains(&RoleWhy::Everyone)).then(|| {
            line(if role.members == 1 {
                tr("1 person holds it").to_owned()
            } else {
                tf("{} people hold it", &[role.members.to_string()])
            })
        });
        let name = iced::widget::button(
            text(role.name.clone())
                .size(15)
                .font(SEMIBOLD)
                .wrapping(text::Wrapping::WordOrGlyph),
        )
        .padding(0)
        .on_press(input(RoleInput::Open(Some(role.id.clone()))))
        .style(crate::controls::ink_style(theme.text, theme.link));
        let name = crate::widgets::press::key_button(
            role.name.as_str(),
            theme.text,
            4.0,
            Some(input(RoleInput::Open(Some(role.id.clone())))),
            name,
        );
        column![name]
            .push(held)
            .extend(role.why.iter().map(|reason| line(why(reason)).into()))
            .spacing(2)
            .width(Length::Fill)
            .into()
    }
}
