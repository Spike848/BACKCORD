//! The conversation's header: a DM's avatar with its presence or a
//! channel's icon, a thread's channel leading back, the name, a channel's
//! topic on one line after a dot, what a DM's person is up to in a bubble;
//! then the room's buttons (call, threads, notifications, pins, add people,
//! the member list, the profile) and the search box. The line under it is
//! the conversation's. The threads, pins and add people buttons open their
//! popovers (`header_popovers.rs`); the box searches (`search.rs`).

use std::sync::Arc;

use backcord_core::{
    application::{AppState, Relation},
    chat::{Presence, Topic},
};
use iced::{
    Alignment, Element, Length,
    widget::{Space, button, container, row, text, tooltip},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, lit_style},
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    looks::Status,
    markdown::{self, Body},
    panel_windows::{Panel, with_menu},
    people::StatusInk,
    pictures::{Face, Icon},
    sidebar::room_icon,
    style::rounded,
    theme::rgb,
    widgets::Spot,
};

/// The header's height; the line under it is one more pixel.
pub const HEIGHT: f32 = 50.0;
/// A DM's avatar, and the icons before a name.
const AVATAR: f32 = 26.0;
const ROOM_ICON: u32 = 22;
/// A topic's custom emoji: Discord's 1.375 of its 14 px text.
const TOPIC_EMOJI: u32 = 19;
pub const BUTTON: f32 = 30.0;
/// Between the header's parts, and its sides.
const APART: f32 = 10.0;
/// The least a topic or a status beside the name shows in.
const BESIDE_LEAST: f32 = 72.0;
const SIDES: f32 = 32.0;
/// What the avatar or icon and the start of the name keep of a narrow
/// header, before the search's box takes any.
const NAME_ROOM: f32 = 120.0;
const GLYPH: u32 = 20;

/// What the header shows of the open room.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub name: String,
    pub direct: bool,
    /// A DM with one person, not a group's.
    pub one_to_one: bool,
    /// That person's id: a left click on their avatar or name opens their
    /// card, as Discord's header does.
    pub person: Option<String>,
    /// A thread, under its channel.
    pub thread: bool,
    pub avatar: Option<String>,
    pub presence: Option<Presence>,
    pub icon: Option<Icon>,
    /// A thread's channel: its id, name, and whether it's a forum.
    pub parent: Option<(String, String, bool)>,
    /// The topic as the core shares it, and on one line, laid out once
    /// each time it changes.
    pub topic: Option<(Arc<Topic>, Arc<Body>)>,
    /// What a DM's person is up to.
    pub activity: Status,
    pub can_call: bool,
    pub call_going: bool,
    /// Whether the call can be joined now: Discord online, no call
    /// joining or leaving. The call buttons are greyed while it can't.
    pub can_join: bool,
    /// A Discord DM's person who isn't a friend: their id, and whether
    /// they asked to be one (Accept) or not yet (Add Friend). None once
    /// this account asked, which the profile card says. The DM's opening
    /// offers it (Discord's header has no such button).
    pub befriend: Option<(String, bool)>,
    /// A voice channel with a chat: whether the chat shows.
    pub voice_chat: Option<bool>,
    pub can_threads: bool,
    pub can_notify: bool,
    pub muted: bool,
    pub can_pin: bool,
    /// Export chat: the open channel's, DM's or group's id, when it can
    /// be exported.
    pub export: Option<String>,
    /// Add people: to a DM (true) or a group.
    pub add_people: Option<bool>,
    pub members_available: bool,
    pub members: String,
    /// How many members, where known: the plain count shows it alone, so
    /// it fits beside the search in a narrow header.
    pub member_count: Option<u64>,
    pub profile_available: bool,
    pub search: Option<String>,
}

/// The header for `state`'s open room. The topic `was` shown is kept when
/// the core's is the same, so the topic is laid out only when it changes.
pub fn header(state: &AppState, was: &Header, link: u32) -> Header {
    let Some(room) = state.selected_room() else {
        return Header::default();
    };
    let parent = room
        .parent
        .as_deref()
        .and_then(|parent| state.rooms.iter().find(|listed| listed.id == parent))
        .map(|parent| (parent.id.clone(), parent.name.clone(), parent.forum));
    // A forum's topic is its post guidelines, which its form shows.
    let topic = state
        .topic
        .as_ref()
        .filter(|_| !room.forum)
        .map(|shown| match &was.topic {
            Some((topic, body)) if Arc::ptr_eq(topic, shown) => (topic.clone(), body.clone()),
            _ => {
                let line =
                    markdown::one_line(&shown.body, &shown.mentions, &shown.emoji, link, "topic");
                (shown.clone(), Arc::new(line))
            }
        });
    let dm_call = room.direct && room.capabilities.dm_calls && !room.request;
    let voice_here = state.voice.room.as_deref() == Some(room.id.as_str());
    let notify = backcord_core::application::MenuChoice::ChannelNotifications;
    // Discord's forum post has its bell too, which mutes the post.
    let post = parent.as_ref().is_some_and(|(_, _, forum)| *forum)
        && !state.preview
        && state.discord_user.is_some();
    Header {
        name: crate::sidebar::channel_name(&room.name),
        direct: room.direct,
        one_to_one: room.person.is_some(),
        person: room.person.clone(),
        thread: room.parent.is_some(),
        avatar: room.avatar.clone(),
        // As in the DM list: Discord sends the presence of friends and of
        // those sharing a server, and anyone else in a one-to-one DM shows
        // offline.
        presence: if room.person.is_some()
            && room.network == backcord_core::network::Network::Discord
        {
            room.presence.or(Some(Presence::Offline))
        } else {
            room.presence
        },
        icon: (!room.direct).then(|| room_icon(room)),
        parent,
        topic,
        activity: if room.direct {
            Status::of(room.activity.as_deref())
        } else {
            Status::default()
        },
        can_call: dm_call && !voice_here,
        call_going: !room.people.is_empty(),
        can_join: state.can_join_voice(&room.id),
        voice_chat: (!room.direct && room.voice_chat()).then_some(state.voice_chat),
        befriend: room
            .person
            .as_deref()
            .filter(|_| room.direct && room.capabilities.dm_calls)
            .and_then(|person| match state.relation(person) {
                Relation::Stranger if !state.is_blocked(person) => Some((person.to_owned(), false)),
                Relation::Incoming => Some((person.to_owned(), true)),
                _ => None,
            }),
        can_threads: state.threads_channel().is_some(),
        can_notify: post || state.menu_choices(&room.id).contains(&notify),
        muted: room.muted,
        can_pin: state
            .conversation_that(|can| can.pins)
            .is_some_and(|room| !room.forum),
        export: state.may_export_chat(&room.id).then(|| room.id.clone()),
        add_people: (state.discord_online && state.dm_that(|can| can.group_dms).is_some())
            .then_some(room.person.is_some()),
        members_available: state.lists_members(),
        members: match room.members {
            _ if room.forum => String::new(),
            0 => backcord_iced_kit::i18n::tr("Members").to_owned(),
            1 => backcord_iced_kit::i18n::tr("1 member").to_owned(),
            count => backcord_iced_kit::i18n::t(format!("{count} members")),
        },
        member_count: (!room.forum && room.members > 0).then_some(room.members),
        profile_available: state.one_to_one().is_some(),
        search: state.conversation_that(|can| can.search).map(|_| {
            let place = state.search_place();
            let looks_in = place
                .as_deref()
                .and_then(|place| state.servers.iter().find(|server| server.id == place))
                .map_or(room.name.as_str(), |server| server.name.as_str());
            backcord_iced_kit::i18n::t(format!("Search {looks_in}"))
        }),
    }
}

/// Whether the member list shows: beside the timeline or, with no room for
/// both, over it once its button here opens it. Not in a window of its own
/// (`panel_windows::members_listed`).
pub fn members_shown(app: &App) -> bool {
    // A minimized window has no width: the list stays as it was, rather than
    // go and be asked for again as the window comes back.
    let alone =
        !app.shell.minimized && crate::conversation::side_alone(app.window.width, &app.layout);
    let open = if alone {
        app.roster.over
    } else if app.layout.reading.on {
        app.layout.reading.members
    } else {
        !app.roster.hidden
    };
    app.header.members_available
        && open
        && !crate::thread::aside_shown(app)
        && !crate::search::beside(app)
        && !crate::web_extras::beside(app)
        && !crate::reply_chain::beside(app)
        && !app.panels.is_out(crate::panel_windows::Panel::Members)
}

/// Discord's small round dot between a name and its topic, with room
/// either side.
pub fn dot(theme: &crate::theme::Theme) -> Element<'static, Message> {
    let ink = iced::Color {
        a: theme.faint.a * 0.75,
        ..theme.faint
    };
    container(container(Space::new().width(4).height(4)).style(move |_| rounded(ink, 2)))
        .padding([0, 1])
        .width(6)
        .into()
}

pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let header = ctx.header;
    let theme = ctx.look.theme;
    // Terminal: the server and channel in the boxes' title ink on black,
    // ruled off below as the boxes are, then the buttons as ever.
    if crate::terminal::on(theme) {
        let title = container(crate::terminal::words(
            crate::terminal::title_of(ctx.state),
            15.0,
            theme.link,
        ))
        .width(Length::Fill)
        .clip(true);
        let head = row![title]
            .spacing(10)
            .align_y(Alignment::Center)
            .extend(buttons(ctx));
        return container(head)
            .padding([0, 8])
            .width(Length::Fill)
            .height(HEIGHT)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(theme.chat.into()),
                border: iced::Border {
                    color: crate::terminal::EDGE,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..container::Style::default()
            })
            .into();
    }
    let mut head = row![].spacing(APART).align_y(Alignment::Center);
    let (buttons, taken) = placed_buttons(ctx);
    // A one-to-one DM's avatar and name open its person's card.
    // The keys go to the name alone.
    let card = |element: Element<'a, Message>, keys: bool| -> Element<'a, Message> {
        match &header.person {
            Some(person) => iced::widget::mouse_area(element)
                .on_press(Message::Timeline(crate::timeline::Event::OpenPerson(
                    person.clone(),
                )))
                .interaction(iced::mouse::Interaction::Pointer)
                .by_keys_as(
                    header.name.as_str(),
                    crate::widgets::press::Role::Link,
                    theme.text,
                    keys,
                ),
            None => element,
        }
    };
    if header.direct {
        head = head.push(card(
            ctx.face(
                Face::new(header.avatar.as_deref(), &header.name, AVATAR).dot(
                    header
                        .presence
                        .map(|presence| (presence, rgb(theme.chat), iced::Point::new(14.0, 14.0))),
                ),
            ),
            false,
        ));
    }
    if let Some((id, name, forum)) = &header.parent {
        let icon = if *forum { Icon::ForumPost } else { Icon::Hash };
        head = head
            .push(ctx.look.glyph(icon, ROOM_ICON, theme.channel_read))
            .push(
                // On its one line, with no more than half of what the
                // buttons leave the two names.
                container(
                    button(elide(name.as_str()).size(16).font(SEMIBOLD).inherit())
                        .padding(0)
                        .width(Length::Shrink)
                        .on_press(Message::Side(crate::sidebar::Event::Select(id.clone())))
                        .style(controls::ink_style(theme.secondary, theme.text))
                        .by_keys(name.as_str(), theme.text),
                )
                .width(Length::Shrink)
                .max_width(((column(ctx) - SIDES - taken - 60.0) / 2.0).max(40.0)),
            )
            // Discord's chevron is a small one, close to the names it
            // parts.
            .push(ctx.look.glyph(Icon::ChevronRight, 10, theme.channel_read));
    }
    // A forum's post has no icon after its breadcrumb.
    let in_forum = header.parent.as_ref().is_some_and(|(_, _, forum)| *forum);
    if let Some(icon) = header.icon.filter(|_| !in_forum) {
        head = head.push(ctx.look.glyph(icon, ROOM_ICON, theme.channel_read));
    }
    let fills = header.topic.is_none() && header.activity.is_empty();
    let name = container(
        elide(header.name.as_str())
            .size(16)
            .font(SEMIBOLD)
            // Local Edits: the colour chosen here for a channel's name.
            .color(
                ctx.state
                    .selected
                    .as_deref()
                    .filter(|_| !header.direct)
                    .and_then(crate::settings::localedit::channel_ink)
                    .unwrap_or(theme.channel_white),
            ),
    )
    // No wider than the name, so the topic after it fills the row.
    .width(Length::Shrink);
    // Beside a topic or a status a long name takes no more than leaves the
    // buttons and the search their room.
    let name = if fills {
        name
    } else {
        name.max_width((column(ctx) - SIDES - taken - 110.0).max(60.0))
    };
    // Only the name opens the card, not the room left after it.
    let name = card(name.into(), true);
    head = head.push(if fills {
        container(name).width(Length::Fill).into()
    } else {
        name
    });
    // Solo media or Solo testo, while one runs in this chat.
    if let Some(running) = crate::auto_purge::header_label(ctx) {
        head = head.push(text(running).size(12).color(theme.muted));
    }
    // Message Fetch Timer: how long the messages took to come.
    if let Some(took) = crate::settings::tool_plugins::fetch_label(ctx) {
        head = head.push(text(took).size(12).color(theme.muted));
    }
    if let Some((_, topic)) = &header.topic {
        // A click shows it in full under the line, as Discord does;
        // its links open from there.
        let line = move || {
            iced::widget::mouse_area(
                container(ctx.body_line(
                    topic,
                    markdown::Look {
                        size: 14.0,
                        line_height: 18.0,
                        ink: theme.muted,
                    },
                    TOPIC_EMOJI,
                ))
                .width(Length::Fill)
                .clip(true),
            )
            .on_press(Message::Popover(crate::header_popovers::Event::Topic))
            .interaction(iced::mouse::Interaction::Pointer)
        };
        // Not a click at its start, which a link may be.
        let line = move || {
            crate::widgets::press::key_button(
                backcord_iced_kit::i18n::tr("Channel topic"),
                theme.text,
                6.0,
                Some(Message::Popover(crate::header_popovers::Event::Topic)),
                line(),
            )
        };
        head = head.push(beside_the_name(move || {
            row![dot(theme), ctx.spot(line())]
                .spacing(APART)
                .align_y(Alignment::Center)
                .into()
        }));
    } else if !header.activity.is_empty() {
        head = head.push(beside_the_name(move || {
            container(ctx.status_line(
                &header.activity,
                StatusInk::under_name(ctx.look.theme, 1.0).playing(true),
            ))
            .padding([0, 10])
            .height(24)
            .align_y(Alignment::Center)
            .style(move |_| rounded(theme.raised, 12))
            .into()
        }));
    }
    head = head.extend(buttons);
    // Black Glass's tint, as the lists' (none in other themes).
    let ground = crate::look_extras::glass_header();
    container(head)
        .padding([0, 16])
        .width(Length::Fill)
        .height(HEIGHT)
        .align_y(Alignment::Center)
        .style(move |_| crate::style::fill(ground))
        .into()
}

/// What's after the header's name, a topic or a status, in the room the
/// name and the buttons leave; nothing where that would hold its "…" alone.
fn beside_the_name<'a>(view: impl Fn() -> Element<'a, Message> + 'a) -> Element<'a, Message> {
    container(iced::widget::responsive(move |room| {
        if room.width < BESIDE_LEAST {
            Space::new().into()
        } else {
            container(view()).center_y(Length::Fill).into()
        }
    }))
    .width(Length::Fill)
    .height(BUTTON)
    .into()
}

/// One of the header's buttons: its glyph lit while what it opens is
/// open, and where it is as it's pressed, which what it opens opens
/// from.
fn header_icon_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    icon: Icon,
    label: &'static str,
    message: impl Into<Option<Message>>,
    lit: bool,
) -> Element<'a, Message> {
    // Without a message, greyed.
    let message = message.into();
    let ink = if lit {
        ctx.look.theme.channel_white
    } else if message.is_some() {
        ctx.look.theme.nav_read
    } else {
        ctx.look.theme.faint
    };
    Spot::new(
        ctx.look
            .face_button(ctx.look.glyph(icon, GLYPH, ink), BUTTON, label, message)
            .below(),
        ctx.header_spot,
    )
    .into()
}

/// How wide the header is: the conversation's column, less a voice
/// channel's chat beside its call.
fn column(ctx: crate::ctx::Ctx<'_>) -> f32 {
    let column = crate::conversation::column_width(ctx.look.window.width, ctx.layout);
    if ctx.header.voice_chat == Some(true) {
        column - crate::call::stage::voice_chat_beside(column)
    } else {
        column
    }
}

/// The buttons after the name, which the Terminal theme's chat box shows
/// too.
pub fn buttons<'a>(ctx: crate::ctx::Ctx<'a>) -> Vec<Element<'a, Message>> {
    placed_buttons(ctx).0
}

/// [`buttons`], and the width they take after the name, their gaps
/// included. The search's box takes what they and the name leave it.
fn placed_buttons<'a>(ctx: crate::ctx::Ctx<'a>) -> (Vec<Element<'a, Message>>, f32) {
    let header = ctx.header;
    let theme = ctx.look.theme;
    // A voice channel's call view (one with its chat, or the call this
    // account is in): its buttons, its signal and its count in Neon icons
    // and text's glow; the search keeps none.
    let plain = ctx;
    let state = ctx.state;
    let call_view = header.voice_chat.is_some()
        || (state.voice.room.is_some() && state.voice.room == state.selected);
    let ctx = if call_view {
        crate::pictures::lit(ctx)
    } else {
        ctx
    };
    let shown = ctx.open.members;
    let members = if shown {
        backcord_iced_kit::i18n::tr("Hide member list")
    } else {
        backcord_iced_kit::i18n::tr("Show member list")
    };
    let mut buttons: Vec<Element<'a, Message>> = Vec::new();
    // A voice channel's chat beside its call, opened or closed; lit while
    // it shows, as Discord's.
    if let Some(chat) = header.voice_chat {
        let (ink, label) = if chat {
            (theme.text, backcord_iced_kit::i18n::tr("Close chat"))
        } else {
            (theme.secondary, backcord_iced_kit::i18n::tr("Open chat"))
        };
        buttons.push(
            ctx.look
                .face_button(
                    ctx.look.glyph(Icon::MessageCircle, GLYPH, ink),
                    BUTTON,
                    label,
                    Message::Side(crate::sidebar::Event::VoiceChat(!chat)),
                )
                .below()
                .into(),
        );
    }
    if header.can_call {
        let label = if header.call_going {
            backcord_iced_kit::i18n::tr("Join Voice Call")
        } else {
            backcord_iced_kit::i18n::tr("Start Voice Call")
        };
        let call = |video| {
            header
                .can_join
                .then(|| Message::Call(crate::call::Event::Start(video)))
        };
        buttons.push(header_icon_button(
            ctx,
            Icon::Phone,
            label,
            call(false),
            false,
        ));
        if !header.call_going {
            buttons.push(header_icon_button(
                ctx,
                Icon::Video,
                backcord_iced_kit::i18n::tr("Start Video Call"),
                call(true),
                false,
            ));
        }
    }
    let mut push = |icon, label, message: Message, lit| {
        buttons.push(header_icon_button(ctx, icon, label, message, lit));
    };
    // Pop Out Chat: this conversation in a window of its own; in one, Stay
    // on Top.
    if let Some((icon, label, message, lit)) =
        crate::chatwin::header_button(&ctx.layout.prefs, ctx.state.selected.as_deref())
    {
        push(icon, label, message, lit);
    }
    // Floating Notes' pencil: the notepad of this conversation.
    if crate::floating_notes::offers(&ctx.layout.prefs) && ctx.state.selected.is_some() {
        push(
            Icon::Pencil,
            backcord_iced_kit::i18n::tr("Notes"),
            Message::Notes(crate::floating_notes::Event::Toggle),
            false,
        );
    }
    if header.can_threads {
        let open = ctx.state.thread_list().is_some();
        push(
            Icon::Thread,
            backcord_iced_kit::i18n::tr("Threads"),
            Message::Popover(crate::header_popovers::Event::Threads),
            open,
        );
    }
    if header.can_notify {
        if header.muted {
            push(
                Icon::BellOff,
                backcord_iced_kit::i18n::tr("Notification settings, muted"),
                Message::Bell,
                false,
            );
        } else {
            push(
                Icon::Bell,
                backcord_iced_kit::i18n::tr("Notification settings"),
                Message::Bell,
                false,
            );
        }
    }
    // Stream Proof's button, on the header.
    if crate::stream_proof::location(&ctx.layout.prefs, ctx.own_title_bar)
        == Some(crate::stream_proof::HEADER_BAR)
    {
        push(
            if ctx.stream_proof {
                Icon::EyeOff
            } else {
                Icon::Eye
            },
            if ctx.stream_proof {
                backcord_iced_kit::i18n::tr("Turn Stream Proof off")
            } else {
                backcord_iced_kit::i18n::tr("Turn Stream Proof on")
            },
            Message::StreamProof(crate::stream_proof::Event::Toggle),
            ctx.stream_proof,
        );
    }
    if header.can_pin {
        push(
            Icon::Pin,
            backcord_iced_kit::i18n::tr("Pinned messages"),
            Message::Popover(crate::header_popovers::Event::Pins),
            crate::header_popovers::pins_open(ctx.state),
        );
    }
    if let Some(room) = &header.export {
        push(
            Icon::Download,
            backcord_iced_kit::i18n::tr("Export chat"),
            Message::ChatExport(crate::chat_export::Event::Open(room.clone())),
            false,
        );
    }
    if let Some(one_to_one) = header.add_people {
        let label = if one_to_one {
            backcord_iced_kit::i18n::tr("Add friends to DM")
        } else {
            backcord_iced_kit::i18n::tr("Add friends to the group")
        };
        push(
            Icon::UserPlus,
            label,
            Message::Popover(crate::header_popovers::Event::AddPeople),
            crate::header_popovers::people_open(ctx.state),
        );
    }
    // The call's signal, in the conversation it's in, as in Discord's
    // voice panel.
    if let Some(signal) = header_signal(ctx) {
        buttons.push(signal);
    }
    // Lit too while it's in a window of its own, which a press brings
    // forward; a right press has the panel's menu.
    let out = ctx.open.out;
    let listed = shown || out.members;
    if header.members_available && !header.direct {
        buttons.push(with_menu(
            header_icon_button(
                ctx,
                Icon::Users,
                members,
                Message::Members(crate::members::Event::Toggle),
                listed,
            ),
            Panel::Members,
        ));
    }
    let mut push = |icon, label, message, lit| {
        buttons.push(header_icon_button(ctx, icon, label, message, lit));
    };
    // A thread's, after its member list, as in Discord's toolbar.
    if header.thread {
        push(
            Icon::Ellipsis,
            backcord_iced_kit::i18n::tr("More"),
            Message::Popover(crate::header_popovers::Event::ThreadMore),
            false,
        );
    }
    if header.profile_available
        && !out.profile
        && crate::conversation::side_alone(ctx.look.window.width, ctx.layout)
    {
        // No room for the panel beside the chat: the profile in full.
        push(
            Icon::User,
            backcord_iced_kit::i18n::tr("View Full Profile"),
            Message::Profile(crate::profile::Event::Enlarge(None, true)),
            false,
        );
    } else if header.profile_available {
        let reading = ctx.layout.reading;
        let open = ctx.state.profile_panel && (!reading.on || reading.profile);
        let label = if open && !out.profile {
            backcord_iced_kit::i18n::tr("Hide profile")
        } else {
            backcord_iced_kit::i18n::tr("Show profile")
        };
        buttons.push(with_menu(
            header_icon_button(
                ctx,
                Icon::User,
                label,
                Message::Profile(crate::profile::Event::TogglePanel),
                open,
            ),
            Panel::Profile,
        ));
    }
    if header.members_available && header.direct {
        let toggle = members_toggle(ctx, members, listed);
        buttons.push(with_menu(toggle, Panel::Members));
    }
    let counted =
        !header.members_available && !header.profile_available && !header.members.is_empty();
    let mut taken = buttons.len() as f32 * (BUTTON + APART);
    if header.members_available && header.direct {
        // Its count's words, beside its icon.
        taken += header.members.chars().count() as f32 * 7.6 + 12.0;
    }
    if counted {
        taken += 24.0 + 40.0 + APART;
    }
    let mut squeezed = false;
    if let Some(placeholder) = &header.search {
        let room = column(ctx) - SIDES - NAME_ROOM - taken - APART;
        // The gaps between them stay, as their places do: the box keeps
        // its own place in the row, and so the keys.
        let given = taken - buttons.len() as f32 * APART;
        let (wide, gives) = crate::search::box_width(plain.searching, room, given);
        if gives {
            squeezed = true;
            taken -= given;
            for button in &mut buttons {
                *button = Space::new().into();
            }
        }
        taken += wide + APART;
        buttons.push(crate::search::header_search(
            plain.searching,
            placeholder,
            wide,
            plain,
        ));
    }
    if counted && !squeezed {
        // The count alone on one line, "6 members" in its tooltip: the
        // words wrapped under the number and ran into the search.
        let shown = header
            .member_count
            .map_or_else(|| header.members.clone(), |count| count.to_string());
        let face = row![
            ctx.look.glyph(Icon::Users, 18, theme.muted),
            count_text(ctx, shown, theme.muted)
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        buttons.push(
            tooltip(
                face,
                controls::tip(theme, header.members.as_str()),
                tooltip::Position::Bottom,
            )
            .gap(6)
            .into(),
        );
    }
    (buttons, taken)
}

/// The call's signal in the conversation it's in, once it's
/// connected and measured: its ping under it, the details on a click.
fn header_signal<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    let voice = &state.voice;
    let here = voice.room.is_some() && voice.room == state.selected;
    if !here || !crate::call::voice_ready(voice) || !crate::call::details::link_measured(ctx) {
        return None;
    }
    let face = ctx.look.glyph(
        crate::call::signal_icon(voice.link_quality),
        GLYPH,
        crate::call::signal_ink(ctx.look.theme, voice.link_quality),
    );
    Some(crate::call::details::link_touch(
        ctx,
        face.boxed(BUTTON),
        true,
    ))
}

/// A count beside the members' icon, on one line, in the look's neon glow
/// while it has one.
fn count_text<'a>(
    ctx: crate::ctx::Ctx<'a>,
    count: impl Into<std::borrow::Cow<'a, str>>,
    ink: iced::Color,
) -> Element<'a, Message> {
    crate::elide::elide(count)
        .size(14)
        .font(MEDIUM)
        .color(ink)
        .shrink()
        .glow(f32::from(ctx.look.neon) / 100.0)
        .glow_ink(ctx.look.neon_ink(ink))
        .into()
}

/// A group DM's member list toggle: its icon and count.
fn members_toggle<'a>(
    ctx: crate::ctx::Ctx<'a>,
    label: &'static str,
    open: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ink = if open {
        theme.channel_white
    } else {
        theme.nav_read
    };
    let face = row![
        ctx.look.glyph(Icon::Users, GLYPH, ink),
        count_text(ctx, ctx.header.members.as_str(), ink)
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let face = button(
        container(face)
            .padding([0, 8])
            .height(BUTTON)
            .align_y(Alignment::Center),
    )
    .padding(0)
    .on_press(Message::Members(crate::members::Event::Toggle))
    .style(lit_style(None, theme.wash(0.1), 6.0));
    let face = crate::widgets::press::key_button(
        label,
        theme.text,
        6.0,
        Some(Message::Members(crate::members::Event::Toggle)),
        face,
    );
    tooltip(face, controls::tip(theme, label), tooltip::Position::Bottom)
        .gap(6)
        .into()
}
