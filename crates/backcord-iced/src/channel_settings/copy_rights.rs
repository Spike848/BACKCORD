//! Copy to Other Channels, over Channel Permissions: how the channel's
//! rights go to others (added to theirs, or in place of them), whose, and
//! to which channels, each with what it would change. While they go, the
//! page says how far it is, with Stop.

use backcord_core::{
    application::{ChannelSettingsScreen, CopyBlock, CopyRights, CopyRightsInput, CopyTarget},
    chat::PacedKind,
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::widget::column;

use super::*;
use crate::widgets::press::{Role, key_row};

const SEARCH: &str = "copy-rights-search";
/// The dialog, and what the window keeps round it.
const WIDTH: f32 = 520.0;
const HEIGHT: f32 = 640.0;
const ROOM: f32 = 40.0;

fn copy(change: CopyRightsInput) -> Message {
    input(ChannelInput::Copy(change))
}

/// What copying does to a channel, or why it can't be.
fn effect(target: &CopyTarget) -> String {
    match target.blocked {
        Some(CopyBlock::NotAllowed) => return tr("You can't change its permissions").to_owned(),
        Some(CopyBlock::NotHeld) => {
            return tr("Would change a permission you don't have").to_owned();
        }
        Some(CopyBlock::ShutsOut) => return tr("Would shut you out").to_owned(),
        None if target.changes == 0 => return tr("Already the same").to_owned(),
        None => {}
    }
    let mut parts = vec![tf(
        "{} roles or members change",
        &[target.changes.to_string()],
    )];
    match target.private {
        Some(true) => parts.push(tr("becomes private").to_owned()),
        Some(false) => parts.push(tr("no longer private: everyone will see it").to_owned()),
        None => {}
    }
    if target.unlinked {
        parts.push(tr("no longer follows its category").to_owned());
    }
    parts.join(" · ")
}

impl<'a> View<'a> {
    /// Permissions' button that opens the dialog; while channels change, how
    /// far it is, with Stop.
    pub(super) fn copy_line(self, ready: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let going = self
            .cx
            .state
            .paced
            .as_ref()
            .filter(|run| run.kind == PacedKind::Channels);
        let line = match going {
            Some(run) => row![
                text(tf(
                    "Changing channels: {} of {}…",
                    &[(run.done + run.failed).to_string(), run.total.to_string()],
                ))
                .size(14)
                .color(theme.secondary),
                action(
                    theme,
                    tr("Stop"),
                    Kind::Ghost,
                    Some(Message::StopPaced(PacedKind::Channels)),
                )
                .small()
            ],
            None => row![
                action(
                    theme,
                    tr("Copy to Other Channels…"),
                    Kind::Ghost,
                    ready.then(|| copy(CopyRightsInput::Open)),
                )
                .small()
            ],
        };
        line.spacing(form::TIGHT).align_y(Alignment::Center).into()
    }

    /// The dialog.
    pub(super) fn copy_rights(
        self,
        core: &'a ChannelSettingsScreen,
        copying: &'a CopyRights,
        channel: String,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let ways = [
            (
                "Add to Theirs",
                "The picked channels keep their permissions, but for the roles and members ticked here.",
            ),
            (
                "Exactly the Same",
                "The picked channels lose their own permissions and get these.",
            ),
        ];
        let ways = form::options(
            theme,
            ways.into_iter()
                .map(|(title, description)| form::Choice {
                    title: tr(title).into(),
                    description: tr(description).into(),
                    colour: None,
                    offered: true,
                })
                .collect(),
            Some(usize::from(copying.replace)),
            true,
            |way| copy(CopyRightsInput::Replace(way == 1)),
        );
        let mut list = column![].width(Length::Fill);
        if !copying.replace {
            list = list.push(form::heading(theme, tr("ROLES AND MEMBERS TO ADD")));
            let has = |id: &str| core.permissions.original.iter().any(|known| known.id == id);
            for overwrite in app.listed_overwrites() {
                if !has(&overwrite.id) {
                    continue;
                }
                let ticked = copying.who.contains(&overwrite.id);
                let name = app.overwrite_name(&core.room, &overwrite);
                list = list.push(self.copy_row(
                    name,
                    ticked,
                    None,
                    None,
                    Some(copy(CopyRightsInput::Who(overwrite.id))),
                ));
            }
        }
        let groups = app.copy_groups();
        if groups.is_empty() {
            list = list.push(form::note(theme, tr("No channel found")));
        }
        for group in groups {
            let open: Vec<String> = group
                .targets
                .iter()
                .filter(|target| target.blocked.is_none())
                .map(|target| target.room.clone())
                .collect();
            let all = !open.is_empty() && open.iter().all(|room| copying.picked.contains(room));
            list = list.push(
                self.copy_row(
                    group
                        .category
                        .unwrap_or_else(|| tr("No category").to_owned())
                        .to_uppercase(),
                    all,
                    None,
                    None,
                    (!open.is_empty()).then(|| copy(CopyRightsInput::Tick(open))),
                ),
            );
            for target in group.targets {
                let icon = if target.voice {
                    Icon::Volume
                } else {
                    Icon::Hash
                };
                let does = effect(&target);
                let ticked = target.blocked.is_none() && copying.picked.contains(&target.room);
                let press = target
                    .blocked
                    .is_none()
                    .then(|| copy(CopyRightsInput::Tick(vec![target.room])));
                list = list.push(self.copy_row(target.name, ticked, Some(icon), Some(does), press));
            }
        }
        let going = app.copy_going().len();
        let close = copy(CopyRightsInput::Close);
        let answers = row![
            action(theme, tr("Cancel"), Kind::Ghost, Some(close.clone())),
            action(
                theme,
                tf("Copy to {} channels", &[going.to_string()]),
                Kind::Primary,
                (going > 0).then(|| copy(CopyRightsInput::Go)),
            )
        ]
        .spacing(form::TIGHT);
        let body = column![
            elide(tf("Copy permissions of {}", &[channel]))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            ways,
            controls::field(
                theme,
                SEARCH,
                tr("Find a channel or category"),
                &copying.query,
                false,
                true
            )
            .size(14)
            .padding([10.9, 12.0])
            .on_input(|text| copy(CopyRightsInput::Find(text))),
            scroll_view(list).height(Length::Fill),
            container(answers).align_right(Length::Fill)
        ]
        .spacing(12)
        .padding(16)
        .height(Length::Fill);
        let height = HEIGHT.min(self.cx.look.window.height - ROOM);
        crate::dialog::panel(theme, body.into(), WIDTH, Some(height), close)
    }

    /// A row to tick, its name over what it does; greyed without a `press`.
    fn copy_row(
        self,
        name: String,
        ticked: bool,
        icon: Option<Icon>,
        does: Option<String>,
        press: Option<Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ink = if press.is_some() {
            theme.text
        } else {
            theme.muted
        };
        let words = match &does {
            Some(does) => format!("{name}, {does}"),
            None => name.clone(),
        };
        let under = icon.is_some();
        let mut line = row![self.cx.look.checkbox(ticked, false)]
            .spacing(10)
            .align_y(Alignment::Center);
        if let Some(icon) = icon {
            line = line.push(self.cx.look.glyph(icon, 16, theme.muted));
        }
        let line = line.push(
            column![elide(name).size(14).color(ink)]
                .push(does.map(|does| text(does).size(12).color(theme.muted).width(Length::Fill)))
                .width(Length::Fill),
        );
        key_row(
            words,
            Role::Switch(ticked),
            theme.text,
            press.clone(),
            button(line)
                .padding(Padding {
                    top: 6.0,
                    bottom: 6.0,
                    left: if under { 20.0 } else { 6.0 },
                    right: 6.0,
                })
                .width(Length::Fill)
                .on_press_maybe(press)
                .style(controls::lit_style(None, theme.hover, 4.0)),
        )
    }
}
