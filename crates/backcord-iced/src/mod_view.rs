//! Mod View's window, Discord's panel on a member for a server's
//! moderators: who they are, then Account (when they joined Discord and
//! the server, and how), Discord's signals on them, their roles (taken
//! away by their X and given by Add Role where this account may), the
//! permissions Discord calls elevated that they hold with All opening
//! Permissions Viewer, Server Activity (their newest messages, each
//! jumping to itself, and their messages or links in the search), and
//! the moderation their menu offers as buttons. What it shows is the
//! core's (`AppState::mod_view`), and their roles and permissions are
//! read as it's drawn; it closes on Escape, its X or a click outside.

use backcord_core::application::{Action, Fetched, MenuChoice, ModView, PermissionsOf, network_id};
use backcord_core::chat::{MemberChange, ModViewMessages};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action, bar, lit_style},
    ctx::Ctx,
    dialog::dialog,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    menus::{Menu, MenuAct, MenuRow},
    pictures::Icon,
    server_settings::people::{DISCORD_EPOCH, ago, join_method, time_left},
    style::{edge, faded, rounded, scrollbar},
    widgets::scroll_view,
};

/// The window's width and its most height, less the room around it.
const WIDTH: f32 = 560.0;
const HEIGHT: f32 = 760.0;
/// A role chip's height, and its colour's dot.
const CHIP: f32 = 24.0;
const DOT: f32 = 10.0;
/// A signal's or a permission's mark.
const MARK: u32 = 16;

#[derive(Clone, Debug)]
pub enum Event {
    Close,
    /// One of the member's menu's choices, as a button.
    Act(MenuChoice),
    ResetNickname,
    /// A role taken away by its X, or Add Role's menu opened.
    RemoveRole(String),
    AddRole,
    /// All: Permissions Viewer on them, in the server.
    AllPermissions,
    /// Their messages in the search, or only their links.
    Search {
        links: bool,
    },
    /// A message of theirs: its channel opens at it.
    Jump {
        room: String,
        item: String,
    },
}

/// What's done in Mod View.
/// A menu at the press of the roles this account may give `user` in
/// `place`'s server, each ticked as it's given: Mod View's Add Role, and
/// a profile's "+". None when there's none to give.
pub(crate) fn add_role_menu(app: &mut App, place: &str, user: String) -> Task<Message> {
    let rows: Vec<MenuRow> = app
        .client
        .app
        .role_choices(place, &user)
        .into_iter()
        .filter(|choice| choice.grantable && !choice.held)
        .map(|choice| {
            let label = match &choice.role.emoji {
                Some(emoji) if choice.role.icon.is_none() => {
                    format!("{emoji} {}", choice.role.name)
                }
                _ => choice.role.name,
            };
            MenuRow {
                check: crate::controls::Check::Box(false),
                picture: choice.role.icon,
                ..MenuRow::plain(MenuAct::Role, label).key(choice.role.id)
            }
        })
        .collect();
    if rows.is_empty() {
        return Task::none();
    }
    let at = app.pressed.get();
    app.win.menu = Some(Menu {
        place: Some(user),
        ..Menu::new(at, rows).width(crate::menus::FIELD_WIDTH)
    });
    Task::batch([
        iced::widget::operation::focus(crate::app::NOBODY),
        app.sync(),
    ])
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let Some(shown) = app.client.state().mod_view.clone() else {
        return Task::none();
    };
    let ModView {
        server,
        place,
        user,
        ..
    } = shown;
    let close = |app: &mut App| {
        app.client.dispatch(Action::CloseModView);
    };
    match event {
        Event::Close => close(app),
        Event::Act(choice) => {
            // What leaves for another conversation closes it.
            if choice == MenuChoice::Message {
                close(app);
            }
            if choice == MenuChoice::CopyId {
                return iced::clipboard::write(network_id(&user).to_owned());
            }
            return crate::person_menu::choose_person(
                app,
                user,
                crate::person_menu::CONTEXT_MENU,
                choice,
                None,
            );
        }
        Event::ResetNickname => app.client.dispatch(Action::ChangeMember {
            place,
            user,
            change: MemberChange::Nickname(String::new()),
        }),
        Event::RemoveRole(role) => app.client.dispatch(Action::ChangeMember {
            place,
            user,
            change: MemberChange::Role { role, add: false },
        }),
        Event::AddRole => return add_role_menu(app, &place, user),
        Event::AllPermissions => {
            app.client
                .dispatch(Action::ShowPermissions(PermissionsOf::Member {
                    place: server,
                    user,
                }));
        }
        Event::Search { links } => {
            if app.client.state().search_place().as_deref() != Some(server.as_str()) {
                return Task::none();
            }
            close(app);
            let mut query = format!("from:{user}");
            if links {
                query.push_str(" has:link");
            }
            app.searching.put(query.clone(), query.len());
            app.client.dispatch(Action::Search(query));
        }
        Event::Jump { room, item } => {
            close(app);
            app.client.dispatch(Action::JumpInRoom { room, item });
        }
    }
    app.sync()
}

/// The window over the dimmed window, while it's open.
pub fn view(cx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let shown = cx.state.mod_view.as_ref()?;
    let theme = cx.look.theme;
    let close = button(cx.look.glyph(Icon::X, 18, theme.secondary).boxed(28))
        .padding(0)
        .on_press(Message::ModView(Event::Close))
        .style(lit_style(None, theme.hover, 6.0));
    let person = cx.state.person(&shown.user);
    let listed = shown.member.found().and_then(Option::as_ref);
    let name = person
        .as_ref()
        .map(|person| person.name.clone())
        .or_else(|| listed.map(|member| member.person.name.clone()))
        .unwrap_or_else(|| shown.user.clone());
    let username = listed
        .and_then(|member| member.person.username.clone())
        .or_else(|| person.as_ref().and_then(|person| person.username.clone()));
    let color = person.as_ref().and_then(|person| person.color);
    let mut whose = row![
        text(name)
            .size(16)
            .font(SEMIBOLD)
            .color(color.map_or(theme.text, crate::style::hex))
            .wrapping(text::Wrapping::None),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some(username) = username {
        whose = whose.push(
            text(username)
                .size(14)
                .color(theme.secondary)
                .wrapping(text::Wrapping::None),
        );
    }
    let head = row![
        cx.look.glyph(Icon::Shield, 22, theme.text),
        column![
            text(tr("Mod View")).size(20).font(BOLD).color(theme.text),
            whose,
        ]
        .spacing(4)
        .width(Length::Fill),
        close
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .padding(Padding {
        top: 0.0,
        left: 24.0,
        right: 16.0,
        bottom: 12.0,
    });
    let body = column![
        head,
        bar(theme.line, Length::Fill, 1),
        scroll_view(sections(shown, cx))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(scrollbar(theme)),
        bar(theme.line, Length::Fill, 1),
        actions(cx),
    ]
    .padding(Padding {
        top: 16.0,
        ..Padding::ZERO
    });
    let width = WIDTH.min(cx.look.window.width - 48.0);
    let height = HEIGHT.min(cx.look.window.height - 96.0);
    Some(dialog(
        theme,
        container(body).height(height).into(),
        width,
        Message::ModView(Event::Close),
    ))
}

/// A section's heading.
fn heading<'a>(cx: Ctx<'a>, words: &str) -> Element<'a, Message> {
    container(form::heading(cx.look.theme, words.to_uppercase()))
        .padding(Padding {
            top: 16.0,
            bottom: 6.0,
            ..Padding::ZERO
        })
        .into()
}

/// A label and its value, on one line.
fn fact<'a>(cx: Ctx<'a>, label: &'static str, value: String, faint: bool) -> Element<'a, Message> {
    let theme = cx.look.theme;
    row![
        text(tr(label))
            .size(14)
            .color(theme.secondary)
            .width(Length::FillPortion(2)),
        text(value)
            .size(14)
            .color(if faint { theme.muted } else { theme.text })
            .width(Length::FillPortion(3)),
    ]
    .spacing(12)
    .padding([3, 0])
    .into()
}

/// A day and how long ago, as "Nov 5, 2026 (3 days ago)".
fn day_ago(ms: u64, now: u64, account: bool) -> String {
    format!(
        "{} ({})",
        backcord_core::clock::profile_day(ms / 1000),
        ago(now.saturating_sub(ms) / 1000, account)
    )
}

/// Account, Signals, Roles, Mod Permissions and Server Activity.
fn sections<'a>(shown: &'a ModView, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let now = backcord_core::clock::now_ms();
    let listed = shown.member.found().and_then(Option::as_ref);
    let waiting = |why: Option<&String>| match why {
        Some(why) => (why.clone(), true),
        None => (tr("Loading…").to_owned(), true),
    };
    let failed = match &shown.member {
        Fetched::Failed(why) => Some(why),
        _ => None,
    };
    let mut list = column![].padding(Padding {
        top: 0.0,
        right: 24.0,
        bottom: 16.0,
        left: 24.0,
    });

    // Account.
    list = list.push(heading(cx, tr("Account")));
    let created = shown
        .user
        .parse::<u64>()
        .map_or(0, |id| (id >> 22) + DISCORD_EPOCH);
    list = list.push(fact(
        cx,
        "Discord Join Date",
        day_ago(created, now, true),
        false,
    ));
    let (joined, faint) = match (&shown.member, listed) {
        (_, Some(member)) => (day_ago(member.joined, now, false), false),
        (Fetched::Found(None), None) => (
            tr("User is no longer a member of this server.").to_owned(),
            true,
        ),
        _ => waiting(failed),
    };
    list = list.push(fact(cx, "Server Join Date", joined, faint));
    // As Members: how they joined, with Manage Server.
    let (method, faint) = if !cx
        .app
        .may_in_server(&shown.server, backcord_core::chat::Permission::ManageServer)
    {
        (tr("Hidden").to_owned(), true)
    } else {
        match listed {
            Some(member) => join_method(&member.joined_by),
            None => waiting(failed),
        }
    };
    list = list.push(fact(cx, "Join Method", method, faint));

    // Signals, those there are.
    let timed_out = cx.app.timed_out_until(&shown.place, &shown.user);
    let mut signals: Vec<(Icon, iced::Color, String)> = vec![];
    if let Some(until) = timed_out {
        signals.push((
            Icon::Clock,
            theme.danger,
            t(format!(
                "Timed out for {}",
                time_left(until.saturating_sub(now).div_ceil(1000))
            )),
        ));
    }
    if let Some(member) = listed {
        if member.unusual_dms {
            signals.push((
                Icon::MessageCircle,
                theme.muted,
                tr("Unusual DM Activity").to_owned(),
            ));
        }
        if member.spammer {
            signals.push((
                Icon::TriangleAlert,
                theme.danger,
                tr("Engaged in suspected spam activity").to_owned(),
            ));
        }
        if member.quarantined {
            signals.push((
                Icon::Shield,
                theme.muted,
                tr("User can't talk in server until they change their member name").to_owned(),
            ));
        }
    }
    if !signals.is_empty() {
        list = list.push(heading(cx, tr("Signals")));
        for (icon, ink, words) in signals {
            list = list.push(
                row![
                    cx.look.glyph(icon, MARK, ink),
                    text(words).size(14).color(theme.text)
                ]
                .spacing(8)
                .padding([3, 0])
                .align_y(Alignment::Center),
            );
        }
    }

    // Roles.
    let choices = cx.app.role_choices(&shown.place, &shown.user);
    let held: Vec<_> = choices.iter().filter(|choice| choice.held).collect();
    let count = held.len();
    list = list.push(heading(
        cx,
        &if count == 1 {
            tr("1 Role").to_owned()
        } else {
            t(format!("{count} Roles"))
        },
    ));
    let mut chips = row![].spacing(6);
    if held.is_empty() {
        chips = chips.push(text(tr("No Roles")).size(14).color(theme.muted));
    }
    for choice in held {
        let ink = choice
            .role
            .color
            .filter(|colour| *colour != 0)
            .map_or(theme.muted, crate::style::hex);
        let mut chip = row![
            container(Space::new())
                .width(DOT)
                .height(DOT)
                .style(move |_| rounded(ink, DOT / 2.0)),
            text(choice.role.name.clone())
                .size(12)
                .font(SEMIBOLD)
                .color(theme.text),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if choice.grantable {
            chip = chip.push(
                cx.look
                    .icon_button(
                        Icon::X,
                        t(format!("Remove {}", choice.role.name)),
                        Message::ModView(Event::RemoveRole(choice.role.id.clone())),
                    )
                    .size(16.0, 12),
            );
        }
        let ring = faded(theme.text, 0.2);
        chips = chips.push(
            container(chip)
                .padding([0, 8])
                .height(CHIP)
                .align_y(Alignment::Center)
                .style(move |_| container::Style {
                    border: edge(ring, 8.0),
                    ..Default::default()
                }),
        );
    }
    if choices
        .iter()
        .any(|choice| choice.grantable && !choice.held)
    {
        chips = chips.push(
            action(
                theme,
                tr("Add Role"),
                Kind::Plain,
                Some(Message::ModView(Event::AddRole)),
            )
            .small()
            .height(CHIP),
        );
    }
    list = list.push(chips.wrap().vertical_spacing(6));

    // Mod Permissions: the elevated ones, and All of them.
    let permissions = cx.app.mod_permissions(&shown.server, &shown.user);
    list = list.push(
        row![
            container(heading(cx, tr("Mod Permissions"))).width(Length::Fill),
            container(
                action(
                    theme,
                    t(format!("All ({})", permissions.all)),
                    Kind::Ghost,
                    cx.app
                        .offers_permissions(&shown.server)
                        .then_some(Message::ModView(Event::AllPermissions)),
                )
                .small()
            )
            .padding(Padding {
                top: 10.0,
                ..Padding::ZERO
            }),
        ]
        .align_y(Alignment::Center),
    );
    if permissions.elevated.is_empty() {
        list = list.push(text(tr("No Mod Permissions")).size(14).color(theme.muted));
    }
    for title in permissions.elevated {
        list = list.push(
            row![
                cx.look.glyph(Icon::Check, MARK, theme.live),
                text(tr(title)).size(14).color(theme.text)
            ]
            .spacing(8)
            .padding([2, 0])
            .align_y(Alignment::Center),
        );
    }

    // Server Activity.
    list = list.push(heading(cx, tr("Server Activity")));
    list = list.push(activity(shown, cx));
    list.into()
}

/// Their newest messages in the server, and their messages or links in
/// the search while the server's channel is open.
fn activity<'a>(shown: &'a ModView, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut part = column![].spacing(2);
    let ModViewMessages { total, recent } = match &shown.messages {
        Fetched::Loading => return text(tr("Loading…")).size(14).color(theme.muted).into(),
        Fetched::Failed(why) => return text(why.as_str()).size(14).color(theme.muted).into(),
        Fetched::Found(found) => found,
    };
    let mut counts = row![
        text(tr("Messages")).size(14).color(theme.secondary),
        text(total.to_string())
            .size(14)
            .font(MEDIUM)
            .color(theme.text),
        Space::new().width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if cx.state.search_place().as_deref() == Some(shown.server.as_str()) {
        counts = counts
            .push(
                action(
                    theme,
                    tr("Messages"),
                    Kind::Plain,
                    Some(Message::ModView(Event::Search { links: false })),
                )
                .small(),
            )
            .push(
                action(
                    theme,
                    tr("Links"),
                    Kind::Plain,
                    Some(Message::ModView(Event::Search { links: true })),
                )
                .small(),
            );
    }
    part = part.push(counts);
    for message in recent {
        let channel = cx
            .state
            .rooms
            .iter()
            .find(|room| room.id == message.room)
            .map_or_else(String::new, |room| format!("#{}", room.name));
        let mut words = message.body.lines().next().unwrap_or_default().to_owned();
        if words.is_empty() && message.files == 1 {
            tr("1 file").clone_into(&mut words);
        } else if words.is_empty() && message.files > 1 {
            words = t(format!("{} files", message.files));
        }
        let line = column![
            row![
                text(channel).size(12).font(SEMIBOLD).color(theme.secondary),
                text(message.time.as_str()).size(12).color(theme.muted),
            ]
            .spacing(8),
            text(words)
                .size(14)
                .color(theme.text)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2);
        part = part.push(
            button(container(line).clip(true).width(Length::Fill))
                .padding([4, 6])
                .width(Length::Fill)
                .on_press(Message::ModView(Event::Jump {
                    room: message.room.clone(),
                    item: message.item.clone(),
                }))
                .style(lit_style(None, theme.wash(0.06), 6.0)),
        );
    }
    part.into()
}

/// The moderation their menu offers, as buttons along the foot.
fn actions(cx: Ctx<'_>) -> Element<'_, Message> {
    let theme = cx.look.theme;
    let mut buttons = row![].spacing(8);
    for choice in cx.app.mod_view_actions() {
        let kind = if crate::person_menu::danger(choice) {
            Kind::Danger
        } else {
            Kind::Plain
        };
        let label = match choice {
            MenuChoice::RemoveTimeout => tr("Remove Timeout"),
            MenuChoice::Timeout => tr("Timeout"),
            MenuChoice::Kick => tr("Kick"),
            MenuChoice::Ban => tr("Ban"),
            choice => crate::place_menus::label(choice),
        };
        buttons = buttons.push(
            action(
                theme,
                label,
                kind,
                Some(Message::ModView(Event::Act(choice))),
            )
            .small(),
        );
        if choice == MenuChoice::ServerNickname {
            buttons = buttons.push(
                action(
                    theme,
                    tr("Reset Nickname"),
                    Kind::Plain,
                    Some(Message::ModView(Event::ResetNickname)),
                )
                .small(),
            );
        }
    }
    container(buttons.wrap().vertical_spacing(8))
        .padding([12, 24])
        .width(Length::Fill)
        .into()
}
