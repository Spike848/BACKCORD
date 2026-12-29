//! A role's Manage Members tab and Add members over the settings.

use crate::widgets::scroll_view;
use backcord_core::{
    application::{ADD_MEMBERS_LIMIT, RoleInput, RoleLock, RoleTab, RolesPage},
    chat::{RoleDetail, RoleMember},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, operation, row, text},
};

use super::{
    ADD_HEIGHT, ADD_ROOM, AVATAR, CANDIDATES, DIALOG, Event, MEMBER, MEMBER_SEARCH, banner, empty,
    input, link, local, many, search,
};
use crate::server_settings::View;
use crate::{
    app::Message,
    controls::{self, Kind, action},
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    widgets::{
        RightPress,
        press::{Role, key_button, press},
    },
};

/// The chips of those picked at their tallest: three lines.
const CHIPS: f32 = 92.0;

/// Add members' search, which takes the keys as it opens.
pub fn focus_candidates() -> Task<Message> {
    operation::focus(iced::widget::Id::new(CANDIDATES))
}

impl<'a> View<'a> {
    /// Manage Members: the search, Add Members, and those who hold it,
    /// each with the button that takes it from them.
    pub(super) fn role_members(
        self,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        lock: Option<RoleLock>,
        everyone: bool,
        ready: bool,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let Some(draft) = &page.open else {
            return Space::new().into();
        };
        let may_add = lock.is_none() && !everyone && role.managed.is_none();
        let add = (ready && may_add).then(|| input(RoleInput::AddMembers));
        let mut parts = column![
            row![
                search(
                    look,
                    MEMBER_SEARCH,
                    tr("Search Members"),
                    &draft.member_search,
                    RoleInput::MemberSearch
                ),
                action(theme, tr("Add Members"), Kind::Primary, add.clone()).height(40.0)
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center)
        ]
        .spacing(form::GAP);
        if may_add {
            parts = parts.push(link(
                theme,
                tr("Give or take it from a list of people"),
                theme.link,
                ready.then(many::open),
            ));
        }
        // Whether Discord still searches those past the ones listed.
        let searching = page.searching();
        match &searching {
            Some(Ok(())) => {
                parts = parts.push(form::note(
                    theme,
                    tr("Searching everyone with this role..."),
                ));
            }
            Some(Err(why)) => {
                let again = draft.member_search.clone();
                parts = parts.push(self.unsent_line(why, input(RoleInput::MemberSearch(again))));
            }
            None => {}
        }
        let not_all = draft.member_search.is_empty()
            && matches!(&draft.members, Some(Ok(members)) if (members.len() as u64) < role.members);
        if not_all {
            parts = parts.push(banner(
                look,
                Icon::CircleInfoFilled,
                theme.accent,
                text(tr(
                    "Not all members are shown, use Search to find specific members",
                ))
                .size(14)
                .color(theme.text)
                .width(Length::Fill),
            ));
        }
        let shown = page.shown_members();
        match &draft.members {
            None => {
                parts = parts.push(form::coming(theme, tr("Loading...")));
            }
            Some(Err(error)) => {
                parts = parts.push(self.unsent(error, input(RoleInput::Tab(RoleTab::Members))));
            }
            Some(Ok(_)) if shown.is_empty() && draft.member_search.is_empty() => {
                // Without members, a link to add some, where it may.
                let offer = add.map(|add| {
                    link(
                        theme,
                        tr("Add members to this role."),
                        theme.link,
                        Some(add),
                    )
                });
                parts = parts.push(empty(
                    look,
                    Icon::Users,
                    [Icon::ShieldUser, Icon::UserPlus],
                    tr("No members were found."),
                    "",
                    offer,
                ));
            }
            // Nobody yet isn't nobody at all.
            Some(Ok(_)) if shown.is_empty() && searching.is_some() => {}
            Some(Ok(_)) if shown.is_empty() => {
                parts = parts.push(empty(
                    look,
                    Icon::Search,
                    [Icon::User, Icon::Users],
                    tr("No members were found."),
                    "",
                    None,
                ));
            }
            Some(Ok(_)) => {}
        }
        let removable = ready && may_add;
        parts
            .push(column(
                shown
                    .into_iter()
                    .map(|member| self.role_member(member, removable)),
            ))
            .into()
    }

    /// A member on Manage Members: avatar, names, and the X that takes the
    /// role from them. A click opens their profile, a right click their
    /// menu.
    pub(super) fn role_member(
        self,
        member: &'a RoleMember,
        removable: bool,
    ) -> Element<'a, Message> {
        let line = row![
            self.member_avatar(member),
            self.member_names(member),
            self.cx
                .look
                .icon_button(
                    Icon::CircleX,
                    if removable {
                        tr("Remove member")
                    } else {
                        tr("Members cannot be manually added or removed from this role")
                    },
                    removable.then(|| local(Event::RemoveMember(member.id.clone())))
                )
                .size(24.0, 20),
        ]
        .spacing(form::TIGHT)
        .align_y(Alignment::Center);
        let face = button(
            container(line)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .padding(Padding {
            left: 8.0,
            right: 8.0,
            ..Padding::ZERO
        })
        .width(Length::Fill)
        .height(MEMBER)
        .on_press(local(Event::Profile(member.id.clone())))
        .style(controls::lit_style(None, self.cx.look.theme.hover, 4.0));
        let face = key_button(
            member.name.as_str(),
            self.cx.look.theme.text,
            4.0,
            Some(local(Event::Profile(member.id.clone()))),
            face,
        );
        let menu = local(Event::Person(member.id.clone()));
        RightPress::new(face, move |_| menu.clone()).into()
    }

    /// A member's avatar in a row.
    fn member_avatar(self, member: &RoleMember) -> Element<'a, Message> {
        self.cx.avatar(
            Some(member.avatar.as_str()).filter(|url| !url.is_empty()),
            &member.name,
            AVATAR,
            AVATAR / 2.0,
            1.0,
        )
    }

    /// A member's name and username on one line.
    pub(super) fn member_names(self, member: &'a RoleMember) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut names = row![
            crate::elide::elide(member.name.as_str())
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text)
        ]
        .width(Length::Shrink)
        .spacing(6)
        .align_y(Alignment::Center);
        if let Some(username) = &member.username {
            names = names.push(
                crate::elide::elide(username.as_str())
                    .size(14)
                    .color(theme.muted),
            );
        }
        container(names.width(Length::Shrink))
            .width(Length::Fill)
            .clip(true)
            .into()
    }

    /// Add members: a search of the server's members, each with a box to
    /// pick them, up to thirty, those picked in chips over the list, then
    /// Add.
    pub(super) fn add_members(self, page: &'a RolesPage) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let Some(adding) = &page.adding else {
            return Space::new().into();
        };
        let role = page.open.as_ref().map_or("", |draft| draft.name.as_str());
        let chosen = |id: &str| adding.chosen.iter().any(|member| member.id == id);
        let extra = adding
            .chosen
            .iter()
            .filter(|member| !adding.found.iter().any(|found| found.id == member.id));
        let list = column(
            adding
                .found
                .iter()
                .chain(extra)
                .map(|member| self.candidate(member, chosen(&member.id))),
        );
        let list: Element<'a, Message> = if adding.found.is_empty() && adding.chosen.is_empty() {
            let failed = adding.failed.as_deref().map(|why| {
                let again = RoleInput::FindCandidates(adding.query.clone());
                (why, input(again))
            });
            self.unlisted(adding.finding, failed, || {
                empty(
                    look,
                    Icon::Search,
                    [Icon::User, Icon::Users],
                    tr("No members were found."),
                    "",
                    None,
                )
            })
        } else {
            // Over those listed before, how the search for the rest goes.
            let how: Option<Element<'a, Message>> = if adding.finding {
                Some(form::note(theme, tr("Loading...")))
            } else {
                adding.failed.as_deref().map(|why| {
                    let again = RoleInput::FindCandidates(adding.query.clone());
                    self.unsent_line(why, input(again))
                })
            };
            let mut all = column![].spacing(8);
            if let Some(how) = how {
                all = all.push(how);
            }
            all.push(list).into()
        };
        let picked = adding.chosen.len();
        let chips = (picked > 0).then(|| {
            // A few lines of them at most: thirty would push the list and
            // the buttons out of the dialog.
            container(
                scroll_view(
                    row(adding.chosen.iter().map(|member| self.chip(member)))
                        .spacing(6)
                        .wrap(),
                )
                .width(Length::Fill),
            )
            .max_height(CHIPS)
        });
        let height = ADD_HEIGHT.min(look.window.height - ADD_ROOM);
        let body = column![
            text(tr("Add members"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            text(t(format!("Select up to 30 members to add to role {role}")))
                .size(14)
                .color(theme.secondary),
            search(
                look,
                CANDIDATES,
                tr("Search members"),
                &adding.query,
                RoleInput::FindCandidates
            ),
        ]
        .push(chips)
        .push(form::heading(theme, tr("Members").to_uppercase()))
        .push(scroll_view(list).height(Length::Fill))
        .push(
            row![
                Space::new().width(Length::Fill),
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Ghost,
                    Some(input(RoleInput::CloseAdding))
                ),
                action(
                    theme,
                    tr("Add"),
                    Kind::Primary,
                    (picked > 0 && picked <= ADD_MEMBERS_LIMIT)
                        .then(|| input(RoleInput::AddPicked)),
                ),
            ]
            .spacing(8),
        )
        .spacing(12)
        .padding(16)
        .height(Length::Fill);
        crate::dialog::panel(
            theme,
            body.into(),
            DIALOG,
            Some(height),
            input(RoleInput::CloseAdding),
        )
    }

    /// Someone picked in Add members, whose chip puts them back.
    fn chip(self, member: &'a RoleMember) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let ground = theme.raised;
        let unpick = input(RoleInput::Pick(member.id.clone()));
        let face = button(
            row![
                // The longest names are wider than the dialog.
                crate::elide::elide(member.name.as_str())
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text)
                    .reserve(18.0),
                look.glyph(Icon::X, 14, theme.secondary),
            ]
            .spacing(4)
            .width(Length::Shrink)
            .align_y(Alignment::Center),
        )
        .width(Length::Shrink)
        .padding([4, 8])
        .on_press(unpick.clone())
        .style(controls::lit_style(Some(ground), theme.active, 4.0));
        key_button(member.name.as_str(), theme.text, 4.0, Some(unpick), face)
    }

    /// Someone in Add members: their box, avatar and names; a click picks
    /// them or puts them back.
    pub(super) fn candidate(self, member: &'a RoleMember, chosen: bool) -> Element<'a, Message> {
        let face = row![
            self.cx.look.checkbox(chosen, false),
            self.member_avatar(member),
            self.member_names(member),
        ]
        .spacing(form::TIGHT)
        .align_y(Alignment::Center);
        let pick = input(RoleInput::Pick(member.id.clone()));
        let face = button(
            container(face)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .padding([0, 8])
        .width(Length::Fill)
        .height(MEMBER)
        .on_press(pick.clone())
        .style(controls::lit_style(None, self.cx.look.theme.hover, 4.0));
        press(
            member.name.as_str(),
            Role::Switch(chosen),
            self.cx.look.theme.text,
            Some(pick),
        )
        .round(4.0, -1.0)
        .wrap(face)
    }
}
