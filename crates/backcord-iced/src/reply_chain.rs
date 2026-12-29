//! Reply Chain, in Plugins (off at first): a message's menu shows the
//! replies it's one of in order beside the chat, in the member list's place:
//! what it answers back to the first message, then it and the loaded answers
//! to it. The core follows it (`application/reply_chain.rs`) and asks
//! Discord for those not loaded one at a time.

use backcord_core::{
    application::{Action, ChainTop, ReplyChainInput},
    chat::ChatMessage,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Length, Padding, Task,
    widget::{Column, Id, column, container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    found::Found,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::inspect_tools_page::InspectTools,
    web_extras::Under,
};

/// Its list, for its scroll.
const LIST: &str = "reply-chain";

#[derive(Clone, Debug)]
pub enum Event {
    /// The chain of the open conversation's message with this item.
    Open(String),
    /// Goes on back, past where it stopped.
    More,
    /// Shows the message with this item in the chat.
    Jump(String),
    Close,
}

/// What the window keeps of it.
#[derive(Default)]
pub struct State {
    /// The messages laid out, as the core's list has them.
    laid: Vec<Found>,
    /// What had its place as it opened, to leave it to what opens after.
    under: Option<Under>,
}

/// Whether it shows beside the chat. A web page there lies over it.
pub fn beside(app: &App) -> bool {
    app.client.state().reply_chain.is_some()
}

/// Its row in a message's menu: one that answers another, or is answered.
pub fn message_rows(app: &App, message: &ChatMessage, index: usize) -> Vec<MenuRow> {
    let answered = || {
        let messages = &app.client.state().messages;
        messages.iter().any(|other| {
            let reply = other.reply.as_ref();
            reply.and_then(|reply| reply.item.as_deref()) == Some(message.item.as_str())
        })
    };
    if !crate::inspect_tools::on(&app.layout.prefs, InspectTools::ReplyChain)
        || index >= crate::timeline::ASIDE
        || message.notice.is_some()
        // The call has the panel's place.
        || crate::call::stage::voice_selected(app)
        || crate::call::stage::theatre_shown(app)
        || !(message.reply.is_some() || answered())
    {
        return Vec::new();
    }
    vec![MenuRow::new(
        MenuAct::ReplyChain,
        tr("Show Reply Chain"),
        Icon::Reply,
    )]
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(item) => {
            if !crate::inspect_tools::on(&app.layout.prefs, InspectTools::ReplyChain) {
                return Task::none();
            }
            crate::web_extras::close_beside();
            app.inspect_tools.chain.under = None;
            app.client
                .dispatch(Action::ReplyChain(ReplyChainInput::Open(item)));
        }
        Event::More => {
            app.client
                .dispatch(Action::ReplyChain(ReplyChainInput::More));
        }
        Event::Jump(item) => {
            let Some(chain) = &app.client.state().reply_chain else {
                return Task::none();
            };
            let room = chain.room.clone();
            app.client.dispatch(Action::JumpInRoom { room, item });
        }
        Event::Close => close(app),
    }
    app.sync()
}

/// Gives its place back.
pub fn close(app: &mut App) {
    if beside(app) {
        app.client
            .dispatch(Action::ReplyChain(ReplyChainInput::Close));
    }
    app.inspect_tools.chain = State::default();
}

/// After each change: its messages laid out as the core has them, only
/// those that changed.
pub fn sync(app: &mut App) {
    if !beside(app) {
        if !app.inspect_tools.chain.laid.is_empty() {
            app.inspect_tools.chain = State::default();
        }
        return;
    }
    if !crate::inspect_tools::on(&app.layout.prefs, InspectTools::ReplyChain) {
        close(app);
        return;
    }
    let mut before = std::mem::take(&mut app.inspect_tools.chain.laid);
    let Some(chain) = &app.client.state().reply_chain else {
        return;
    };
    let laid = chain
        .messages()
        .map(|message| {
            let kept = before
                .iter()
                .position(|found| *found.message == **message)
                .map(|at| before.swap_remove(at));
            kept.unwrap_or_else(|| crate::found::found(app, message.clone()))
        })
        .collect();
    app.inspect_tools.chain.laid = laid;
}

/// After each message: it gives its place to a search or a thread opened
/// since.
pub fn settle(app: &mut App) {
    if !beside(app) {
        return;
    }
    let now = Under::of(app);
    let before = app.inspect_tools.chain.under.as_ref();
    if before.is_some_and(|before| now.opened_since(before)) {
        close(app);
    } else {
        app.inspect_tools.chain.under = Some(now);
    }
}

/// The panel, while there's a chain.
pub fn view<'a>(state: &'a State, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let chain = ctx.state.reply_chain.as_ref()?;
    let theme = ctx.look.theme;
    let head = row![
        ctx.look.glyph(Icon::Reply, 18, theme.muted),
        container(
            crate::elide::elide(tr("Reply Chain"))
                .size(16)
                .font(crate::fonts::BOLD)
                .color(theme.text)
        )
        .width(Length::Fill),
        ctx.look
            .icon_button(Icon::X, tr("Close"), sent(Event::Close))
            .below(),
    ];
    let said = |words: &'static str| -> Element<'a, Message> {
        text(words)
            .size(14)
            .color(theme.muted)
            .wrapping(text::Wrapping::WordOrGlyph)
            .into()
    };
    let more = |label: &'static str| -> Element<'a, Message> {
        action(theme, label, Kind::Plain, Some(sent(Event::More))).into()
    };
    let top: Option<Element<'a, Message>> = match &chain.top {
        ChainTop::Start => None,
        ChainTop::Loading(_) => Some(said(tr("Loading earlier messages..."))),
        ChainTop::More => Some(more(tr("Load More"))),
        ChainTop::Gone => Some(said(tr(
            "The message before this one was deleted, or you can't see it.",
        ))),
        ChainTop::Failed => Some(
            column![
                said(tr("The message before this one couldn't be loaded.")),
                more(tr("Try Again")),
            ]
            .spacing(8)
            .into(),
        ),
    };
    let cards = state.laid.iter().map(|found| {
        let jump = sent(Event::Jump(found.message.item.clone()));
        crate::found::found_view(ctx, found, jump)
    });
    let list = Column::with_children(top.into_iter().chain(cards))
        .spacing(8)
        .width(Length::Fill)
        .padding(Padding::new(16.0));
    // Held to its foot: one more message over the others moves none.
    let body = column![
        crate::thread::panel_head(ctx, head),
        crate::widgets::scroll_view(list)
            .id(Id::new(LIST))
            .anchor_bottom()
            .width(Length::Fill)
            .height(Length::Fill),
    ];
    Some(crate::thread::panel(ctx, body.into()))
}

fn sent(event: Event) -> Message {
    Message::InspectTools(crate::inspect_tools::Event::Chain(event))
}
