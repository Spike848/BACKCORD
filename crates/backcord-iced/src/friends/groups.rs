//! The dialog that makes or edits a friend group, as Phoenix's Create
//! Friend Group and Edit Friend Group: its name, the friends in it ticked
//! from the whole list, and for one made before, Delete Group. Groups are
//! kept on this device only (`sections::FriendsList::groups`).

use std::collections::BTreeSet;

use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, row, text},
};

use crate::{
    app::Message,
    controls::{Kind, action, field, lit_style},
    dialog::dialog,
    fonts::BOLD,
    widgets::press::{Role, key_row},
};

use super::Event;

/// The name's field.
pub const GROUP_FIELD: &str = "friend-group-name";
/// The longest name a group takes, as Discord's group DM names.
pub const NAME_LENGTH: usize = 100;
/// The dialog's width, and the most its list of friends takes.
const WIDTH: f32 = 440.0;
const LIST_HEIGHT: f32 = 320.0;
/// A friend's row in it.
const ROW: f32 = 38.0;

/// A group being made (no id yet) or edited: its name and friends.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub id: Option<String>,
    pub name: String,
    pub users: BTreeSet<String>,
}

/// The dialog, while a group is being made or edited.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let draft = ctx.friends.group.as_ref()?;
    let theme = ctx.look.theme;
    let ready = !draft.name.trim().is_empty();
    let mut name = field(
        theme,
        GROUP_FIELD,
        tr("Group Name"),
        &draft.name,
        false,
        true,
    )
    .on_input(|name| Message::Friends(Event::GroupName(name)));
    if ready {
        name = name.on_submit(Message::Friends(Event::SaveGroup));
    }
    let mut friends: Vec<&backcord_core::chat::Friend> = ctx.state.friends.iter().collect();
    friends.sort_by_cached_key(|friend| friend.name.to_lowercase());
    // In a short window the list gives way, so the buttons stay in sight.
    let most = LIST_HEIGHT.min(ctx.look.window.height - 240.0).max(ROW);
    let tall = (friends.len() as f32 * ROW).min(most);
    let mut list = column![].spacing(2);
    for friend in friends {
        let ticked = draft.users.contains(&friend.id);
        let pick = Message::Friends(Event::GroupMember(friend.id.clone()));
        list = list.push(key_row(
            friend.name.as_str(),
            Role::Switch(ticked),
            theme.accent,
            Some(pick.clone()),
            button(
                row![
                    ctx.look.checkbox(ticked, false),
                    crate::elide::elide(friend.name.as_str())
                        .size(16)
                        .color(theme.text)
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .on_press(pick)
            .style(lit_style(None, theme.hover, 6.0)),
        ));
    }
    let mut buttons = row![].spacing(8).align_y(Alignment::Center);
    if draft.id.is_some() {
        buttons = buttons.push(action(
            theme,
            tr("Delete Group"),
            Kind::Danger,
            Some(Message::Friends(Event::DeleteGroup)),
        ));
    }
    buttons = buttons
        .push(Space::new().width(Length::Fill))
        .push(action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(Message::Friends(Event::CloseGroup)),
        ))
        .push(action(
            theme,
            if draft.id.is_some() {
                tr("Save")
            } else {
                tr("Create")
            },
            Kind::Primary,
            ready.then_some(Message::Friends(Event::SaveGroup)),
        ));
    let body = column![
        text(if draft.id.is_some() {
            tr("Edit Friend Group")
        } else {
            tr("Create Friend Group")
        })
        .size(18)
        .font(BOLD)
        .color(theme.text),
        name,
        crate::widgets::scroll_view(list.padding(iced::Padding::ZERO.right(12))).height(tall),
        buttons,
    ]
    .spacing(14)
    .padding(20);
    let width = WIDTH.min(ctx.look.window.width - 48.0);
    Some(dialog(
        theme,
        body.into(),
        width,
        Message::Friends(Event::CloseGroup),
    ))
}
