//! Members' filters and selection, as Discord's Server Members has them:
//! the filters over the list (when members joined the server and Discord,
//! how, their roles and Discord's signals), the bar acting on the members
//! selected, and its dialogs: Edit Roles, Timeout, Remove Timeout, Kick
//! and Ban, and Select Members by List.

use backcord_core::{
    application::{
        BAN_HISTORY, BAN_REASONS, BulkDialog, BulkKind, ListDialog, MEMBER_DATES,
        MEMBER_JOIN_METHODS, MEMBER_SIGNALS, MemberInput, MembersPage, PRUNE_DAYS, PruneDialog,
        SELECT_LIMIT, ServerSettings, TIMEOUT_TIMES,
    },
    chat::{Permission, ServerRole},
};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, row, text},
};

use crate::widgets::scroll_view;

use super::{Drop, Event as Settings, View, message};
use crate::{
    app::Message,
    controls::{self, Check, Item, Kind, Light, action},
    dialog,
    fonts::BOLD,
    form,
    pictures::Icon,
};

/// The selection's dialogs' width, and the filters' dropdowns' height.
const DIALOG: f32 = 480.0;
const FILTER: f32 = 32.0;
/// Edit Roles' lists' height.
const ROLE_LIST: f32 = 220.0;

fn member(input: MemberInput) -> Message {
    message(Settings::Member(input))
}

/// `count` members, Discord's plural.
fn members(count: usize) -> String {
    if count == 1 {
        format!("{count} member")
    } else {
        format!("{count} members")
    }
}

/// A ticked box that sends `press`, as a row's selection.
pub fn tick<'a>(view: View<'a>, ticked: bool, press: Message) -> Element<'a, Message> {
    button(view.cx.look.checkbox(ticked, false))
        .padding(3)
        .on_press(press)
        .style(|_, _| button::Style::default())
        .into()
}

/// A timeout's length in words: "60 seconds", "1 hour", "1 week".
fn span(seconds: u32) -> String {
    let (count, unit) = match seconds {
        seconds if seconds % (7 * 86400) == 0 => (seconds / (7 * 86400), "week"),
        seconds if seconds % 86400 == 0 => (seconds / 86400, "day"),
        seconds if seconds % 3600 == 0 => (seconds / 3600, "hour"),
        seconds if seconds % 60 == 0 && seconds > 60 => (seconds / 60, "minute"),
        seconds => (seconds, "second"),
    };
    let plural = if count == 1 { "" } else { "s" };
    backcord_iced_kit::i18n::t(format!("{count} {unit}{plural}"))
}

/// How far back a ban deletes messages, as the member's ban dialog words it.
fn history(seconds: u32) -> String {
    match seconds / 3600 {
        0 => backcord_iced_kit::i18n::tr("Don't delete any").to_owned(),
        1 => backcord_iced_kit::i18n::tr("The last hour").to_owned(),
        hours if hours <= 24 => backcord_iced_kit::i18n::t(format!("The last {hours} hours")),
        hours => backcord_iced_kit::i18n::t(format!("The last {} days", hours / 24)),
    }
}

impl<'a> View<'a> {
    /// The filters over Members' list: Member Since and Joined Discord,
    /// one time each, then Join Method, Roles and Signals, several ticked
    /// at once, and Clear while any is chosen.
    pub(super) fn member_filters(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
    ) -> Element<'a, Message> {
        let open = self.s.open;
        let look = self.cx.look;
        let filters = &page.filters;
        let dates: Vec<String> = MEMBER_DATES
            .iter()
            .map(|(name, _)| backcord_iced_kit::i18n::tr(name).to_owned())
            .collect();
        let dated =
            |label: &'static str, chosen: usize, drop: Drop, pick: fn(usize) -> MemberInput| {
                let face = format!(
                    "{}: {}",
                    backcord_iced_kit::i18n::tr(label),
                    dates[chosen.min(dates.len() - 1)]
                );
                form::dropdown(
                    dates.clone(),
                    Some(chosen),
                    open == Some(drop),
                    message(Settings::Drop(drop)),
                    move |index| member(pick(index)),
                )
                .face(face)
                .height(FILTER)
                .view(look)
            };
        let ticked = |label: &'static str, count: usize| {
            let label = backcord_iced_kit::i18n::tr(label);
            if count == 0 {
                label.to_owned()
            } else {
                format!("{label} ({count})")
            }
        };
        let joins = form::dropdown(
            MEMBER_JOIN_METHODS
                .iter()
                .map(|(_, name)| backcord_iced_kit::i18n::tr(name).to_owned())
                .collect(),
            None,
            open == Some(Drop::MembersJoin),
            message(Settings::Drop(Drop::MembersJoin)),
            |index| member(MemberInput::FilterJoin(MEMBER_JOIN_METHODS[index].0)),
        )
        .ticks(
            MEMBER_JOIN_METHODS
                .iter()
                .map(|(kind, _)| filters.join_methods.contains(kind))
                .collect(),
        )
        .face(ticked("Join Method", filters.join_methods.len()))
        .height(FILTER)
        .view(look);
        let roles: Vec<ServerRole> = self
            .cx
            .app
            .server_roles(&core.server)
            .into_iter()
            .filter(|role| role.id != core.server)
            .collect();
        let role_ids: Vec<String> = roles.iter().map(|role| role.id.clone()).collect();
        let role_picks = form::dropdown(
            roles.iter().map(|role| role.name.clone()).collect(),
            None,
            open == Some(Drop::MembersRoles),
            message(Settings::Drop(Drop::MembersRoles)),
            move |index| member(MemberInput::FilterRole(role_ids[index].clone())),
        )
        .ticks(
            roles
                .iter()
                .map(|role| filters.roles.contains(&role.id))
                .collect(),
        )
        .face(ticked("Roles", filters.roles.len()))
        .height(FILTER)
        .view(look);
        let signals = form::dropdown(
            MEMBER_SIGNALS
                .iter()
                .map(|(_, name)| backcord_iced_kit::i18n::tr(name).to_owned())
                .collect(),
            None,
            open == Some(Drop::MembersSignals),
            message(Settings::Drop(Drop::MembersSignals)),
            |index| member(MemberInput::FilterSignal(MEMBER_SIGNALS[index].0)),
        )
        .ticks(
            MEMBER_SIGNALS
                .iter()
                .map(|(signal, _)| filters.signals.contains(signal))
                .collect(),
        )
        .face(ticked("Signals", filters.signals.len()))
        .height(FILTER)
        .view(look);
        let mut line = row![
            dated(
                "Member Since",
                filters.joined,
                Drop::MembersJoined,
                MemberInput::Joined
            ),
            dated(
                "Joined Discord",
                filters.account_age,
                Drop::MembersAge,
                MemberInput::AccountAge
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if self.cx.app.may(&core.server, Permission::ManageServer) {
            line = line.push(joins);
        }
        line = line.push(role_picks).push(signals);
        if filters.any() {
            line = line.push(action(
                look.theme,
                backcord_iced_kit::i18n::tr("Clear"),
                Kind::Ghost,
                Some(member(MemberInput::ClearFilters)),
            ));
        }
        line.into()
    }

    /// The bar over the list while members are selected: how many, the
    /// actions this account may take, and letting them all go.
    pub(super) fn selection_bar(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let may = |permission| app.may(&core.server, permission);
        let mut bar = row![
            container(
                text(backcord_iced_kit::i18n::t(format!(
                    "{} selected",
                    members(page.selected.len())
                )))
                .size(14)
                .font(BOLD)
                .color(theme.text)
            )
            .width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let mut push = |label: &'static str, kind: Kind, bulk: BulkKind| {
            bar = std::mem::replace(&mut bar, row![]).push(action(
                theme,
                backcord_iced_kit::i18n::tr(label),
                kind,
                Some(member(MemberInput::Bulk(bulk))),
            ));
        };
        if may(Permission::ManageRoles) {
            push("Edit Roles", Kind::Plain, BulkKind::Roles);
        }
        if may(Permission::Moderate) {
            push("Timeout", Kind::Plain, BulkKind::Timeout);
            push("Remove Timeout", Kind::Plain, BulkKind::RemoveTimeout);
        }
        if may(Permission::Kick) {
            push("Kick", Kind::Danger, BulkKind::Kick);
        }
        if may(Permission::Ban) {
            push("Ban Members", Kind::Danger, BulkKind::Ban);
        }
        let clear = self
            .cx
            .look
            .icon_button(
                Icon::X,
                backcord_iced_kit::i18n::tr("Clear selection"),
                member(MemberInput::ClearSelection),
            )
            .size(32.0, 18);
        let wash = theme.wash(0.06);
        container(bar.push(clear))
            .padding([6, 12])
            .style(move |_| crate::style::rounded(wash, 8))
            .into()
    }

    /// The selection's dialog, or Select by List's, over the settings.
    pub(super) fn members_dialogs(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
    ) -> Vec<Element<'a, Message>> {
        let mut dialogs = Vec::new();
        if let Some(bulk) = &page.bulk {
            dialogs.push(self.bulk_dialog(core, page, bulk));
        }
        if let Some(list) = &page.list {
            dialogs.push(self.list_dialog(list));
        }
        if let Some(prune) = &page.prune {
            dialogs.push(self.prune_dialog(core, prune));
        }
        dialogs
    }

    fn bulk_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
        bulk: &'a BulkDialog,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let count = page.selected.len();
        let ready = !bulk.sending;
        let title = match bulk.kind {
            BulkKind::Ban => format!("Ban {}?", members(count)),
            BulkKind::Kick => format!("Kick {}?", members(count)),
            BulkKind::Timeout => format!("Timeout {}", members(count)),
            BulkKind::RemoveTimeout => format!("Remove timeout from {}?", members(count)),
            BulkKind::Roles => format!("Edit roles for {}", members(count)),
        };
        let mut body = column![
            text(backcord_iced_kit::i18n::t(title))
                .size(20)
                .font(BOLD)
                .color(theme.text)
        ]
        .spacing(14)
        .padding(16);
        let reason_field =
            |label: &'static str, placeholder: &'static str| -> Element<'a, Message> {
                column![
                    form::heading(theme, backcord_iced_kit::i18n::tr(label)),
                    controls::field(
                        theme,
                        "bulk-reason",
                        backcord_iced_kit::i18n::tr(placeholder),
                        &bulk.reason,
                        false,
                        ready,
                    )
                    .size(14)
                    .on_input(|typed| member(MemberInput::BulkReason(typed))),
                ]
                .spacing(8)
                .into()
            };
        let audit = "Enter a reason. This will only be visible in the Audit Log and will not be shown to the member.";
        let confirm;
        let mut kind = Kind::Danger;
        match bulk.kind {
            BulkKind::Kick => {
                confirm = "Kick";
                body = body
                    .push(form::note(
                        theme,
                        backcord_iced_kit::i18n::tr("They can rejoin with a new invite. Each kick is recorded in the audit log, and members you can't kick are skipped."),
                    ))
                    .push(reason_field("Reason for kick", audit));
            }
            BulkKind::Timeout => {
                confirm = "Timeout";
                let times = form::dropdown(
                    TIMEOUT_TIMES.map(span).to_vec(),
                    Some(bulk.choice.min(TIMEOUT_TIMES.len() - 1)),
                    self.s.open == Some(Drop::BulkTime),
                    message(Settings::Drop(Drop::BulkTime)),
                    |index| member(MemberInput::BulkChoice(index)),
                )
                .enabled(ready)
                .view(look);
                body = body
                    .push(form::heading(
                        theme,
                        backcord_iced_kit::i18n::tr("DURATION"),
                    ))
                    .push(times)
                    .push(reason_field("Reason", audit));
            }
            BulkKind::RemoveTimeout => {
                confirm = "Remove Timeout";
                body = body.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove it now to let them post and react to messages, and join voice and stage channels."),
                ));
            }
            BulkKind::Ban => {
                confirm = "Ban";
                let mut reasons = column![form::heading(
                    theme,
                    backcord_iced_kit::i18n::tr("Reason for ban")
                )]
                .spacing(2);
                for (index, reason) in BAN_REASONS.iter().enumerate() {
                    reasons = reasons.push(look.menu_item(
                        Item {
                            picture: None,
                            label: backcord_iced_kit::i18n::tr(reason).into(),
                            icon: None,
                            danger: false,
                            slot: false,
                            disabled: !ready,
                            subtitle: None,
                            check: Check::Box(bulk.preset == Some(index)),
                        },
                        Light::Pointer,
                        member(MemberInput::BulkPreset(index)),
                    ));
                }
                body = body.push(reasons);
                if bulk.preset == Some(BAN_REASONS.len() - 1) {
                    body = body.push(
                        controls::field(
                            theme,
                            "bulk-reason",
                            backcord_iced_kit::i18n::tr(audit),
                            &bulk.reason,
                            false,
                            ready,
                        )
                        .size(14)
                        .on_input(|typed| member(MemberInput::BulkReason(typed))),
                    );
                }
                let deleted = form::dropdown(
                    BAN_HISTORY.map(history).to_vec(),
                    Some(bulk.choice.min(BAN_HISTORY.len() - 1)),
                    self.s.open == Some(Drop::BulkHistory),
                    message(Settings::Drop(Drop::BulkHistory)),
                    |index| member(MemberInput::BulkChoice(index)),
                )
                .enabled(ready)
                .view(look);
                body = body
                    .push(form::heading(
                        theme,
                        backcord_iced_kit::i18n::tr("Delete message history"),
                    ))
                    .push(deleted);
            }
            BulkKind::Roles => {
                kind = Kind::Primary;
                body = body.push(self.bulk_roles(core, page, bulk));
                confirm = "Save";
            }
        }
        // Roles with none to add or remove has nothing to save.
        let nothing =
            matches!(bulk.kind, BulkKind::Roles) && bulk.add.is_empty() && bulk.remove.is_empty();
        let confirm_label = match (bulk.kind, bulk.add.len(), bulk.remove.len()) {
            (BulkKind::Roles, 0, 0) => backcord_iced_kit::i18n::tr(confirm).to_owned(),
            (BulkKind::Roles, added, 0) => backcord_iced_kit::i18n::t(match added {
                1 => "Add 1 Role".to_owned(),
                _ => format!("Add {added} Roles"),
            }),
            (BulkKind::Roles, 0, removed) => backcord_iced_kit::i18n::t(match removed {
                1 => "Remove 1 Role".to_owned(),
                _ => format!("Remove {removed} Roles"),
            }),
            _ => backcord_iced_kit::i18n::tr(confirm).to_owned(),
        };
        if let Some(error) = &bulk.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                ready.then(|| member(MemberInput::BulkCancel)),
            )
            .into(),
            action(
                theme,
                if bulk.sending {
                    backcord_iced_kit::i18n::tr("Saving...").to_owned()
                } else {
                    confirm_label
                },
                kind,
                (ready && !nothing).then(|| member(MemberInput::BulkConfirm)),
            )
            .into(),
        ]));
        dialog::panel(
            theme,
            scroll_view(body).into(),
            DIALOG,
            None,
            member(MemberInput::BulkCancel),
        )
    }

    /// Edit Roles' two lists: the roles this account may give, and those
    /// the members selected hold that it may take, with how many hold each.
    fn bulk_roles(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
        bulk: &'a BulkDialog,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let app = &self.cx.app;
        let roles: Vec<ServerRole> = app
            .server_roles(&core.server)
            .into_iter()
            .filter(|role| role.id != core.server && app.may_grant(&core.server, &role.id))
            .collect();
        let total = page.selected.len();
        let item = |label: String, ticked: bool, press: Message| {
            look.menu_item(
                Item {
                    picture: None,
                    label: label.into(),
                    icon: None,
                    danger: false,
                    slot: false,
                    disabled: bulk.sending,
                    subtitle: None,
                    check: Check::Box(ticked),
                },
                Light::Pointer,
                press,
            )
        };
        let mut add = column![].spacing(2);
        let mut remove = column![].spacing(2);
        let mut removes = 0;
        for role in &roles {
            add = add.push(item(
                role.name.clone(),
                bulk.add.contains(&role.id),
                member(MemberInput::BulkRole {
                    role: role.id.clone(),
                    add: true,
                }),
            ));
            let held = page
                .selected
                .iter()
                .filter(|member| member.roles.contains(&role.id))
                .count();
            if held > 0 {
                removes += 1;
                remove = remove.push(item(
                    format!("{} ({held}/{total})", role.name),
                    bulk.remove.contains(&role.id),
                    member(MemberInput::BulkRole {
                        role: role.id.clone(),
                        add: false,
                    }),
                ));
            }
        }
        let list = |heading: &'static str,
                    rows: iced::widget::Column<'a, Message>,
                    empty: &'static str,
                    count: usize|
         -> Element<'a, Message> {
            let shown: Element<'a, Message> = if count == 0 {
                form::note(theme, backcord_iced_kit::i18n::tr(empty))
            } else {
                scroll_view(rows).height(Length::Fixed(ROLE_LIST)).into()
            };
            column![
                form::heading(theme, backcord_iced_kit::i18n::tr(heading)),
                shown
            ]
            .spacing(8)
            .width(Length::Fill)
            .into()
        };
        row![
            list(
                "Roles to add",
                add,
                "There are no roles you can add.",
                roles.len()
            ),
            list(
                "Roles to remove",
                remove,
                "None of the selected members have a role you can remove.",
                removes
            ),
        ]
        .spacing(16)
        .into()
    }

    /// Prune Members: Last Seen, the roles whose holders count too, how
    /// many Discord would kick, and Prune.
    fn prune_dialog(
        self,
        core: &'a ServerSettings,
        prune: &'a PruneDialog,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let app = &self.cx.app;
        let ready = !prune.pruning;
        let days = form::dropdown(
            PRUNE_DAYS
                .iter()
                .map(|days| {
                    backcord_iced_kit::i18n::t(if *days == 1 {
                        "1 day".to_owned()
                    } else {
                        format!("{days} days")
                    })
                })
                .collect(),
            PRUNE_DAYS.iter().position(|days| *days == prune.days),
            self.s.open == Some(Drop::PruneDays),
            message(Settings::Drop(Drop::PruneDays)),
            |index| member(MemberInput::PruneDays(PRUNE_DAYS[index])),
        )
        .enabled(ready)
        .view(look);
        let mut roles = column![].spacing(2);
        for role in app
            .server_roles(&core.server)
            .into_iter()
            .filter(|role| role.id != core.server && app.may_grant(&core.server, &role.id))
        {
            let ticked = prune.roles.contains(&role.id);
            roles = roles.push(look.menu_item(
                Item {
                    picture: None,
                    label: role.name.into(),
                    icon: None,
                    danger: false,
                    slot: false,
                    disabled: !ready,
                    subtitle: None,
                    check: Check::Box(ticked),
                },
                Light::Pointer,
                member(MemberInput::PruneRole(role.id)),
            ));
        }
        let count = match prune.count {
            Some(count) => backcord_iced_kit::i18n::t(if count == 1 {
                "1 member will be kicked.".to_owned()
            } else {
                format!("{count} members will be kicked.")
            }),
            None => backcord_iced_kit::i18n::tr("Loading...").to_owned(),
        };
        let mut body = column![
            text(backcord_iced_kit::i18n::tr("Prune Members"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            form::heading(theme, backcord_iced_kit::i18n::tr("Last Seen")),
            days,
            form::heading(
                theme,
                backcord_iced_kit::i18n::tr("Also include members with these roles")
            ),
            scroll_view(roles).height(Length::Shrink),
            text(count).size(14).color(theme.secondary),
        ]
        .spacing(12)
        .padding(16);
        if let Some(error) = &prune.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                ready.then(|| member(MemberInput::PruneCancel)),
            )
            .into(),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Prune"),
                Kind::Danger,
                (ready && prune.count.is_some_and(|count| count > 0))
                    .then(|| member(MemberInput::PruneConfirm)),
            )
            .into(),
        ]));
        dialog::panel(
            theme,
            scroll_view(body).into(),
            DIALOG,
            None,
            member(MemberInput::PruneCancel),
        )
    }

    /// Select Members by List: the ids or usernames pasted, Find Members,
    /// then what was found and Select.
    fn list_dialog(self, list: &'a ListDialog) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !list.finding;
        let mut body = column![
            text(backcord_iced_kit::i18n::tr("Select Members by List"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            form::note(
                theme,
                backcord_iced_kit::i18n::t(format!("Paste up to {SELECT_LIMIT} user IDs or usernames, separated by commas, spaces, or new lines.")),
            ),
            form::heading(theme, backcord_iced_kit::i18n::tr("User IDs or usernames")),
            controls::field(theme, "select-by-list", "", &list.text, false, ready)
                .size(14)
                .on_input(|typed| member(MemberInput::ListText(typed)))
                .on_submit(member(MemberInput::ListFind)),
        ]
        .spacing(12)
        .padding(16);
        let mut found_count = 0;
        if let Some(found) = &list.found {
            found_count = found.found.len();
            let words = if found.unmatched.is_empty() {
                format!("Found {}", members(found_count))
            } else {
                format!(
                    "Found {}. Not matched: {}",
                    members(found_count),
                    found.unmatched.join(", ")
                )
            };
            body = body.push(
                text(backcord_iced_kit::i18n::t(words))
                    .size(14)
                    .color(theme.secondary),
            );
        }
        if let Some(error) = &list.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let main = if list.found.is_some() && found_count > 0 {
            action(
                theme,
                backcord_iced_kit::i18n::t(if found_count == 1 {
                    "Select 1 Member".to_owned()
                } else {
                    format!("Select {found_count} Members")
                }),
                Kind::Primary,
                Some(member(MemberInput::ListSelect)),
            )
        } else {
            action(
                theme,
                backcord_iced_kit::i18n::tr("Find Members"),
                Kind::Primary,
                ready.then(|| member(MemberInput::ListFind)),
            )
        };
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                Some(member(MemberInput::ListCancel)),
            )
            .into(),
            main.into(),
        ]));
        dialog::panel(
            theme,
            body.into(),
            DIALOG,
            None,
            member(MemberInput::ListCancel),
        )
    }
}

/// Members' notice of what the selection's last action came to.
pub fn notice<'a>(view: View<'a>, words: &'a str) -> Element<'a, Message> {
    let theme = view.cx.look.theme;
    text(backcord_iced_kit::i18n::t(words))
        .size(14)
        .color(theme.secondary)
        .into()
}
