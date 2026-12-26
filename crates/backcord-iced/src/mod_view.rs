//! Mod View's window, Discord's panel on a member for a server's
//! moderators: who they are, then Account (when they joined Discord and
//! the server, and how), Discord's signals on them, their roles (taken
//! away by their X and given by Add Role where this account may), the
//! permissions Discord calls elevated that they hold with All opening
//! Permissions Viewer, Server Activity (their newest messages, each
//! jumping to itself, and their messages or links in the search), what
//! moderators did to them lately as Audit Log words it, and the
//! moderation their menu offers as buttons. What it shows is the
//! core's (`AppState::mod_view`), and their roles and permissions are
//! read as it's drawn; it closes on Escape, its X or a click outside.

use backcord_core::application::{
    Action, AuditRow, Fetched, MenuChoice, ModView, PermissionsOf, RoleChoice, network_id,
};
use backcord_core::chat::{MemberChange, ModViewMessage, ModViewMessages, SettingsSection};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action, bar, lit_style},
    ctx::Ctx,
    dialog::dialog,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    menus::{Menu, MenuAct, MenuRow},
    pictures::Icon,
    server_settings::{
        moderation::{audit_icon, audit_ink, audit_sentence},
        people::{DISCORD_EPOCH, ago, join_method, time_left},
    },
    style::{edge, faded, rounded},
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
    /// Asks again for what didn't come.
    Retry,
    /// The server's Audit Log, with only what was done to them.
    AuditLog,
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
        Event::Retry => app.client.dispatch(Action::RetryModView),
        Event::AuditLog => app.client.dispatch(Action::ModViewAuditLog),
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
        .style(lit_style(None, theme.hover, 6.0))
        .by_keys(tr("Close"), theme.text);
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
    let choices = cx.app.role_choices(&shown.place, &shown.user);
    let role = name_role(&choices);
    let color = role
        .map(|(color, _)| color)
        .or_else(|| person.as_ref().and_then(|person| person.color));
    // As in the member list: a colour of your own for them comes first, then
    // their role's, its whole gradient for one that has more.
    let own_color = crate::user_colors::of(&cx.layout.prefs, &shown.user);
    let ink = own_color
        .or(crate::access::role(color))
        .map_or(theme.text, crate::style::hex);
    // A long name is cut before the username and the X.
    let mut name = crate::elide::elide(name).size(16).font(SEMIBOLD).color(ink);
    if own_color.is_none()
        && let Some(gradient) =
            crate::access::role_gradient(role.and_then(|(_, gradient)| gradient))
    {
        name = name.gradient(crate::people::role_stops(ink, gradient));
    }
    let mut whose = row![]
        .push(crate::access::role_dot(color))
        .push(name)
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
        scroll_view(sections(shown, &choices, cx))
            .width(Length::Fill)
            .height(Length::Fill),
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

/// A gradient's second colour, and its third if it has one.
type GradientRest = Option<(u32, Option<u32>)>;

/// The role that colours their name, the highest coloured one of `choices`
/// they hold: its colour, and a gradient's others.
fn name_role(choices: &[RoleChoice]) -> Option<(u32, GradientRest)> {
    choices
        .iter()
        .filter(|choice| choice.held)
        .find_map(|choice| {
            let color = choice.role.color.filter(|color| *color != 0)?;
            Some((color, choice.role.gradient))
        })
}

/// A role's name on its chip, a long one cut to fit the window.
fn chip_name(name: &str) -> String {
    const MOST: usize = 40;
    if name.chars().count() <= MOST {
        return name.to_owned();
    }
    let kept: String = name.chars().take(MOST).collect();
    format!("{}…", kept.trim_end())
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
        t(backcord_core::clock::profile_day(ms / 1000)),
        ago(now.saturating_sub(ms) / 1000, account)
    )
}

/// Account, Signals, Roles, Mod Permissions, Server Activity and the
/// Moderator Action Log.
fn sections<'a>(shown: &'a ModView, choices: &[RoleChoice], cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let now = backcord_core::clock::now_ms();
    let listed = shown.member.found().and_then(Option::as_ref);
    let waiting = |why: Option<&String>| match why {
        Some(why) => (t(why), true),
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

    if shown.failed() {
        list = list.push(
            container(
                action(
                    theme,
                    tr("Try Again"),
                    Kind::Plain,
                    Some(Message::ModView(Event::Retry)),
                )
                .small(),
            )
            .padding(Padding::ZERO.top(16)),
        );
    }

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
    // Whether they agreed to the server's rules, in one that asks.
    if cx.app.asks_rules(&shown.server)
        && !matches!((&shown.member, listed), (Fetched::Found(None), None))
    {
        let (agreed, faint) = match listed {
            Some(member) if member.bypassed => (tr("Let in by a moderator").to_owned(), false),
            Some(member) if member.pending => (tr("Not yet").to_owned(), false),
            Some(_) => (tr("Yes").to_owned(), false),
            None => waiting(failed),
        };
        list = list.push(fact(cx, "Agreed to Rules", agreed, faint));
    }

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
        let paint = crate::access::role_paint(ink, choice.role.gradient, 1.0);
        let mut chip = row![
            container(Space::new())
                .width(DOT)
                .height(DOT)
                .style(move |_| container::Style {
                    background: Some(paint),
                    ..rounded(ink, DOT / 2.0)
                }),
            text(chip_name(&choice.role.name))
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
                cx.look.glyph(Icon::Check, MARK, crate::style::good(theme)),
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

    // Moderator Action Log, with View Audit Log.
    if let Some(actions) = &shown.actions {
        list = list.push(heading(cx, tr("Moderator Action Log")));
        list = list.push(action_log(actions, cx));
        // Here are the newest ten; the settings' page has them all.
        let sections = cx.app.settings_sections(&shown.server);
        if sections.contains(&SettingsSection::AuditLog) {
            list = list.push(
                container(
                    action(
                        theme,
                        tr("Show All in Audit Log"),
                        Kind::Plain,
                        Some(Message::ModView(Event::AuditLog)),
                    )
                    .small(),
                )
                .padding(Padding::ZERO.top(10)),
            );
        }
    }
    list.into()
}

/// What moderators did to them lately, each in Audit Log's words with when,
/// and the reason and changes under it.
fn action_log<'a>(actions: &'a Fetched<Vec<AuditRow>>, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let quiet = |words: &'a str| text(words).size(14).color(theme.muted).into();
    let rows = match actions {
        Fetched::Loading => return quiet(tr("Loading…")),
        Fetched::Failed(why) => return text(t(why)).size(14).color(theme.muted).into(),
        Fetched::Found(rows) if rows.is_empty() => {
            return quiet(tr("No moderator has done anything to them lately."));
        }
        Fetched::Found(rows) => rows,
    };
    let now = backcord_core::clock::now_ms() / 1000;
    let mut part = column![].spacing(10);
    for entry in rows {
        let mut words = column![
            audit_sentence(cx, &entry.title, 14, theme.secondary, now),
            text(t(backcord_core::clock::calendar(
                entry.end,
                now,
                cx.layout.prefs.twelve_hour_clock,
            )))
            .size(12)
            .color(theme.muted),
        ]
        .spacing(2)
        .width(Length::Fill);
        for line in &entry.lines {
            words = words.push(audit_sentence(cx, &line.words, 12, theme.muted, now));
            if !line.items.is_empty() {
                words = words.push(text(line.items.join(", ")).size(12).color(theme.muted));
            }
        }
        part = part.push(
            row![
                cx.look
                    .glyph(audit_icon(entry.action), MARK, audit_ink(theme, entry.kind)),
                words
            ]
            .spacing(10),
        );
    }
    part.into()
}

/// When a message was sent, by its id, on the clock chosen in Settings, as
/// the chat words it; the core's own words for one whose id tells nothing.
fn sent(message: &ModViewMessage, twelve_hour: bool) -> String {
    let id = message
        .item
        .strip_prefix("d:")
        .and_then(|id| id.parse::<u64>().ok());
    let Some(id) = id else {
        return message.time.clone();
    };
    t(backcord_core::clock::sent(
        ((id >> 22) + DISCORD_EPOCH) / 1000,
        backcord_core::clock::now_ms() / 1000,
        twelve_hour,
        false,
    ))
}

/// Their newest messages in the server, and their messages or links in
/// the search while the server's channel is open.
fn activity<'a>(shown: &'a ModView, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut part = column![].spacing(2);
    let ModViewMessages { total, recent } = match &shown.messages {
        Fetched::Loading => return text(tr("Loading…")).size(14).color(theme.muted).into(),
        Fetched::Failed(why) => return text(t(why)).size(14).color(theme.muted).into(),
        Fetched::Found(found) => found,
    };
    let mut counts = row![
        text(tr("Messages")).size(14).color(theme.secondary),
        text(backcord_iced_kit::i18n::grouped(u64::from(*total)))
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
        let named = format!("{channel}, {words}");
        let line = column![
            row![
                crate::elide::elide(channel)
                    .size(12)
                    .font(SEMIBOLD)
                    .color(theme.secondary)
                    .reserve(170.0),
                text(sent(message, cx.layout.prefs.twelve_hour_clock))
                    .size(12)
                    .color(theme.muted),
            ]
            .spacing(8),
            crate::elide::elide(words).size(14).color(theme.text),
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
                .style(lit_style(None, theme.wash(0.06), 6.0))
                .by_keys(named, theme.text),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Their name is in the colours of the highest coloured role they hold,
    /// not of one they don't, nor of one with no colour above it.
    #[test]
    fn a_name_takes_the_highest_coloured_role_held() {
        let choice = |color, gradient, held| RoleChoice {
            role: backcord_core::chat::ServerRole {
                id: "1".into(),
                name: "Role".into(),
                position: 1,
                color,
                managed: false,
                icon: None,
                emoji: None,
                gradient,
            },
            held,
            grantable: false,
        };
        let choices = [
            choice(Some(0x00ff_0000), None, false),
            choice(Some(0), None, true),
            choice(None, None, true),
            choice(Some(0x0000_00ff), Some((0x0000_ff00, None)), true),
            choice(Some(0x0012_3456), None, true),
        ];
        assert_eq!(
            name_role(&choices),
            Some((0x0000_00ff, Some((0x0000_ff00, None))))
        );
        assert_eq!(name_role(&choices[..3]), None);
    }

    /// Discord takes role names of 100 characters, wider than the window.
    #[test]
    fn a_long_roles_chip_is_cut() {
        assert_eq!(chip_name("Mods"), "Mods");
        assert_eq!(chip_name(&"x".repeat(100)).chars().count(), 41);
    }

    #[test]
    fn a_messages_time_follows_the_clock_chosen() {
        let mut message = ModViewMessage {
            item: "d:175928847299117063".into(),
            time: "12:00".into(),
            ..ModViewMessage::default()
        };
        let (short, long) = (sent(&message, true), sent(&message, false));
        assert!(short.ends_with("AM") || short.ends_with("PM"), "{short}");
        assert!(!long.ends_with("AM") && !long.ends_with("PM"), "{long}");
        // An id that isn't Discord's keeps the core's words.
        message.item = "e:5".into();
        assert_eq!(sent(&message, true), "12:00");
    }
}
