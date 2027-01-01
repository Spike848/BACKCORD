//! Where a link goes, wherever in the window it was clicked: a person's
//! card, a message jumped to, the pins, a Discord link opened in place,
//! or the browser.

use std::sync::Arc;

use backcord_core::{application::Action, chat::LinkUse};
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
/// web address opens in the browser (a masked one, one with a login in it, or
/// one whose site looks like another, once asked).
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
    if let Some(game) = link.strip_prefix(crate::game_mentions::LINK) {
        return crate::game_mentions::open_profile(app, game);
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
        // One of the thread beside alone shows there.
        if !app
            .timeline
            .messages
            .iter()
            .any(|message| message.item == item)
            && let Some(task) = crate::thread::jump_beside(app, item)
        {
            return task;
        }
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
        if crate::header_popovers::pins_open(app.client.state()) {
            return Task::none();
        }
        let opened =
            crate::header_popovers::popover_event(app, crate::header_popovers::Event::Pins);
        return Task::batch([opened, app.sync()]);
    }
    if let Some(user) = link.strip_prefix(AUTHOR_LINK) {
        return app.open_card(user.to_owned(), iced::Point::new(at.x + 8.0, at.y));
    }
    match backcord_core::mention::target(link) {
        Some(backcord_core::mention::Target::User(user)) => {
            return app.open_card(user, iced::Point::new(at.x + 8.0, at.y));
        }
        Some(backcord_core::mention::Target::Role(role)) => return app.show_role(role, at),
        // An app's command is written in the composer, as Discord's client does.
        Some(backcord_core::mention::Target::Command(command)) => {
            // `name:id`, of which the composer takes the name.
            let name = command.rsplit_once(':').map_or(&*command, |(name, _)| name);
            let used = crate::timeline::Event::UseCommand(name.to_owned());
            return crate::timeline::update(app, used);
        }
        // One of the server's own pages opens, for the server on screen.
        Some(backcord_core::mention::Target::Tag(tag)) => {
            let backcord_core::application::Navigation::Server(server) =
                app.client.state().navigation.clone()
            else {
                return Task::none();
            };
            let action = match backcord_core::mention::page(&tag) {
                Some("customize") => Action::OpenMembership(server),
                Some("browse") => Action::BrowseChannels,
                Some("guide") => Action::OpenServerGuide(server),
                _ => return Task::none(),
            };
            app.client.dispatch(action);
            return app.sync();
        }
        // A timestamp only shows its full date, under the pointer.
        Some(backcord_core::mention::Target::Time { .. }) => return Task::none(),
        // Its server or thread opens, and a voice channel isn't joined.
        Some(backcord_core::mention::Target::Channel(room)) => {
            app.client.dispatch(Action::Open(room));
            return app.sync();
        }
        _ => {}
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
    // So does any whose site's letters could pass for another's, or with a
    // login before its site. One to a site trusted from that question opens
    // at once.
    use backcord_core::{hardening, links};
    let target = links::masked(link);
    if target.is_none() && link.starts_with(links::LEAVE) {
        // Marked by a stranger's words, and nothing that opens.
        crate::browser::refuse(
            backcord_iced_kit::i18n::tr("BACKCORD only opens web, mail and Discord links.")
                .to_owned(),
        );
        return Task::none();
    }
    let asks = target.or_else(|| {
        let odd = links::has_login(link) || (links::openable(link) && links::lookalike(link));
        odd.then_some(link)
    });
    if let Some(target) = asks {
        // What is refused anyway says why at once, with no question.
        let refused = hardening::link_refusal(target, hardening::block_unsafe_links()).is_some();
        let trusted = links::web(target)
            && app
                .layout
                .trusted_domains
                .contains(&links::ascii_host(target));
        if refused || trusted {
            return use_link(app, target, LinkUse::Open);
        }
        app.leaving = Some(target.to_owned());
        app.trust_leaving = false;
        return operation::focus(crate::app::NOBODY);
    }
    // Anything else goes to the browser, which refuses, with a notice,
    // what Hardening's Block unsafe links keeps out.
    use_link(app, link, LinkUse::Open)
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
        DiscordRoute::Quest { quest } => {
            Action::Quests(backcord_core::application::QuestInput::Show(quest))
        }
    }))
}

/// Opens `link`, copies it or searches its picture; an attachment whose
/// link ran out by a new one Discord signs for it, a moment later.
pub fn use_link(app: &mut App, link: &str, to: LinkUse) -> Task<Message> {
    if !app.client.state().preview && backcord_core::discord::attachment_ran_out(link) {
        app.client
            .dispatch(Action::AttachmentLink(link.to_owned(), to));
        return Task::none();
    }
    apply_link(link, to)
}

/// [`use_link`] with a link that's good.
pub fn apply_link(link: &str, to: LinkUse) -> Task<Message> {
    match to {
        LinkUse::Open => crate::browser::open(link),
        LinkUse::Copy => return iced::clipboard::write(link.to_owned()),
        LinkUse::Search(engine) => {
            if let Some(page) = crate::image_viewer::image_search(engine, link) {
                crate::browser::open(&page);
            }
        }
    }
    Task::none()
}
