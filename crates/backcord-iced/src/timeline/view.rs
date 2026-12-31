//! The timeline drawn: its rows over their tints, the dividers, the
//! history's edge and Discord's welcome, the conversation's start, and
//! the bars that jump to the first unread message and to the present, and
//! the date over the timeline while it scrolls.

use std::sync::Arc;

use backcord_core::chat::ChatMessage;
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{Space, button, column, container, mouse_area, row, stack, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{Message, key},
    controls::bar,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    pictures::{Face, Icon},
    style::{corners, rounded},
    widgets::{Corner, Pointed, RightPress, Rows, Settle, Watch, hold::hold},
};

use super::{
    ASIDE, BOTH_WAYS, DIVIDER, EDGE, Edge, Event, Intro, KEYED_EDGE, MENTION_EDGE, MENTIONED_HOVER,
    ONE_WAY, PRESENT_BAR, REPLY_TARGET_HOVER, ROW_GAP, RowLook, TAIL, TIMELINE, UNREAD_BAR,
    top_space,
};

/// What the unread bar says: how many new messages (more when the window
/// is older ones), since when.
pub fn unread_label(unread: &[Arc<ChatMessage>], more: bool) -> String {
    let count = unread.iter().filter(|message| !message.own).count();
    let messages = if count == 1 && !more {
        "message"
    } else {
        "messages"
    };
    let count = if more {
        format!("{count}+")
    } else {
        count.to_string()
    };
    let Some(first) = unread.first().filter(|first| first.time.contains(':')) else {
        return format!("{count} new {messages}");
    };
    // On the clock Messages' settings chose; the core's own is always the
    // 24-hour one.
    let time = match i64::try_from(first.timestamp) {
        Ok(seconds) if seconds != 0 => backcord_core::clock::timestamp(seconds, 't'),
        _ => first.time.clone(),
    };
    let on = backcord_core::clock::day(first.timestamp);
    if on.is_empty() || on == backcord_core::clock::day(backcord_core::clock::now_ms() / 1000) {
        format!("{count} new {messages} since {time}")
    } else {
        format!("{count} new {messages} since {time} on {on}")
    }
}

/// The open conversation's messages. While another's are read from the disk,
/// a frame or two, the ones before stay ([`hold`]).
pub(crate) fn timeline<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let edge = &ctx.lanes.timeline.edge;
    let room = ctx.state.selected.as_deref();
    let waits =
        room.is_some() && !edge.ready && !edge.failed && ctx.lanes.timeline.messages.is_empty();
    hold(
        messages(ctx),
        "timeline",
        key(room.unwrap_or_default()),
        waits,
    )
}

fn messages<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    if ctx.lanes.timeline.messages.is_empty() {
        return conversation_start(ctx);
    }
    let (first, last) = ctx.lanes.timeline.in_view(crate::sync::MARGIN);
    // While someone reads earlier ones, the row at the view's top, or the
    // one just jumped to: it and those after it keep their tops as they're
    // measured.
    let pivot = (!ctx.lanes.timeline.at_end).then(|| {
        let (anchor, _) = ctx.lanes.timeline.anchor_row();
        // One that folds is held by its foot: those after it stay.
        let held = (first..last).find(|&index| {
            let item = &ctx.lanes.timeline.messages[index].item;
            ctx.lanes.timeline.holds_foot(item)
        });
        let anchor = held.map_or(anchor, |held| anchor.max(held + 1));
        anchor.saturating_sub(first).min(last - first)
    });
    let mut rows = Rows::new(ctx.lanes.timeline.total_height()).measured(
        |heights| Message::Timeline(Event::Measured(heights)),
        ctx.lanes.timeline.found.clone(),
        pivot,
    );
    for index in first..last {
        rows.push(
            key(&ctx.lanes.timeline.messages[index].item),
            ctx.lanes.timeline.tops[index],
            ctx.lanes.timeline.heights[index],
            timeline_row(ctx, index),
        );
    }
    // A short history is held down, its newest message over the composer,
    // as the list is laid out: at whatever height it has then, which its
    // scrollable doesn't report while the rows fit in it.
    let list = crate::widgets::held_scroll_view(rows, &ctx.lanes.timeline.floor)
        .id(TIMELINE)
        .on_scroll(|viewport| Message::Timeline(Event::Scrolled(viewport)))
        .width(Length::Fill)
        .height(Length::Fill);
    // Its scroll reports build the view again only when they matter, and
    // the rows that pass under the pointer meanwhile not at all.
    let list = Settle::with(
        list,
        |message| match message {
            Message::Timeline(Event::Scrolled(viewport)) => Some(viewport),
            _ => None,
        },
        hovered,
        0.0,
    );
    // A press on no text clears the selection; letting go ends a drag.
    let list = Watch::new(
        list,
        ctx.lanes
            .timeline
            .selection
            .is_some()
            .then_some(Message::SelectClear),
        ctx.lanes.timeline.selecting.then_some(Message::SelectEnd),
    );
    // A box dragged from the list's blank space, or over the rows with
    // Ctrl held, picks the messages it touches, as Ctrl and a click does.
    let list = backcord_iced_kit::widgets::marquee::Marquee::new(
        list,
        ctx.look.theme.accent,
        |area, done| Message::Timeline(Event::Boxed(area, done)),
    )
    .forced(ctx.modifiers.control())
    .held_down(true)
    // Its start stays on the message it was pressed on as earlier history
    // comes above it.
    .on_start(|at| Message::Timeline(Event::BoxFrom(at.y)))
    .start(crate::timeline::picks::box_start(ctx.lanes.timeline));
    let mut layers = stack![list].width(Length::Fill).height(Length::Fill);
    // What floats over the list, a card's video playing leaves out of its
    // web view (`web_video::cover`).
    if let Some(typing) = crate::typing::view(ctx) {
        layers = layers.push(typing);
    }
    // Discord's banner runs across the top, 7 px in from the left and 17
    // from the right.
    let unread = unread_bar(ctx);
    let barred = unread.is_some();
    if let Some(bar) = unread {
        let bar = crate::web_video::cover(bar);
        layers = layers.push(container(bar).width(Length::Fill).padding(Padding {
            left: 7.0,
            right: 17.0,
            ..Padding::ZERO
        }));
    }
    if let Some(pill) = date_pill(ctx) {
        let top = if barred { UNREAD_BAR + 8.0 } else { 8.0 };
        layers = layers.push(
            container(crate::web_video::cover(pill))
                .width(Length::Fill)
                .padding(Padding::ZERO.top(top))
                .align_x(Alignment::Center),
        );
    }
    if ctx.state.detached || ctx.lanes.timeline.origin().is_some() || ctx.lanes.timeline.far_up() {
        layers = layers.push(
            container(crate::web_video::cover(present_bar(ctx)))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(Padding::ZERO.bottom(8))
                .align_x(Alignment::Center)
                .align_y(Alignment::End),
        );
    }
    // A press notes where the list is in the window, for the menus and
    // cards its rows open: what's over the list comes and goes.
    crate::widgets::Spot::new(layers, &ctx.lanes.timeline.place).into()
}

/// What a row says as the pointer comes onto it or leaves it, or onto a
/// reaction, a voice message, a video or a picture in it: told once the list is
/// still ([`Settle`]).
pub(crate) fn hovered(message: &Message) -> Option<Pointed> {
    let (kind, id, entered) = match message {
        Message::Timeline(Event::PointRow(item, entered)) => (0, key(item), *entered),
        Message::Timeline(Event::PointReaction(item, reaction, entered)) => {
            (1, key(item) ^ key(reaction).rotate_left(1), *entered)
        }
        Message::Voice(crate::playback::Event::Point(item, entered)) => (2, key(item), *entered),
        Message::Clip(crate::playback::Clip::Point(clip, entered)) => (3, key(clip), *entered),
        // A picture to fetch ahead of a click: of those that pass, only the
        // one the pointer rests on.
        Message::Image(crate::image_viewer::Event::Ahead(..)) => (4, 0, true),
        _ => return None,
    };
    Some(Pointed {
        // The same message by another kind is another thing.
        of: id.wrapping_add(kind),
        entered,
    })
}

/// One row: the history's edge above the first, a divider above a new
/// day or the first unread message, then the message on its tint.
pub fn timeline_row<'a>(ctx: crate::ctx::Ctx<'a>, index: usize) -> Element<'a, Message> {
    let (Some(message), Some(look)) = (ctx.row_message(index), ctx.row_look(index)) else {
        return Space::new().into();
    };
    let theme = ctx.look.theme;
    let aside = index >= ASIDE;
    let edge = if aside {
        index == ASIDE && ctx.lanes.aside.is_some_and(|aside| aside.ready)
    } else {
        index == 0 && ctx.lanes.timeline.edge.ready
    };
    let head = edge || look.divided();
    let mut whole = column![].width(Length::Fill);
    if head {
        let mut above = column![].width(Length::Fill);
        if edge && aside {
            above = above.push(crate::thread::aside_edge(ctx));
        } else if edge {
            above = above.push(history_edge(ctx));
        }
        if look.divided() {
            above = above.push(divider(ctx, look));
        }
        whole = whole.push(container(above).padding(
            Padding::ZERO.top(top_space(look) - if look.divided() { DIVIDER } else { 0.0 }),
        ));
    }
    // The pointer on a card's video playing, over BACKCORD's window, is
    // still on its message.
    let pointed = ctx.pointed.message.as_deref() == Some(message.item.as_str())
        || crate::web_video::pointed_at(ctx, &message.item);
    let ctx = crate::when_animated::for_message(ctx, pointed);
    // The channel and the thread beside each tint the one jumped to there.
    let (lit, jump) = if aside {
        ctx.lanes
            .aside
            .map_or((None, 0), |aside| (aside.lit.as_deref(), aside.jumps))
    } else {
        let timeline = ctx.lanes.timeline;
        let count = timeline.jumped.as_ref().map_or(0, |(_, count)| *count);
        (timeline.jump_lit.as_deref(), count)
    };
    let jumped = lit == Some(message.item.as_str());
    let edited = ctx.composer.editing.as_deref() == Some(message.item.as_str());
    // The message a reply being written answers is blurple, not gold.
    let target = !aside
        && matches!(
            ctx.state.compose(),
            Some(backcord_core::application::Compose::Reply { item, .. })
                if item.as_str() == message.item.as_str()
        );
    let official = crate::message::official_look(ctx, message);
    let picked = crate::timeline::picks::picked(ctx.lanes.timeline, &message.item);
    let ground = if picked {
        Some(Color {
            a: 0.18,
            ..theme.accent
        })
    } else if edited {
        // Discord's edit tint (#29292d on its dark theme).
        Some(crate::theme::mix(theme.active, theme.chat, 0.84))
    } else if target {
        Some(lifted(theme.reply_highlight, pointed, REPLY_TARGET_HOVER))
    } else if look.highlighted {
        Some(lifted(theme.mention_highlight, pointed, MENTIONED_HOVER))
    } else if let Some((color, _, true)) = official {
        Some(lifted(
            Color {
                a: 0.1,
                ..crate::style::hex(color)
            },
            pointed,
            2.0,
        ))
    } else if pointed {
        Some(theme.row_hover)
    } else {
        None
    };
    // The tint starts under the gap that sets a group apart from the one
    // above it, as Discord's does.
    let gap = if !head && look.first {
        crate::access::group_gap()
    } else {
        0.0
    };
    // Smooth Messages: a new message comes in with a glow that fades.
    let ground = crate::look_more::arriving(&message.item, theme.accent).or(ground);
    let tinted = container(crate::message::message_content(ctx, index, look))
        .width(Length::Fill)
        .padding(Padding {
            top: if head || look.first {
                0.0
            } else {
                top_space(look)
            },
            bottom: ROW_GAP,
            ..Padding::ZERO
        })
        .style(move |_| container::Style {
            background: ground.map(Into::into),
            ..container::Style::default()
        });
    // A message jumped to is tinted a moment, under what else tints it.
    let flash = jumped.then_some(Color {
        a: 0.2,
        ..theme.accent
    });
    let content = container(super::flash::under(tinted, flash, jump))
        .width(Length::Fill)
        .padding(Padding::ZERO.top(gap));
    let mut content = stack![content];
    // The edges run down the message, from under the gap.
    let edged = |ink: Color, width: f32| {
        container(bar(ink, width, Length::Fill))
            .height(Length::Fill)
            .padding(Padding::ZERO.top(gap))
    };
    let solid = |tint: Color| Color { a: 1.0, ..tint };
    if target {
        content = content.push(edged(solid(theme.reply_highlight), MENTION_EDGE));
    } else if look.highlighted {
        content = content.push(edged(solid(theme.mention_highlight), MENTION_EDGE));
    } else if let Some((color, _, true)) = official {
        content = content.push(edged(crate::style::hex(color), MENTION_EDGE));
    }
    let keyed = ctx.lanes.keyed == Some(message.item.as_str());
    if picked || keyed {
        content = content.push(edged(theme.accent, KEYED_EDGE));
    }
    // The hover bar floats over the row's top edge, so it never moves
    // the timeline. It stays while what it opened is open or Tab goes round
    // the message, and waits while a player's volume is open over it.
    let kept = crate::message::hover_bar::kept(ctx, &message.item)
        || (keyed && backcord_iced_kit::widgets::press::held().is_some());
    if (pointed || kept)
        && !crate::playback::volume_open_in(ctx, &message.item)
        && let Some(actions) = crate::message::hover_bar::hover_bar(ctx, index)
    {
        let body = if head { 0.0 } else { top_space(look) };
        let actions = crate::web_video::cover(actions);
        content = content.push(Corner::new(actions, 16.0, body - 16.0));
    }
    // A right click opens the message's menu where the pointer is: the
    // press is in the list's space, which the lane's corner, as the press
    // itself notes it, makes the window's.
    // Ctrl and a click picks it with others; a click without lets go of
    // those picked.
    let content = crate::widgets::CtrlPress::new(
        content,
        ctx.modifiers.control(),
        Message::Timeline(Event::PickRow(look.item.clone())),
        (!ctx.lanes.timeline.picked.is_empty()).then_some(Message::Timeline(Event::ClearPicks)),
    );
    // Message Click Actions, in Extra Features.
    let content = crate::composing::row_clicks(ctx, content, message, &look.item, aside);
    let item = look.item.clone();
    let content = RightPress::new(content, move |at| {
        let (lane, _) = ctx.lane_place(index);
        let origin = iced::Vector::new(lane.left, lane.top);
        Message::Timeline(Event::RowMenu(item.clone(), at + origin))
    });
    let content = mouse_area(content)
        .on_enter(Message::Timeline(Event::PointRow(look.item.clone(), true)))
        .on_exit(Message::Timeline(Event::PointRow(look.item.clone(), false)));
    // Tab goes round what's in the message stepped on, and past the others;
    // one being edited has its buttons among the window's.
    whole = if aside || edited {
        whole.push(content)
    } else {
        whole.push(container(content).id(if keyed {
            crate::app::focus::KEYED
        } else {
            crate::app::focus::MESSAGE
        }))
    };
    if look.last {
        whole = whole.push(Space::new().height(TAIL - ROW_GAP));
    }
    // A window of older messages ends with what's after it: newer
    // messages loading, or a way to load them.
    if !aside
        && index + 1 == ctx.lanes.timeline.messages.len()
        && ctx.lanes.timeline.edge.foot() > 0.0
    {
        let edge = &ctx.lanes.timeline.edge;
        whole = whole.push(
            container(edge_button(
                ctx,
                edge.loading_later,
                edge.later_failed,
                true,
                Message::Timeline(Event::Later),
            ))
            .height(edge.foot())
            .padding(Padding {
                top: 4.0,
                bottom: 8.0,
                ..Padding::ZERO
            })
            .center_x(Length::Fill)
            .align_y(Alignment::Center),
        );
    }
    // One that just came rises into its place.
    let came = ctx.lanes.timeline.fresh.message(&message.id);
    crate::widgets::come::enters(whole, came, crate::widgets::come::How::Rise(12.0))
}

/// A new day's date, and above the first unread message Discord's
/// new-messages marker, in the middle of one line: a red line across the row
/// (the date in red when both are here) ending in a red "NEW" tag with a
/// notched left end. Measured: the line is 1 px, from 15 px to 31 px short of
/// the row's right edge, and the tag 13 px tall with 10 px bold capitals.
/// The red is the theme's danger.
pub(super) fn divider<'a>(ctx: crate::ctx::Ctx<'a>, look: &'a RowLook) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let new = look.unread_start;
    // Terminal: endcord's grey line and its day in italics.
    let terminal = crate::terminal::on(theme);
    let ink = if new {
        theme.danger
    } else if terminal {
        crate::terminal::STAMP
    } else {
        theme.line
    };
    let line = || {
        container(bar(ink, Length::Fill, 1))
            .width(Length::Fill)
            .center_y(Length::Fill)
    };
    let mut middle = row![line()].align_y(Alignment::Center);
    if let Some(day) = &look.day {
        middle = middle
            .push(
                container(
                    text(day.as_str())
                        .size(12)
                        .font(if terminal {
                            crate::fonts::ITALIC
                        } else {
                            SEMIBOLD
                        })
                        .color(if new {
                            theme.danger_text
                        } else if terminal {
                            crate::terminal::STAMP
                        } else {
                            theme.muted
                        }),
                )
                .padding([0, 10]),
            )
            .push(line());
    }
    if new {
        middle = middle.push(if terminal {
            // endcord's: the word in red at the line's end.
            Element::from(
                container(
                    text(backcord_iced_kit::i18n::tr("New"))
                        .size(13)
                        .color(theme.danger_text),
                )
                .padding(Padding::ZERO.left(4)),
            )
        } else {
            new_tag(ctx)
        });
    }
    container(middle)
        .padding(Padding {
            left: if new { 15.0 } else { 16.0 },
            right: if new { 30.0 } else { 16.0 },
            bottom: 6.0,
            top: 0.0,
        })
        .height(DIVIDER)
        .into()
}

/// The "NEW" tag at the marker's right end: a red pill with a point at its
/// left end that narrows to the line's height.
fn new_tag<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ink = theme.on_danger;
    let [red, ..] = crate::theme::faces(theme.danger, theme.danger_hover, ink);
    let pill = container(
        text(backcord_iced_kit::i18n::tr("NEW"))
            .size(10)
            .font(BOLD)
            .color(ink),
    )
    .padding([0, 4])
    .height(13)
    .align_y(Alignment::Center)
    .style(move |_| rounded(red, 3));
    stack![
        container(pill).padding(Padding::ZERO.left(6)),
        ctx.look.glyph(Icon::NoticeNotch, 13, red)
    ]
    .into()
}

/// The history's edge: Discord's welcome at a server channel's start, a
/// line at another's, else the Earlier messages button, loading or failed.
pub(super) fn history_edge<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    if ctx.lanes.timeline.edge.welcome() {
        return welcome(ctx);
    }
    edge_line(
        ctx,
        &ctx.lanes.timeline.edge,
        Message::Timeline(Event::Earlier),
    )
}

/// The history's edge of a timeline whose start has no welcome: where
/// it starts, or Earlier messages (`earlier`), loading, or failed.
pub fn edge_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    edge: &Edge,
    earlier: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let shown: Element<'a, Message> = if edge.start {
        let words = if edge.direct {
            format!("This is the beginning of your messages with {}.", edge.name)
        } else if edge.thread {
            format!("This is the start of the {} thread.", edge.name)
        } else {
            format!("This is the start of #{}.", edge.name)
        };
        // On one line, as it's as high as a button.
        crate::elide::elide(backcord_iced_kit::i18n::t(words))
            .size(14)
            .color(theme.muted)
            .shrink()
            .into()
    } else {
        edge_button(ctx, edge.loading, edge.failed, false, earlier)
    };
    container(shown)
        .width(Length::Fill)
        .height(EDGE)
        .padding(Padding {
            top: 4.0,
            bottom: 8.0,
            left: 16.0,
            right: 16.0,
        })
        .center_x(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}

/// Earlier messages, or with `newer` Newer messages, as a pill that
/// loads them (`load`): loading, or failed and offering a retry.
pub(super) fn edge_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    loading: bool,
    failed: bool,
    newer: bool,
    load: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let which = if newer { "newer" } else { "earlier" };
    let (icon, ink, words) = if loading {
        (
            Icon::History,
            theme.secondary,
            backcord_iced_kit::i18n::t(format!("Loading {which} messages...")),
        )
    } else if failed {
        (
            Icon::TriangleAlert,
            theme.danger,
            backcord_iced_kit::i18n::t(format!("Couldn't load {which} messages. Retry")),
        )
    } else if newer {
        (
            Icon::History,
            theme.secondary,
            backcord_iced_kit::i18n::tr("Newer messages").to_owned(),
        )
    } else {
        (
            Icon::History,
            theme.secondary,
            backcord_iced_kit::i18n::tr("Earlier messages").to_owned(),
        )
    };
    let face = row![
        ctx.look.glyph(icon, 16, ink),
        text(words.clone())
            .size(14)
            .font(MEDIUM)
            .color(theme.secondary)
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let enabled = !loading && !ctx.state.preview;
    let (rest, lit) = (theme.raised, theme.active);
    button(
        container(face)
            .padding(Padding {
                left: 12.0,
                right: 14.0,
                ..Padding::ZERO
            })
            .height(30)
            .align_y(Alignment::Center),
    )
    .padding(0)
    .on_press_maybe(enabled.then_some(load))
    .style(crate::controls::lit_style(Some(rest), lit, 15.0))
    .by_keys_as(
        words,
        crate::widgets::press::Role::Button,
        theme.text,
        enabled,
    )
}

/// Discord's welcome: a server's in two lines over its line of text, a
/// channel's under a hash in a circle.
pub(super) fn welcome<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let edge = &ctx.lanes.timeline.edge;
    if edge.intro == Intro::Direct {
        return direct_welcome(ctx);
    }
    let theme = ctx.look.theme;
    let title = |words: String, weight| {
        // A long name is cut to the room there is.
        crate::elide::elide(words)
            .size(32)
            .font(weight)
            .color(theme.text)
            .line_height(40.0)
            .centred()
    };
    let mut block = column![]
        .align_x(Alignment::Center)
        .width(Length::Fill)
        .padding(Padding {
            top: 47.0,
            bottom: 12.0,
            ..Padding::ZERO
        });
    let note = match &edge.intro {
        Intro::Server(name) => {
            block = block
                .push(title(
                    backcord_iced_kit::i18n::tr("Welcome to").to_owned(),
                    SEMIBOLD,
                ))
                .push(title(name.clone(), SEMIBOLD));
            text(backcord_iced_kit::i18n::tr(
                "This is the beginning of this server.",
            ))
            .size(14)
        }
        _ => {
            let field = theme.field;
            block = block
                .push(
                    container(ctx.look.glyph(Icon::Hash, 40, theme.text))
                        .center(68)
                        .style(move |_| rounded(field, 34)),
                )
                .push(Space::new().height(8))
                .push(title(
                    backcord_iced_kit::i18n::t(format!("Welcome to #{}!", edge.name)),
                    BOLD,
                ));
            text(backcord_iced_kit::i18n::t(format!(
                "This is the start of the #{} channel.",
                edge.name
            )))
            .size(16)
        }
    };
    block
        .push(Space::new().height(8))
        .push(note.color(theme.secondary).height(20))
        .height(ctx.lanes.timeline.edge.height())
        .into()
}

/// A one-to-one DM's opening, as Discord's: the other person's avatar,
/// name and handle, what this is, and what they share with this account,
/// with what to do about them as Discord's buttons there: Add Friend,
/// Accept or Ignore their request, Remove Friend, Block, or Unblock.
fn direct_welcome<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let edge = &ctx.lanes.timeline.edge;
    let theme = ctx.look.theme;
    let bright = theme.text;
    // The profile beside the DM, once it's for this person, has the handle
    // and what is shared.
    let person = ctx
        .state
        .selected_room()
        .and_then(|room| room.person.as_deref());
    let look = ctx
        .profiles
        .panel
        .as_ref()
        .map(|shown| &shown.look)
        .filter(|look| Some(look.profile().id.as_str()) == person);
    let mut block = column![
        ctx.face(Face::new(ctx.header.avatar.as_deref(), &edge.name, 80.0)),
        Space::new().height(8),
        crate::elide::elide(edge.name.as_str())
            .size(32)
            .font(BOLD)
            .color(bright)
            .line_height(40.0),
    ]
    .width(Length::Fill)
    .padding(Padding {
        top: 16.0,
        right: 16.0,
        bottom: 12.0,
        left: 16.0,
    });
    if let Some(look) = look {
        block = block.push(Space::new().height(8)).push(
            crate::elide::elide(look.profile().handle.as_str())
                .size(24)
                .font(MEDIUM)
                .color(bright)
                .line_height(32.0),
        );
    }
    // One sentence, which wraps as one where the timeline is narrow.
    let spans: Vec<iced::advanced::text::Span<'a, (), iced::Font>> = vec![
        iced::widget::span(backcord_iced_kit::i18n::tr(
            "This is the beginning of your direct message history with ",
        ))
        .color(theme.text),
        iced::widget::span(edge.name.as_str())
            .font(BOLD)
            .color(bright),
        iced::widget::span(".").color(theme.text),
    ];
    block = block
        .push(Space::new().height(18))
        .push(iced::widget::rich_text(spans).size(16).line_height(1.5));
    let mut line = row![].spacing(12).align_y(Alignment::Center);
    let dot = theme.faint;
    if let Some(look) = look
        && let Some(server) = look.profile().servers.first()
    {
        line = line
            .push(
                row![
                    ctx.avatar(server.icon.as_deref(), &server.name, 24.0, 6.0, 1.0),
                    text(look.mutual_servers.as_str())
                        .size(14)
                        .color(theme.secondary),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .push(
                container(Space::new())
                    .width(4)
                    .height(4)
                    .style(move |_| rounded(dot, 2)),
            );
    }
    let button_face =
        |words: &'static str, rest: Color, lit: Color, ink: Color, press: Option<Message>| {
            let on = press.is_some();
            button(
                container(text(words).size(14).font(SEMIBOLD).color(ink))
                    .padding([0, 16])
                    .height(32)
                    .align_y(Alignment::Center),
            )
            .padding(0)
            .on_press_maybe(press)
            .style(crate::controls::lit_style(Some(rest), lit, 8.0))
            .by_keys_as(words, crate::widgets::press::Role::Button, ink, on)
        };
    let rest = theme.raised;
    let mut actions = row![].spacing(8);
    if let Some(person) = person {
        use crate::profile::{Event as Profile, Relate};
        use backcord_core::application::Relation;
        let relate = |relate| Some(Message::Profile(Profile::Relate(person.to_owned(), relate)));
        let primary = |words, press| {
            let (rest, lit, ink) = theme.accent_face();
            button_face(words, rest, lit, ink, press)
        };
        let secondary = |words, press| button_face(words, rest, theme.active, theme.text, press);
        // Discord's buttons by how this account stands with them: a
        // blocked person only unblocks; a bot can't be befriended.
        if ctx.state.is_blocked(person) {
            actions = actions.push(secondary(
                backcord_iced_kit::i18n::tr("Unblock"),
                relate(Relate::Unblock),
            ));
        } else {
            match ctx.state.relation(person) {
                Relation::Stranger => {
                    actions = actions.push(primary(
                        backcord_iced_kit::i18n::tr("Add Friend"),
                        relate(Relate::Befriend),
                    ));
                }
                Relation::Incoming => {
                    actions = actions
                        .push(primary(
                            backcord_iced_kit::i18n::tr("Accept Request"),
                            relate(Relate::Befriend),
                        ))
                        .push(secondary(
                            backcord_iced_kit::i18n::tr("Ignore Request"),
                            relate(Relate::Ignore),
                        ));
                }
                Relation::Outgoing => {
                    actions = actions.push(primary(
                        backcord_iced_kit::i18n::tr("Friend Request Sent"),
                        None,
                    ));
                }
                Relation::Friend => {
                    actions = actions.push(secondary(
                        backcord_iced_kit::i18n::tr("Remove Friend"),
                        relate(Relate::Unfriend),
                    ));
                }
                Relation::Bot | Relation::Me => {}
            }
            actions = actions.push(secondary(
                backcord_iced_kit::i18n::tr("Block"),
                relate(Relate::Block),
            ));
        }
    }
    // Its own height, taller where the sentence wraps: the row's measure
    // takes it up in place of the estimate.
    block
        .push(Space::new().height(6))
        .push(
            line.push(actions.wrap().vertical_spacing(8))
                .wrap()
                .vertical_spacing(8),
        )
        .height(Length::Shrink)
        .into()
}

/// Messages on their way: rows the shape of messages, held to the bottom
/// as the messages will be, each a round face, a name and a line or more.
pub fn messages_skeleton<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    const ROWS: [(f32, &[f32]); 5] = [
        (92.0, &[380.0, 220.0]),
        (120.0, &[300.0]),
        (76.0, &[420.0, 340.0, 160.0]),
        (104.0, &[260.0]),
        (88.0, &[360.0, 200.0]),
    ];
    let theme = ctx.look.theme;
    let bone = |width: f32, height: f32, radius: f32| {
        crate::widgets::skeleton::bone(theme, width, height, radius)
    };
    let mut rows = column![].spacing(22).padding(16).width(Length::Fill);
    for (name, lines) in ROWS {
        let mut words = column![bone(name, 12.0, 6.0)]
            .spacing(8)
            .padding(Padding::ZERO.top(4));
        for &line in lines {
            words = words.push(bone(line, 12.0, 6.0));
        }
        rows = rows.push(row![bone(40.0, 40.0, 20.0), words].spacing(16));
    }
    container(rows)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::End)
        .clip(true)
        .into()
}

/// An empty conversation's opening; while it loads, a skeleton of rows.
pub(super) fn conversation_start<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let edge = &ctx.lanes.timeline.edge;
    if ctx.state.selected.is_some() && !edge.ready {
        // Refused, it says so and tries again on a click.
        return if edge.failed {
            let earlier = Message::Timeline(Event::Earlier);
            container(edge_button(ctx, edge.loading, true, false, earlier))
                .center(Length::Fill)
                .into()
        } else {
            messages_skeleton(ctx)
        };
    }
    let theme = ctx.look.theme;
    let mut start = column![].spacing(8).padding(24).width(Length::Fill);
    if ctx.state.selected.is_some() && edge.ready {
        if edge.direct {
            start = start.push(ctx.face(Face::new(
                ctx.header.avatar.as_deref(),
                &ctx.header.name,
                72.0,
            )));
        } else {
            let raised = theme.raised;
            let icon = ctx.header.icon.unwrap_or(Icon::Hash);
            start = start.push(
                container(ctx.look.glyph(icon, 36, theme.text))
                    .center(68)
                    .style(move |_| rounded(raised, 34)),
            );
        }
    }
    let (title, size) = if !edge.ready {
        (
            backcord_iced_kit::i18n::tr("Loading conversation...").to_owned(),
            18,
        )
    } else if edge.direct || edge.thread {
        (edge.name.clone(), 28)
    } else {
        (
            backcord_iced_kit::i18n::t(format!("Welcome to #{}", edge.name)),
            28,
        )
    };
    start = start.push(text(title).size(size).font(BOLD).color(theme.text));
    if edge.ready {
        let words = if edge.direct {
            format!("This is the beginning of your messages with {}.", edge.name)
        } else if edge.thread {
            format!(
                "This is the start of the {} thread. No messages here yet.",
                edge.name
            )
        } else {
            format!("This is the start of #{}. No messages here yet.", edge.name)
        };
        start = start.push(text(backcord_iced_kit::i18n::t(words)).color(theme.secondary));
    }
    container(start)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::End)
        .into()
}

/// Until the newest message is read, Discord's banner across the top: how
/// much is new and since when, which jumps to the first on a click, and Mark
/// as read at its right end. Measured: 34 px tall, square at the top and
/// rounded 8 px at the bottom, 14 px semibold text 21 px in from the left.
pub(super) fn unread_bar<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    if state.caught_up {
        return None;
    }
    let index = ctx.lanes.timeline.unread_index(ctx.state)?;
    let theme = ctx.look.theme;
    let label = backcord_iced_kit::i18n::t(unread_label(
        &ctx.lanes.timeline.messages[index..],
        state.detached,
    ));
    let ink = theme.accent_ink();
    let named = label.clone();
    let jump = button(
        container(
            crate::elide::elide(label)
                .size(14)
                .font(SEMIBOLD)
                .color(ink),
        )
        .padding(Padding::ZERO.left(21))
        .height(UNREAD_BAR)
        .width(Length::Fill)
        .align_y(Alignment::Center),
    )
    .padding(0)
    .width(Length::Fill)
    .on_press(Message::Timeline(Event::JumpUnread))
    .style(|_, _| button::Style::default())
    .by_keys(named, ink);
    let mark = button(
        container(
            row![
                text(backcord_iced_kit::i18n::tr("Mark as read"))
                    .size(14)
                    .font(SEMIBOLD)
                    .color(ink)
                    .wrapping(text::Wrapping::None),
                ctx.look.glyph(Icon::MarkRead, 19, ink),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .center_y(Length::Fill),
    )
    .padding(Padding::ZERO.right(23).left(12))
    .height(UNREAD_BAR)
    .on_press(Message::Timeline(Event::MarkRead))
    .style(|_, _| button::Style::default())
    .by_keys(backcord_iced_kit::i18n::tr("Mark as read"), ink);
    // What did I miss, in Plugins, where many are unread.
    let unread = ctx.lanes.timeline.messages.len() - index;
    let missed = crate::missed::bar_button(ctx, unread).map(|open| {
        button(
            container(
                text(backcord_iced_kit::i18n::tr("What did I miss"))
                    .size(14)
                    .font(SEMIBOLD)
                    .color(ink)
                    .wrapping(text::Wrapping::None),
            )
            .center_y(Length::Fill),
        )
        .padding([0, 12])
        .height(UNREAD_BAR)
        .on_press(open)
        .style(|_, _| button::Style::default())
        .by_keys(backcord_iced_kit::i18n::tr("What did I miss"), ink)
    });
    let ground = theme.accent;
    Some(
        container(
            row![jump]
                .extend(missed)
                .push(mark)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            border: crate::style::round(corners([0.0, 0.0, 8.0, 8.0])),
            ..container::Style::default()
        })
        .into(),
    )
}

/// While the view scrolls away from the end, and a moment after, the
/// date of the message at its top, in a pill over the middle of the
/// timeline's top (`timeline::scroll::date_pill`).
fn date_pill<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let timeline = &ctx.lanes.timeline;
    if timeline.at_end || timeline.scrolled_at.is_none() || timeline.messages.is_empty() {
        return None;
    }
    let (index, _) = timeline.top_row();
    let day = backcord_core::clock::day(timeline.messages[index].timestamp);
    if day.is_empty() {
        return None;
    }
    let theme = ctx.look.theme;
    let (ground, edge) = (theme.raised, theme.edge);
    let pill = container(
        text(backcord_iced_kit::i18n::t(day))
            .size(12)
            .font(SEMIBOLD)
            .color(theme.secondary)
            .wrapping(text::Wrapping::None),
    )
    .padding([4, 12])
    .style(move |_| container::Style {
        background: Some(ground.into()),
        border: crate::style::edge(edge, 12.0),
        shadow: crate::style::pill_shadow(),
        ..container::Style::default()
    });
    Some(pill.into())
}

/// A window of older messages, or a view far above the newest, says so over
/// its end, with the way back: Discord's floating pill over the composer.
/// Measured: 50 px tall in a 1 px border with a 16 px radius, its button
/// 30 px tall with an 8 px radius. It's drawn in the theme's raised ground.
/// After a reply's quote was followed it leads back to the reply too.
pub(super) fn present_bar<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ground, edge, words) = (theme.raised, theme.edge, theme.secondary);
    let back = ctx.lanes.timeline.origin().is_some();
    let older = ctx.state.detached || !back;
    // A button lays its content at its top, so the label sits in a box as
    // tall as the button and centred in it: level with the words beside it.
    let go = |label: &'static str, event: Event, rest: Color, lit: Color, ink: Color| {
        button(
            container(
                text(label)
                    .size(14)
                    .font(SEMIBOLD)
                    .color(ink)
                    .wrapping(text::Wrapping::None),
            )
            .center_y(Length::Fill),
        )
        .padding([0, 11])
        .height(30)
        .on_press(Message::Timeline(event))
        .style(crate::controls::lit_style(Some(rest), lit, 8.0))
        .by_keys(label, ink)
    };
    let main = theme.accent_face();
    let mut face = row![].spacing(15).align_y(Alignment::Center);
    // The buttons leave the words no room in a narrow conversation.
    let room = if older && back { BOTH_WAYS } else { ONE_WAY };
    if ctx.lanes.timeline.width >= room {
        face = face.push(
            text(if older {
                backcord_iced_kit::i18n::tr("You're viewing older messages")
            } else {
                backcord_iced_kit::i18n::tr("You followed a reply")
            })
            .size(14)
            .font(MEDIUM)
            .color(words)
            .wrapping(text::Wrapping::None),
        );
    }
    if back {
        // The quieter of the two beside Jump to present.
        let (rest, lit, ink) = if older {
            (theme.hover, theme.active, theme.text)
        } else {
            main
        };
        face = face.push(go(
            backcord_iced_kit::i18n::tr("Back to reply"),
            Event::JumpBack,
            rest,
            lit,
            ink,
        ));
    }
    if older {
        let (rest, lit, ink) = main;
        face = face.push(go(
            backcord_iced_kit::i18n::tr("Jump to present"),
            Event::JumpPresent,
            rest,
            lit,
            ink,
        ));
    }
    container(face)
        .padding(Padding {
            left: 17.0,
            right: 13.0,
            top: 9.0,
            bottom: 9.0,
        })
        .height(PRESENT_BAR)
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            border: crate::style::edge(edge, 16.0),
            shadow: crate::style::pill_shadow(),
            ..container::Style::default()
        })
        .into()
}

/// A message's tint, `by` times as strong under the pointer.
fn lifted(tint: Color, pointed: bool, by: f32) -> Color {
    if pointed {
        Color {
            a: (tint.a * by).min(1.0),
            ..tint
        }
    } else {
        tint
    }
}
