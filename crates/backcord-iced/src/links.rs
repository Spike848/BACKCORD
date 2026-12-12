//! Where a link goes, wherever in the window it was clicked: a person's
//! card, a message jumped to, the pins, a Discord link opened in place,
//! or the browser.

use std::sync::Arc;

use backcord_core::application::Action;
use iced::{Task, widget::operation};

use crate::app::{App, Message, Messages};

/// What a link in the timeline's text leads to.
pub const AUTHOR_LINK: &str = "backcord:author/";
pub const JUMP_LINK: &str = "backcord:jump/";
pub const PINS_LINK: &str = "backcord:pins";
/// What follows it is copied: Rich Magnet Links' Copy.
pub const COPY_LINK: &str = "backcord:copy/";

/// A link in the timeline's text was clicked: a spoiler shows, a
/// mention or author opens their card, a jump goes to its message, a
/// web address opens in the browser (a masked one once asked).
pub fn follow_link(app: &mut App, link: &str, at: iced::Point) -> Task<Message> {
    if let Some((item, index)) = backcord_core::spoiler::target(link) {
        app.timeline
            .revealed
            .insert(crate::timeline::spoiler_key(item, index));
        let found = |messages: &Messages| messages.iter().position(|message| message.item == item);
        if let Some(row) = found(&app.timeline.messages)
            && let Some(body) = crate::timeline::body_for(app, row)
        {
            app.timeline.looks[row].body = Arc::new(body);
        } else if let Some(index) = app.aside.as_ref().and_then(|aside| found(&aside.messages))
            && let Some(body) = crate::timeline::body_for(app, crate::timeline::ASIDE + index)
            && let Some(aside) = app.aside.as_mut()
        {
            aside.looks[index].body = Arc::new(body);
        }
        return Task::none();
    }
    // Game Mentions: a game's chip opens its profile.
    if let Some(game) = link.strip_prefix(crate::mq3_games::LINK) {
        return crate::mq3_games::open_profile(app, game);
    }
    // Twitch Emotes: an emote's link only names it under the pointer.
    if backcord_core::emojiplus_emotes::is_link(link) {
        return Task::none();
    }
    // An emoji opens its card under it.
    if let Some(target) = backcord_core::emoji::card::target(link) {
        return app.show_expression(crate::info_cards::Expression::Emoji(target));
    }
    if let Some(item) = link.strip_prefix(JUMP_LINK) {
        app.client.dispatch(Action::Jump(item.to_owned()));
        return app.sync();
    }
    if let Some(copied) = link.strip_prefix(COPY_LINK) {
        app.client.dispatch(Action::Notice(
            backcord_iced_kit::i18n::tr("Copied.").to_owned(),
        ));
        return Task::batch([iced::clipboard::write(copied.to_owned()), app.sync()]);
    }
    if link == PINS_LINK {
        app.client.dispatch(Action::ShowPins(true));
        return app.sync();
    }
    let user = link
        .strip_prefix(AUTHOR_LINK)
        .map(str::to_owned)
        .or_else(|| match backcord_core::mention::target(link)? {
            backcord_core::mention::Target::User(user) => Some(user),
            _ => None,
        });
    if let Some(user) = user {
        return app.open_card(user, iced::Point::new(at.x + 8.0, at.y));
    }
    if let Some(backcord_core::mention::Target::Role(role)) = backcord_core::mention::target(link) {
        return app.show_role(role, at);
    }
    // An app's command is written in the composer, as Discord's client does.
    match backcord_core::mention::target(link) {
        Some(backcord_core::mention::Target::Command(name)) => {
            return crate::timeline::update(app, crate::timeline::Event::UseCommand(name));
        }
        // A timestamp only shows its full date, under the pointer.
        Some(backcord_core::mention::Target::Time { .. }) => return Task::none(),
        _ => {}
    }
    if let Some(backcord_core::mention::Target::Channel(room)) =
        backcord_core::mention::target(link)
    {
        // Its server or thread opens, and a voice channel isn't joined.
        app.client.dispatch(Action::Open(room));
        return app.sync();
    }
    // Discord's own links open their place here, when this client can show
    // it, and in the browser otherwise: an invite shows its server first
    // and joins only when asked.
    if let Some(action) = discord_link(app, link, at) {
        return match action {
            Ok(action) => {
                app.client.dispatch(action);
                app.sync()
            }
            Err(task) => task,
        };
    }
    // A masked link, whose words aren't where it goes, asks first.
    // One to a site trusted from that question opens at once.
    if let Some(target) = backcord_core::links::masked(link) {
        let host = backcord_core::links::host(target).to_ascii_lowercase();
        if app.layout.trusted_domains.contains(&host) && backcord_core::links::openable(target) {
            crate::browser::open(target);
            return Task::none();
        }
        app.leaving = Some(target.to_owned());
        app.trust_leaving = false;
        return operation::focus(crate::app::NOBODY);
    }
    // Anything else goes to the browser, which refuses, with a notice,
    // what Hardening's Block unsafe links keeps out.
    crate::browser::open(link);
    Task::none()
}

/// What one of Discord's own links does here: an action for the core,
/// or a profile's card at the words clicked; none for a link the core
/// can't open now, which opens in the browser.
pub(crate) fn discord_link(
    app: &mut App,
    link: &str,
    at: iced::Point,
) -> Option<Result<Action, Task<Message>>> {
    use backcord_core::discord::{self, DiscordRoute};
    let route = discord::discord_route(backcord_core::links::masked(link).unwrap_or(link))
        .filter(|route| app.client.state().opens_discord_route(route))?;
    Some(Ok(match route {
        DiscordRoute::Invite { code } => Action::OpenInviteLink(code),
        DiscordRoute::DirectMessages => {
            Action::Navigate(backcord_core::application::Navigation::DirectMessages)
        }
        DiscordRoute::Server { guild } => Action::Navigate(
            backcord_core::application::Navigation::Server(discord::server_id(&guild)),
        ),
        DiscordRoute::Channel { guild, channel } => {
            Action::Open(discord::room_id(&guild, &channel))
        }
        DiscordRoute::Message {
            guild,
            channel,
            message,
        } => Action::JumpInRoom {
            room: discord::room_id(&guild, &channel),
            item: format!("d:{message}"),
        },
        DiscordRoute::User { user } => {
            return Some(Err(app.open_card(user, iced::Point::new(at.x + 8.0, at.y))));
        }
        DiscordRoute::Authorize { query } => Action::OpenOAuthLink(query),
        DiscordRoute::Gift { code } => Action::OpenGiftLink(code),
        DiscordRoute::Template { code } => Action::OpenTemplateLink(code),
        DiscordRoute::Event { guild, event } => Action::OpenEventLink { guild, event },
    }))
}
