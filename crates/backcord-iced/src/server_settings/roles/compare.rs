//! Two roles side by side, over Roles: the permissions they don't share
//! first, then the channels where their overrides differ, then what's the
//! same. The core works it out (`role_compare.rs`); nothing changes here.

use backcord_core::application::{
    ComparedChannel, RoleCompare, RoleInput, RolesPage, ServerSettings, SettingsPage,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length,
    widget::{Space, column, container, row, text},
};

use super::{check, input, role_colour};
use crate::{
    app::Message,
    controls::{Kind, action},
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    form,
    server_settings::{Drop, Event, View, message},
    widgets::scroll_view,
};

/// The panel at its widest, and what it leaves of the window beside it.
const WIDE: f32 = 600.0;
const BESIDE: f32 = 80.0;
/// What it leaves of the window's height, with its title, roles and button.
const ROOM: f32 = 320.0;
/// A role's column.
const SIDE: f32 = 116.0;
/// Administrator's bit, which gives all the others.
const ADMINISTRATOR: u32 = 3;

/// What opens the panel, on the first two roles; none with fewer.
pub(super) fn open(page: &RolesPage) -> Option<Message> {
    let mut roles = page.original.roles.iter().map(|role| role.id.clone());
    let first = [roles.next()?, roles.next()?];
    Some(input(RoleInput::Compare(Some(first))))
}

fn right(state: Option<bool>) -> &'static str {
    tr(match state {
        Some(true) => "Allowed",
        Some(false) => "Denied##right",
        None => "Not set",
    })
}

impl<'a> View<'a> {
    pub(in crate::server_settings) fn role_compare(
        self,
        core: &'a ServerSettings,
        panel: &'a RoleCompare,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let page = match &core.page {
            Some(SettingsPage::Roles(page)) => Some(&**page),
            _ => None,
        };
        let roles = page.map_or(&[][..], |page| page.original.roles.as_slice());
        let choice = |side: usize, drop: Drop| {
            let panel_roles = panel.roles.clone();
            let ids: Vec<String> = roles.iter().map(|role| role.id.clone()).collect();
            form::dropdown(
                roles.iter().map(|role| role.name.clone()).collect(),
                roles.iter().position(|role| role.id == panel.roles[side]),
                self.s.open == Some(drop),
                message(Event::Drop(drop)),
                move |at| {
                    let mut chosen = panel_roles.clone();
                    if let Some(id) = ids.get(at) {
                        chosen[side].clone_from(id);
                    }
                    input(RoleInput::Compare(Some(chosen)))
                },
            )
            .marks(
                roles
                    .iter()
                    .map(|role| Some(form::Mark::Dot(role_colour(role.color)))),
            )
            .view(look)
        };
        let close = input(RoleInput::Compare(None));
        let body = column![
            text(tr("Compare Roles"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            form::halves(choice(0, Drop::CompareLeft), choice(1, Drop::CompareRight)),
            container(scroll_view(self.compared(page, panel)))
                .max_height((look.window.height - ROOM).max(80.0)),
            row![
                Space::new().width(Length::Fill),
                action(theme, tr("Close"), Kind::Primary, Some(close.clone())),
            ],
        ]
        .spacing(12)
        .padding(16);
        let wide = (look.window.width - BESIDE).clamp(280.0, WIDE);
        crate::dialog::panel(theme, body.into(), wide, None, close)
    }

    /// What they don't share, then what's the same.
    fn compared(self, page: Option<&'a RolesPage>, panel: &'a RoleCompare) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let line = move |name: String, sides: [&'a str; 2]| {
            let side = |words: &'a str| {
                container(elide(words).size(14).color(theme.secondary)).width(SIDE)
            };
            row![
                text(name)
                    .size(14)
                    .color(theme.text)
                    .width(Length::Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
                side(sides[0]),
                side(sides[1]),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        };
        let names = [0, 1].map(|side| {
            page.and_then(|page| page.role(&panel.roles[side]))
                .map_or("", |role| role.name.as_str())
        });
        let mut parts = column![line(String::new(), names)]
            .spacing(8)
            .width(Length::Fill);

        let all = panel
            .permissions
            .iter()
            .any(|one| one.bit == ADMINISTRATOR && one.has != [false, false]);
        if all {
            parts = parts.push(form::note(
                theme,
                tr("A role with Administrator has every permission in every channel, whatever else is set."),
            ));
        }
        parts = parts.push(form::heading(theme, tr("PERMISSIONS THAT DIFFER")));
        let mut differ = false;
        for one in panel
            .permissions
            .iter()
            .filter(|one| one.has[0] != one.has[1])
        {
            differ = true;
            let sides = one.has.map(|has| tr(if has { "Yes" } else { "No" }));
            parts = parts.push(line(check::name(one.bit), sides));
        }
        if !differ {
            parts = parts.push(form::note(theme, tr("Both give the same permissions.")));
        }

        parts = parts.push(form::heading(theme, tr("CHANNELS THAT DIFFER")));
        if panel.channels.is_empty() {
            parts = parts.push(form::note(
                theme,
                tr("No channel or category sets anything different for them."),
            ));
        }
        for ComparedChannel {
            name,
            category,
            rights,
        } in &panel.channels
        {
            let kind = category.then(|| text(tr("Category")).size(12).color(theme.muted));
            parts = parts.push(
                row![
                    text(name.as_str())
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.text)
                        .wrapping(text::Wrapping::WordOrGlyph)
                ]
                .push(kind)
                .spacing(8)
                .align_y(Alignment::Center),
            );
            for (bit, states) in rights {
                parts = parts.push(line(check::name(*bit), states.map(right)));
            }
        }

        // What's the same takes a line for each kind, not one each.
        let permissions = |has: bool| {
            panel
                .permissions
                .iter()
                .filter(|one| one.has == [has, has])
                .map(|one| check::name(one.bit))
                .collect::<Vec<_>>()
                .join(", ")
        };
        for (heading, words) in [
            (tr("BOTH GIVE"), permissions(true)),
            (tr("NEITHER GIVES"), permissions(false)),
            (tr("SAME OVERRIDES IN"), panel.same.join(", ")),
        ] {
            if !words.is_empty() {
                parts = parts
                    .push(form::heading(theme, heading))
                    .push(form::note(theme, words));
            }
        }
        parts.into()
    }
}
