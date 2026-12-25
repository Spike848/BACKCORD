//! Clean Up Inactive Group DMs (`state.clean_up`), as Discord's dialog
//! has it: the group DMs quiet for about six months, each with its icon,
//! name, people and when it was last active, ticked to leave; Select All,
//! newest or oldest first, and Leave N Group DMs Silently. What it shows
//! and holds is the core's.

use backcord_core::application::{CleanUp, CleanUpInput, InactiveGroup};
use backcord_iced_kit::{
    i18n::{t, tr},
    widgets::scroll_view,
};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, row, text},
};

use super::{Event, View, message};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    dialog::buttons,
    elide::elide,
    fonts::{BOLD, MEDIUM},
    form,
    pictures::Face,
    widgets::press::{Role, key_row},
};

/// The dialog's width, a group's row, and how tall the list gets before
/// it scrolls.
const WIDTH: f32 = 480.0;
const ROW: f32 = 52.0;
const LIST_HEIGHT: f32 = 360.0;
/// The most rows drawn: as many as Select All ticks, so none is left
/// unseen.
pub(super) const SHOWN: usize = backcord_core::application::CLEAN_UP_MOST;

fn clean_up(input: CleanUpInput) -> Message {
    message(Event::CleanUp(input))
}

impl<'a> View<'a> {
    pub(super) fn clean_up_view(self) -> Option<Element<'a, Message>> {
        let dialog = self.cx.state.clean_up.as_ref()?;
        let theme = self.cx.look.theme;
        let close = clean_up(CleanUpInput::Close);
        let mut body = vec![
            self.cx
                .look
                .dialog_head(tr("Clean Up Inactive Group DMs"), close.clone()),
            form::note(
                theme,
                if dialog.everyone {
                    tr(
                        "Leave up to 1,000 Group DMs at once without notifying anyone. All your Group DMs are shown.",
                    )
                } else {
                    tr(
                        "Leave up to 1,000 Group DMs at once without notifying anyone. Only Group DMs inactive for ~6 months are shown.",
                    )
                },
            ),
            // Leave All Groups: every group listed, not only the quiet ones.
            container(
                action(
                    theme,
                    if dialog.everyone {
                        tr("Show Only Inactive")
                    } else {
                        tr("Show All Group DMs")
                    },
                    Kind::Plain,
                    (!dialog.leaving).then(|| clean_up(CleanUpInput::Everyone(!dialog.everyone))),
                )
                .small(),
            )
            .into(),
        ];
        if dialog.groups.is_empty() {
            body.push(
                column![
                    text(tr("No Group DMs to Clean Up"))
                        .size(16)
                        .font(BOLD)
                        .color(theme.text),
                    text(tr("Looks like everything is tidy already."))
                        .size(14)
                        .color(theme.muted),
                ]
                .spacing(4)
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into(),
            );
            body.push(buttons([action(
                theme,
                tr("Close"),
                Kind::Primary,
                Some(close.clone()),
            )
            .into()]));
            return Some(self.cx.look.framed(body, WIDTH, close));
        }
        body.push(self.clean_up_bar(dialog));
        let mut list = column![].spacing(2);
        for group in dialog.groups.iter().take(SHOWN) {
            let picked = dialog.picked.contains(&group.room);
            list = list.push(self.inactive_row(group, picked, !dialog.leaving));
        }
        body.push(
            scroll_view(list.padding(iced::Padding::ZERO.right(12)))
                .height(Length::Fixed(
                    (dialog.groups.len().min(SHOWN) as f32 * (ROW + 2.0)).min(LIST_HEIGHT),
                ))
                .into(),
        );
        if let Some(error) = &dialog.error {
            body.push(form::note_in(t(error), theme.danger_text));
        }
        let count = dialog.picked.len();
        let leave = match count {
            0 => tr("Leave Group DMs Silently").to_owned(),
            1 => tr("Leave 1 Group DM Silently").to_owned(),
            count => t(format!("Leave {count} Group DMs Silently")),
        };
        let ready = count > 0 && !dialog.leaving;
        body.push(buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                (!dialog.leaving).then(|| close.clone()),
            )
            .into(),
            action(
                theme,
                leave,
                Kind::Danger,
                ready.then(|| clean_up(CleanUpInput::Leave)),
            )
            .into(),
        ]));
        let outside = if dialog.leaving {
            Message::Nothing
        } else {
            close
        };
        Some(self.cx.look.framed(body, WIDTH, outside))
    }

    /// Select All or Unselect All, and the order: Newest or Oldest.
    fn clean_up_bar(self, dialog: &'a CleanUp) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let all = !dialog.picked.is_empty()
            && dialog.picked.len()
                >= dialog
                    .groups
                    .len()
                    .min(backcord_core::application::CLEAN_UP_MOST);
        let open = !dialog.leaving;
        let pick_all = action(
            theme,
            if all {
                tr("Unselect All")
            } else {
                tr("Select All")
            },
            Kind::Plain,
            open.then(|| clean_up(CleanUpInput::All(!all))),
        )
        .small();
        let sort = |label: &'static str, newest: bool| {
            action(
                theme,
                tr(label),
                if dialog.newest_first == newest {
                    Kind::Primary
                } else {
                    Kind::Plain
                },
                Some(clean_up(CleanUpInput::Newest(newest))),
            )
            .small()
        };
        row![
            container(pick_all).width(Length::Fill),
            text(tr("Sort")).size(14).color(theme.muted),
            sort("Newest", true),
            sort("Oldest", false),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// A group: its icon, its name, its people and when it was last
    /// active, and its box, the whole row ticking it.
    fn inactive_row(
        self,
        group: &'a InactiveGroup,
        picked: bool,
        open: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let detail = format!(
            "{} · {}",
            t(format!("{} Members", group.people)),
            t(format!(
                "Last active {}",
                backcord_core::clock::profile_day(group.active_ms / 1000)
            )),
        );
        let content = row![
            self.cx
                .face(Face::new(group.avatar.as_deref(), &group.name, 32.0)),
            column![
                elide(group.name.as_str())
                    .size(16)
                    .font(MEDIUM)
                    .color(theme.text),
                elide(detail).size(13).color(theme.muted),
            ]
            .width(Length::Fill),
            self.cx.look.checkbox(picked, false),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let pick = open.then(|| clean_up(CleanUpInput::Pick(group.room.clone())));
        key_row(
            group.name.as_str(),
            Role::Switch(picked),
            theme.accent,
            pick.clone(),
            button(
                container(content)
                    .padding([0, 8])
                    .height(ROW)
                    .align_y(Alignment::Center),
            )
            .padding(0)
            .width(Length::Fill)
            .on_press_maybe(pick)
            .style(controls::lit_style(None, theme.hover, 6.0)),
        )
    }
}
