//! The conversation column: what takes the timeline's place (the friends
//! screens, browsing, the forum, a call) and what stands beside it
//! (search, the thread, the member list, the profile panel).

use iced::{
    Element, Length,
    widget::{column, row},
};

use crate::{
    app::{App, Message},
    controls::bar,
};

/// The navigation's width beside the conversation: the rail and the
/// sidebar, as wide as its edge was dragged.
pub fn navigation(layout: &crate::layout::Layout) -> f32 {
    if hides_channels(layout) {
        return 0.0;
    }
    crate::rail::shown(layout) + crate::sidebar::width(layout)
}

/// A chat window and Reading mode show the conversation without the server
/// list, the channel list and the account card.
pub fn hides_channels(layout: &crate::layout::Layout) -> bool {
    layout.conversation_alone || layout.reading.on
}

/// Whether the account card has no place in the window.
pub fn hides_card(layout: &crate::layout::Layout) -> bool {
    // The Terminal theme's status line, under the chat, says who's here.
    crate::terminal::active() || hides_channels(layout)
}

/// The least the chat keeps beside a panel, and the least a search's
/// results, a thread or a profile read in.
pub const CHAT_LEAST: f32 = 200.0;
const SIDE_LEAST: f32 = 320.0;

/// The conversation column's width in a window `window` wide: what the
/// navigation leaves, at either side.
pub fn column_width(window: f32, layout: &crate::layout::Layout) -> f32 {
    window - crate::free_layout::left_width(layout) - crate::free_layout::right_width(layout)
}

/// The column is too narrow for the chat and a panel side by side (a small
/// window, or a large zoom): the search's results and a thread take the
/// chat's place while they're open, and the profile opens on its own. The
/// Terminal theme's boxes stay side by side.
pub fn side_alone(window: f32, layout: &crate::layout::Layout) -> bool {
    !crate::terminal::active() && narrow(window, layout)
}

/// The column has no room for two side by side, whatever the theme does.
pub fn narrow(window: f32, layout: &crate::layout::Layout) -> bool {
    column_width(window, layout) < SIDE_LEAST + CHAT_LEAST
}

/// The conversation column: the header, the timeline and the composer,
/// with a server's member list beside them; or a voice channel's call.
pub fn conversation(app: &App) -> Element<'_, Message> {
    // Over the whole screen, the call and its chat are a layer of their own.
    if crate::call::stage::theatre_shown(app) {
        return iced::widget::Space::new()
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }
    if crate::call::stage::voice_selected(app) {
        return crate::call::stage::call_view(app);
    }
    let outline = app.theme.outline_chat;
    let line = bar(outline, Length::Fill, 1);
    if let Some(screen) = crate::friends::dm_screen(app) {
        let page = match screen {
            backcord_core::application::DmScreen::Friends => {
                crate::friends::friends_screen(app.ctx())
            }
            backcord_core::application::DmScreen::Requests => {
                crate::friends::requests::requests_screen(app.ctx())
            }
            // The shop takes the whole column, without the header.
            backcord_core::application::DmScreen::Shop => return crate::shop::screen(app.ctx()),
            backcord_core::application::DmScreen::Apps => {
                return crate::app_directory::screen(app.ctx());
            }
            backcord_core::application::DmScreen::Events => {
                return crate::all_events::screen(app.ctx());
            }
        };
        return column![
            crate::friends::friends_header(app.ctx(), screen),
            line,
            page
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    }
    if let Some(screen) =
        crate::browse_channels::view(app.ctx()).or_else(|| crate::boosts_page::view(app.ctx()))
    {
        return screen;
    }
    // Password Protect: a locked place shows its lock in place of its
    // messages; and an age or spoiler gate shows alone, without the post's
    // buttons over it.
    let lock = crate::look_more::lock_view(app);
    let gate = match lock {
        Some(_) => None,
        None => crate::age_gate::view(app.ctx()),
    };
    let asks = lock.is_some() || gate.is_some();
    let post_bar = (!asks)
        .then(|| crate::forum::post_bar_view(app.ctx()))
        .flatten();
    let mut chat = column(post_bar)
        .extend(crate::banners::view(app.ctx()))
        .width(Length::Fill)
        .height(Length::Fill);
    // A DM's call shows above its messages.
    if let Some(call) = crate::call::dm::dm_call_view(app) {
        chat = chat.push(call);
    }
    let mut composer = None;
    let chat = if let Some(lock) = lock {
        chat.push(lock)
    } else if let Some(gate) = gate {
        chat.push(gate)
    } else if let Some(forum) = crate::forum::view(app.ctx()) {
        chat.push(forum)
    } else {
        // Pin for Me: only here, so a locked chat's pins stay out of sight.
        if let Some(pins) = crate::bookmark_shelf::pins_view(app.ctx()) {
            chat = chat.push(pins);
        }
        let chat = chat.push(crate::timeline::view::timeline(app.ctx()));
        // Terminal: the composer in a box of its own, under the others.
        if crate::terminal::on(&app.theme) {
            composer = Some(crate::composer::view(app.ctx()));
            chat
        } else {
            chat.push(crate::composer::view(app.ctx()))
        }
    };
    // The panel beside the chat, frosted over the background as the lists,
    // and what the Terminal theme's box round it says.
    let (side, side_title) = if crate::web_extras::beside(app)
        && let Some(page) = crate::web_extras::beside_view(app.ctx())
    {
        (Some(page), "Page Preview")
    } else if let Some(chain) = crate::reply_chain::view(&app.inspect_tools.chain, app.ctx()) {
        (Some(chain), "Reply Chain")
    } else if crate::search::beside(app)
        && let Some(search) = crate::search::view(&app.searching, app.ctx())
    {
        (Some(search), "Search results")
    } else if !crate::age_gate::up(app.ctx())
        && let Some(aside) = crate::thread::aside_view(app.ctx())
    {
        let split = app.client.state().split_shown();
        (Some(aside), if split { "Chat" } else { "Thread" })
    } else if crate::header::members_shown(app) {
        (
            Some(crate::members::view(&app.roster, app.ctx())),
            "Members",
        )
    } else if crate::profile::panel_shown(app) {
        (crate::profile::profile_panel_view(app.ctx()), "Profile")
    } else {
        (None, "")
    };
    // Dim Around the Chat: a thread or another chat beside is read too.
    let read = matches!(side_title, "Thread" | "Chat");
    let side = side.map(|side| {
        if read {
            side
        } else {
            crate::view_extras::beside_chat(app, side)
        }
    });
    if crate::terminal::on(&app.theme) {
        return crate::terminal::conversation(
            app.ctx(),
            chat.into(),
            side.map(|side| (side, side_title, side_width(app))),
            composer,
        );
    }
    // In a narrow column the results, the thread or the members lie over the
    // whole chat, which keeps its state under them.
    let alone = side_alone(app.window.width, &app.layout)
        && (crate::web_extras::beside(app)
            || crate::reply_chain::beside(app)
            || crate::search::beside(app)
            || crate::thread::aside_shown(app)
            || crate::header::members_shown(app));
    let covered = alone && side.is_some();
    let mut body = row![backcord_iced_kit::widgets::hide::Hide::new(chat, covered)];
    let mut over = None;
    if let Some(side) = side {
        // It slides in as one opens; another in its place is there at once.
        // Closed, it slides back out over the chat, already as wide.
        let side = crate::widgets::come::appear(side, crate::widgets::come::How::Slide(24.0));
        let side = crate::backdrop::panel_frost(app, side);
        let slides = crate::widgets::ghost::Leave::Slide(24.0);
        let side = crate::widgets::ghost::leaves(side, "side", 0, 0, slides);
        if covered {
            over = Some(iced::widget::opaque(side));
        } else {
            body = body.push(side);
        }
    }
    column![
        crate::header::view(app.ctx()),
        line,
        iced::widget::stack![body.width(Length::Fill).height(Length::Fill)]
            .extend(over)
            .width(Length::Fill)
            .height(Length::Fill)
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// The conversation column's left edge: the navigation's right.
pub fn chat_left(app: &App) -> f32 {
    // A voice channel's chat is beside its call, at the window's right.
    if crate::call::stage::voice_chat_shown(app) || crate::call::stage::theatre_chat(app) {
        return app.window.width
            - crate::free_layout::right_width(&app.layout)
            - crate::call::stage::voice_chat_width(app);
    }
    crate::free_layout::left_width(&app.layout)
}

/// The conversation column's right edge: the member list's left.
pub fn chat_right(app: &App) -> f32 {
    let beside =
        if crate::call::stage::voice_selected(app) || crate::call::stage::theatre_shown(app) {
            0.0
        } else {
            side_width(app)
        };
    // The Terminal theme boxes the panel beside, its box's edges wider.
    let framed = if beside > 0.0 && crate::terminal::on(&app.theme) {
        crate::terminal::SIDE_FRAME
    } else {
        0.0
    };
    app.window.width - crate::free_layout::right_width(&app.layout) - beside - framed
}

/// How wide the panel beside the conversation is: a web page, search's
/// results, a thread or form, the members or the profile; 0 with none, and with one
/// that lies over the whole chat ([`side_alone`]), whose own width stays.
pub fn side_width(app: &App) -> f32 {
    let alone = side_alone(app.window.width, &app.layout);
    // A page or a reply chain beside is as wide as a thread, whatever it
    // lies over.
    let page = crate::web_extras::beside(app) || crate::reply_chain::beside(app);
    if crate::search::beside(app) && !page {
        if alone {
            0.0
        } else {
            crate::search::width(app.window.width, &app.layout)
        }
    } else if crate::thread::aside_shown(app) || page {
        if alone {
            0.0
        } else {
            crate::thread::aside_width(app)
        }
    } else if crate::header::members_shown(app) {
        if alone {
            0.0
        } else {
            crate::members::fitted(app.window.width, &app.layout)
        }
    } else if crate::profile::panel_shown(app) {
        crate::profile::PANEL_WIDTH
    } else {
        0.0
    }
}
