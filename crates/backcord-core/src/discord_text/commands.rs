//! Commands for Discord, the work they started that finished, and live
//! events, carried out on the channels.

use super::{
    render::{chat_member, mention_groups, notification, publish, send_topic, sent_id},
    *,
};
use crate::chat::ForwardFailure;
use backcord_discord::server_settings::GuildSettings as DiscordSettings;

/// Why a Discord command fails for a room that isn't Discord's.
pub(super) const NOT_DISCORD: &str = "That isn't a Discord room.";

/// Why a message on its way isn't cancelled.
const STILL_SENDING: &str = "That message is still sending, so it can't be cancelled.";

/// How long opening, copying or searching an attachment waits for its new link.
const LINK_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Carries out a command [`Command::route`] sends to Discord. Opening any
/// room closes the open Discord channel. Without Discord, the error says
/// why, and Discord commands fail with it.
pub fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    channels: &mut Channels,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    if matches!(command, Command::Open(_) | Command::CloseRoom) {
        channels.close();
    }
    if let Command::Aside(room) = command {
        aside(room, discord, channels, done, events);
        return;
    }
    if let Command::SaveDraft { room, body } = command {
        if Network::of(&room) == Network::Discord {
            channels.drafts.save(room, body);
        }
        return;
    }
    if let Command::Discord(DiscordCommand::KeepUnfinished { room, what }) = command {
        channels.drafts.save_beside(room, *what);
        return;
    }
    if let Command::Discord(DiscordCommand::Drafts) = command {
        channels.drafts.load_all(events);
        return;
    }
    if let Command::Discord(DiscordCommand::DraftAgain { room }) = command {
        channels.drafts.load(&room, events);
        return;
    }
    if let Command::SendPoll { room, poll } = command {
        send_poll(discord, room, poll, events);
        return;
    }
    if let Command::Discord(DiscordCommand::DismissEphemeral { room, item }) = &command {
        if let (Ok(discord), Some(channel)) = (discord, channels.shown_mut(room))
            && channel.dismiss(item)
        {
            publish(channel, discord, done, events);
        }
        return;
    }
    if let Command::Discord(DiscordCommand::SecretChat {
        room,
        password,
        send,
    }) = &command
    {
        if let Some((_, channel)) = discord::parse_room(room) {
            let chat = password
                .clone()
                .map(|password| backcord_discord::secret::Chat {
                    password,
                    send: *send,
                });
            backcord_discord::secret::set(channel, chat);
            // The key is made now, off the window's thread, not as the
            // first message goes.
            let _ = backcord_discord::secret::key(channel);
        }
        if let (Ok(discord), Some(channel)) = (discord, channels.shown_mut(room)) {
            publish(channel, discord, done, events);
        }
        return;
    }
    if let Command::Discord(DiscordCommand::SearchKept {
        place,
        query,
        sort,
        rooms,
        previews,
    }) = command
    {
        if let Ok(discord) = discord {
            let asked = (place, query, sort);
            super::kept_search::search(discord, channels, asked, &rooms, previews, events);
        }
        return;
    }
    if let Command::Discord(DiscordCommand::RenderAgain) = command {
        if let Ok(discord) = discord {
            for channel in channels.open.iter_mut().chain(channels.aside.iter_mut()) {
                if channel.names_changed(discord) {
                    publish(channel, discord, done, events);
                }
            }
        }
        return;
    }
    if let Command::Discord(DiscordCommand::DismissDeleted { room }) = &command {
        if let (Ok(discord), Some(channel)) = (discord, channels.shown_mut(room))
            && channel.dismiss_deleted()
        {
            publish(channel, discord, done, events);
        }
        return;
    }
    if let Command::Discord(DiscordCommand::AttachmentLink(url, to)) = &command {
        let (url, to, events) = (url.clone(), *to, events.clone());
        let Ok(discord) = discord.cloned() else {
            let _ = events.send(Event::AttachmentLink(url, to));
            return;
        };
        tokio::spawn(async move {
            // A click answers soon, whatever Discord does.
            let new = tokio::time::timeout(LINK_WAIT, super::link::fresh(&discord, &url)).await;
            let url = new.ok().flatten().unwrap_or(url);
            let _ = events.send(Event::AttachmentLink(url, to));
        });
        return;
    }
    if let Command::MarkRead { room, sync } = &command {
        if let (Ok(discord), Some((guild, channel))) = (discord, discord::parse_room(room)) {
            discord.mark_read(guild, channel, *sync);
        }
        return;
    }
    if let Command::Discord(DiscordCommand::MarkUnread {
        room,
        last,
        mentions,
        sync,
    }) = &command
    {
        if let (Ok(discord), Some((_, channel))) = (discord, discord::parse_room(room)) {
            discord.mark_unread(channel, *last, *mentions, *sync);
        }
        return;
    }
    if let Command::Typing { room, typing } = &command
        && Network::of(room) == Network::Discord
    {
        let now = Instant::now();
        let again = channels
            .typed
            .as_ref()
            .is_none_or(|(typed, at)| typed != room || now.duration_since(*at) >= TYPING_AGAIN);
        if !typing {
            channels.typed = None;
        } else if again
            && let (Ok(discord), Some((_, channel))) = (discord, discord::parse_room(room))
        {
            channels.typed = Some((room.clone(), now));
            let (discord, channel) = (discord.clone(), channel.to_owned());
            tokio::spawn(async move {
                if let Err(error) = discord.typing(&channel).await {
                    tracing::debug!(%error, "could not say this account is typing");
                }
            });
        }
        return;
    }
    let Some(command) = account::command(
        command,
        discord,
        &channels.searches,
        &channels.previews,
        events,
    ) else {
        return;
    };
    let Some(command) = own_profile::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::explore::command(command, events) else {
        return;
    };
    let Some(command) = super::membership::command(command, discord, events) else {
        return;
    };
    let Some(command) = gifs::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::server_settings::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::roles::command(command, discord, &channels.searches, events) else {
        return;
    };
    let Some(command) = super::overwrites::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::audit_log::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::server_backup::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::room_template::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::automod::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::people::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::delete_all::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::wipe_dms::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::wipe_servers::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::paced::command(command, discord, done, events) else {
        return;
    };
    let Some(command) = super::export::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::expressions::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::stickers::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::interactions::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::ownership::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::data_privacy::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::reporting::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::security::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::quests::refused(command, discord, events) else {
        return;
    };
    let Some(command) = super::inventory::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::billing::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::shop::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::app_directory::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::app_purchase::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::linked::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::family::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::stage::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::bookmarks::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::for_you::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::reaction_notices::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::hypesquad::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::game_mentions::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::channel_extras::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::developer_tools::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::events::command(command, discord, events) else {
        return;
    };
    let Some(command) = super::app_commands::command(command, discord, events) else {
        return;
    };
    if let Some(refused) = in_the_clear(&command) {
        let _ = events.send(refused);
        return;
    }
    let room = match &command {
        Command::Open(room)
        | Command::Send { room, .. }
        | Command::Edit { room, .. }
        | Command::React { room, .. }
        | Command::SuperReact { room, .. }
        | Command::Reactors { room, .. }
        | Command::Vote { room, .. }
        | Command::EndPoll { room, .. }
        | Command::UsedOptions { room, .. }
        | Command::Voters { room, .. }
        | Command::RemoveReactor { room, .. }
        | Command::RemoveReactions { room, .. }
        | Command::SuppressEmbeds { room, .. }
        | Command::Delete { room, .. }
        | Command::Pin { room, .. }
        | Command::Retry { room, .. }
        | Command::Cancel { room, .. }
        | Command::SaveAttachment { room, .. }
        | Command::CopyAttachment { room, .. }
        | Command::PreviewFile { room, .. }
        | Command::ViewImage { room, .. }
        | Command::VisibleMessages { room, .. }
        | Command::Earlier(room)
        | Command::Later(room)
        | Command::Around { room, .. }
        | Command::Present(room) => room.clone(),
        Command::Forward {
            room,
            items,
            target,
            note,
            silent,
        } => {
            forward(discord, room, items, target, note, *silent, events);
            return;
        }
        _ => return,
    };
    // Opening another network's room only closes the channel here.
    if Network::of(&room) != Network::Discord {
        return;
    }
    let discord = match discord {
        Ok(discord) => discord,
        Err(why) => {
            let _ = events.send(Event::RoomError {
                room: room.clone(),
                message: why.into(),
            });
            if let Command::Pin {
                item,
                pinned: false,
                ..
            } = &command
            {
                let _ = events.send(Event::UnpinRefused {
                    room: room.clone(),
                    item: item.clone(),
                });
            }
            // History asked for says it failed, so nothing waits on it.
            if let Some(direction) = direction(&command) {
                let _ = events.send(Event::HistoryLoaded {
                    room,
                    direction,
                    history: History::Failed,
                });
            }
            return;
        }
    };
    if let Command::Open(_) = command {
        channels.drafts.load(&room, events);
        let _ = events.send(Event::MentionGroups {
            room: room.clone(),
            groups: mention_groups(discord, &room),
        });
        // The member list follows as Live::Members, unless Discord sends none.
        let (late, waiting) = (room.clone(), done.clone());
        tokio::spawn(async move {
            tokio::time::sleep(MEMBERS_WAIT).await;
            let _ = waiting.send(Done::MembersLate { room: late });
        });
        // Shown at once as it was kept. Its latest page loads again only
        // when it may have missed live events since it closed.
        if let Some(mut channel) = channels.reopen(&room) {
            discord.view(&channel.guild, Some(&channel.channel));
            if !channel.synced {
                channel.refresh(discord, done);
            }
            if channel.latest_due(discord) {
                let _ = events.send(Event::HistoryLoaded {
                    room: room.clone(),
                    direction: Direction::Kept,
                    history: channel.history(),
                });
            }
            if channel.loaded {
                publish(&mut channel, discord, done, events);
            }
            if channel.synced {
                let _ = events.send(Event::HistoryLoaded {
                    room: room.clone(),
                    direction: Direction::Latest,
                    history: channel.history(),
                });
            }
            send_topic(&mut channel, discord, events, true);
            channels.open = Some(channel);
            return;
        }
        let (previews, sends) = (channels.previews.clone(), channels.waiting.sends());
        match OpenChannel::open(discord, &room, false, done, previews, sends) {
            // The member list follows as Live::Members.
            Some(mut channel) => {
                // Shown at once as it was kept on disk, while the latest page loads.
                if channel.loaded {
                    publish(&mut channel, discord, done, events);
                }
                send_topic(&mut channel, discord, events, true);
                channels.open = Some(channel);
            }
            None => {
                let _ = events.send(Event::RoomError {
                    room: room.clone(),
                    message: "Could not open this Discord channel.".into(),
                });
                let _ = events.send(Event::HistoryLoaded {
                    room,
                    direction: Direction::Latest,
                    history: History::Failed,
                });
            }
        }
        return;
    }
    // Discord ends the typing a message follows.
    if matches!(command, Command::Send { .. }) {
        channels.typed = None;
    }
    // What's sent in a channel not on screen, as a reply from a notification
    // is, goes as in one that is, behind what was written there before.
    let command = match command {
        command if channels.is_open(&room) => command,
        Command::Send {
            room,
            body,
            reply,
            options,
            files,
        } => {
            // A reply goes to a message Discord has.
            let reply = reply.filter(|item| sent_id(item).is_some());
            let result = match channels.sending_in(discord, &room) {
                Some(channel) => channel.send(discord, done, body.clone(), reply, options, files),
                None => Err(NOT_DISCORD),
            };
            let _ = events.send(Event::SendResult { room, body, result });
            return;
        }
        Command::Retry { item, .. } => {
            if let Some(channel) = channels.get_mut(&room) {
                channel.retry(discord, done, &item);
            }
            return;
        }
        Command::Cancel { room, item } => {
            if let Some(channel) = channels.get_mut(&room)
                && !channel.cancel(&item)
            {
                let _ = events.send(Event::RoomError {
                    room,
                    message: STILL_SENDING.into(),
                });
            }
            return;
        }
        command => command,
    };
    let Some(channel) = channels.shown_mut(&room) else {
        let again = "Open this conversation again, then retry.";
        let _ = match command {
            Command::Edit { room, item, .. } => events.send(Event::EditResult {
                room,
                item,
                result: Err(again.into()),
            }),
            Command::Pin {
                room,
                item,
                pinned: false,
            } => events.send(Event::UnpinRefused { room, item }),
            command => match direction(&command) {
                Some(direction) => events.send(Event::HistoryLoaded {
                    room,
                    direction,
                    history: History::Failed,
                }),
                None => Ok(()),
            },
        };
        return;
    };
    match command {
        Command::VisibleMessages { items, at_end, .. } => {
            let moved = channel.visible(items);
            if (at_end && channel.let_go_above_view()) || moved {
                publish(channel, discord, done, events);
            }
        }
        Command::Send {
            room,
            body,
            reply,
            options,
            files,
        } => {
            let result = channel.send(discord, done, body.clone(), reply, options, files);
            publish(channel, discord, done, events);
            let _ = events.send(Event::SendResult { room, body, result });
        }
        Command::Edit {
            room,
            item,
            body,
            removed,
            added,
        } => {
            if let Err(error) = channel.edit(discord, done, item.clone(), body, &removed, added) {
                let _ = events.send(Event::EditResult {
                    room,
                    item,
                    result: Err(error.into()),
                });
            }
        }
        Command::React { item, key, .. } => channel.react(discord, done, &item, &key, false),
        Command::SuperReact { item, key, .. } => channel.react(discord, done, &item, &key, true),
        Command::Reactors {
            item,
            key,
            after,
            limit,
            ..
        } => channel.reactors(discord, events, item, key, after, limit),
        Command::Vote { item, answers, .. } => channel.vote(discord, done, &item, answers),
        Command::EndPoll { item, .. } => channel.end_poll(discord, done, &item),
        Command::UsedOptions { item, .. } => channel.used_options(discord, events, item),
        Command::Voters {
            item,
            answer,
            after,
            limit,
            ..
        } => channel.voters(discord, events, item, answer, after, limit),
        Command::RemoveReactor {
            item, key, user, ..
        } => channel.remove_reactor(discord, done, &item, &key, user),
        Command::RemoveReactions { item, key, .. } => {
            channel.remove_reactions(discord, done, &item, key.as_deref());
        }
        Command::SuppressEmbeds { item, .. } => channel.suppress_embeds(discord, done, &item),
        Command::Delete { item, scrub, .. } => channel.delete(discord, done, &item, scrub),
        Command::Pin { item, pinned, .. } => channel.pin(discord, done, &item, pinned),
        Command::Retry { item, .. } => {
            channel.retry(discord, done, &item);
            publish(channel, discord, done, events);
        }
        Command::Cancel { room, item } => {
            if channel.cancel(&item) {
                publish(channel, discord, done, events);
            } else {
                let _ = events.send(Event::RoomError {
                    room,
                    message: STILL_SENDING.into(),
                });
            }
        }
        Command::SaveAttachment {
            item, index, path, ..
        } => channel.save(discord, done, &item, index, path),
        Command::CopyAttachment { item, index, .. } => channel.copy(discord, done, &item, index),
        Command::PreviewFile { item, index, .. } => {
            channel.preview_file(discord, done, item, index);
        }
        Command::ViewImage {
            item, index, ahead, ..
        } => channel.view_image(discord, done, (item, index), ahead),
        Command::Earlier(room) if !channel.earlier(discord, done) => {
            let _ = events.send(Event::HistoryLoaded {
                room,
                direction: Direction::Earlier,
                history: channel.history(),
            });
        }
        // No window shows, or it reached the newest messages kept, which
        // show with it now.
        Command::Later(room) if !channel.later(discord, done) => {
            publish(channel, discord, done, events);
            let _ = events.send(Event::HistoryLoaded {
                room,
                direction: Direction::Later,
                history: channel.history(),
            });
        }
        Command::Around { room, item } => match discord::item_order(&item) {
            Some(order) => {
                if !channel.around(discord, done, order) {
                    let _ = events.send(Event::HistoryLoaded {
                        room,
                        direction: if channel.latest_due(discord) {
                            Direction::Kept
                        } else {
                            Direction::Around
                        },
                        history: channel.history(),
                    });
                    publish(channel, discord, done, events);
                }
            }
            None => {
                let _ = events.send(Event::RoomError {
                    room: room.clone(),
                    message: "BACKCORD couldn't find that message.".into(),
                });
                let _ = events.send(Event::HistoryLoaded {
                    room,
                    direction: Direction::Around,
                    history: History::Failed,
                });
                publish(channel, discord, done, events);
            }
        },
        Command::Present(_) => {
            channel.present();
            if channel.loaded {
                publish(channel, discord, done, events);
            }
        }
        _ => {}
    }
}

/// Shows a thread beside the open channel, in place of any shown before,
/// or with none, stops.
fn aside(
    room: Option<String>,
    discord: Result<&Discord, &str>,
    channels: &mut Channels,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    if let Some(shown) = channels.aside.as_mut()
        && room.as_ref() == Some(&shown.room)
    {
        // Asked for again, its messages not having come.
        if let Ok(discord) = discord
            && !shown.loaded
        {
            shown.refresh(discord, done);
        }
        return;
    }
    if let (Some(shown), Ok(discord)) = (channels.aside.as_ref(), discord) {
        discord.beside(&shown.guild, None);
    }
    channels.close_aside();
    let Some(room) = room else {
        return;
    };
    // One that can't show says so, and offers to try again.
    let refused = |room: String, why: &str| {
        let _ = events.send(Event::RoomError {
            room: room.clone(),
            message: why.into(),
        });
        let _ = events.send(Event::HistoryLoaded {
            room,
            direction: Direction::Latest,
            history: History::Failed,
        });
    };
    let discord = match discord {
        Ok(discord) => discord,
        Err(why) => return refused(room, why),
    };
    channels.drafts.load(&room, events);
    // Shown at once as it was kept, while the latest page loads, unless
    // it kept up with live events since it closed.
    let channel = match channels.reopen(&room) {
        Some(mut channel) => {
            discord.beside(&channel.guild, Some(&channel.channel));
            if !channel.synced {
                channel.refresh(discord, done);
            }
            Some(channel)
        }
        None => {
            let (previews, sends) = (channels.previews.clone(), channels.waiting.sends());
            OpenChannel::open(discord, &room, true, done, previews, sends)
        }
    };
    let Some(mut channel) = channel else {
        return refused(room, "Could not open this Discord thread.");
    };
    if channel.loaded {
        publish(&mut channel, discord, done, events);
    }
    channels.aside = Some(channel);
}

/// Which history a command asks for, if any.
fn direction(command: &Command) -> Option<Direction> {
    match command {
        Command::Earlier(_) => Some(Direction::Earlier),
        Command::Later(_) => Some(Direction::Later),
        Command::Around { .. } => Some(Direction::Around),
        _ => None,
    }
}

/// Shows the messages the last start left as not sent, each in its channel,
/// which shows them once it's open. None goes by itself, but those this
/// process wrote that never went, which wait on: only the chat started
/// again. Those not sent that hadn't failed yet are told of, once for each
/// conversation.
fn left_unsent(
    left: Vec<super::waiting::Waiting>,
    discord: &Discord,
    channels: &mut Channels,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    let sends = channels.waiting.sends();
    let mut told = HashSet::new();
    for message in left {
        let room = message.room.clone();
        let Some(channel) = channels.sending_in(discord, &room) else {
            sends.done(&message.nonce);
            continue;
        };
        let fails = match message.why_not() {
            Some(why) => channel.left_unsent(&message, &why),
            None => {
                channel.wait_on(discord, done, &message);
                false
            }
        };
        if fails && told.insert(room.clone()) {
            let _ = events.send(Event::SendFailed {
                room: room.clone(),
                body: super::render::said_in(discord, &room, &message.body),
            });
        }
        if let Some(channel) = channels.shown_mut(&room) {
            publish(channel, discord, done, events);
        }
    }
}

/// Applies background work that finished.
pub fn finished(
    finished: Done,
    discord: Option<&Discord>,
    channels: &mut Channels,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    let finished = match finished {
        Done::Waiting(left) => {
            if let Some(discord) = discord {
                left_unsent(left, discord, channels, done, events);
            }
            return;
        }
        finished => finished,
    };
    // Told whether or not its channel is still open.
    if let Done::Sent {
        report: Some(report),
        result,
        ..
    } = &finished
    {
        let _ = events.send(Event::SendEnded {
            report: *report,
            sent: result.is_ok(),
            unsure: result
                .as_ref()
                .is_err_and(|why| crate::chat::may_have_gone(why)),
        });
    }
    let room = match &finished {
        Done::History { room, .. }
        | Done::Original { room, .. }
        | Done::Source { room, .. }
        | Done::Sent { room, .. }
        | Done::Queued { room, .. }
        | Done::Offline { room, .. }
        | Done::Uploading { room, .. }
        | Done::Edited { room, .. }
        | Done::Deleted { room, .. }
        | Done::Pinned { room, .. }
        | Done::Picture { room, .. }
        | Done::FirstFrame { room, .. }
        | Done::OwnPicture { room, .. }
        | Done::Image { room, .. }
        | Done::Saved { room, .. }
        | Done::Copied { room, .. }
        | Done::FileText { room, .. }
        | Done::FilePages { room, .. }
        | Done::Failed { room, .. } => room.clone(),
        Done::Typing { room } => {
            channels.typing_changed(room, events);
            return;
        }
        Done::AutoBump(status) => {
            let _ = events.send(Event::AutoBump(status.clone()));
            return;
        }
        // Handled above.
        Done::Waiting(_) => return,
        // The application keeps a list that came; otherwise this says why there's none.
        Done::MembersLate { room } => {
            if channels.is_open(room) {
                let _ = events.send(Event::Members {
                    room: room.clone(),
                    readers: None,
                    members: Err("Discord didn't send this channel's member list."),
                });
            }
            return;
        }
    };
    // The channel on screen it's for: the open one or the thread beside it.
    let shown = channels.is_open(&room).then(|| room.clone());
    // The open channel, not the thread beside it, which shows no windows.
    let main = channels.open.as_ref().is_some_and(|open| open.room == room);
    // Closed channels kept lately take what finished too.
    let channel = channels.get_mut(&room);
    let mut changed = false;
    let mut history_loaded = None;
    // The earlier page on its way is dropped when it comes.
    let mut earlier_dropped = None;
    match (finished, channel) {
        (Done::Edited { item, result, .. }, channel) => {
            let result = match result {
                Ok(message) => {
                    if let Some(channel) = channel {
                        channel.edited(message);
                        changed = true;
                    }
                    Ok(())
                }
                Err(error) => Err(error),
            };
            let _ = events.send(Event::EditResult { room, item, result });
        }
        (Done::Saved { name, result, .. }, _) => {
            let _ = events.send(Event::Saved { room, name, result });
        }
        (Done::Copied { picture, .. }, _) => {
            let _ = events.send(Event::Copied(picture));
        }
        (
            Done::FileText {
                item, index, text, ..
            },
            _,
        ) => {
            let _ = events.send(Event::FilePreview { item, index, text });
        }
        (
            Done::FilePages {
                item, index, pages, ..
            },
            _,
        ) => {
            let _ = events.send(Event::FilePages { item, index, pages });
        }
        (
            Done::Image {
                item,
                index,
                picture,
                ..
            },
            _,
        ) => {
            let _ = events.send(Event::Image {
                room,
                item,
                index,
                picture,
            });
        }
        (
            Done::History {
                load,
                generation,
                result,
                ..
            },
            channel,
        ) => {
            let mut direction = match load {
                Load::Latest | Load::Early => Direction::Latest,
                Load::Earlier => Direction::Earlier,
                Load::Later => Direction::Later,
                Load::Around(_) => Direction::Around,
            };
            let history = match (result, channel) {
                // Asked for before what shows was replaced; it's dropped.
                (_, Some(channel)) if !load.newest() && generation != channel.generation => None,
                // The latest page came before the one asked for earlier.
                (Ok(_), Some(channel)) if load == Load::Early && channel.synced => None,
                // The latest page is still due, and says how it went.
                (Err(error), _) if load == Load::Early => {
                    tracing::debug!(%error, "the newest messages wait for the connection");
                    None
                }
                (Ok(_), None) if load == Load::Early => None,
                (Ok(page), Some(channel)) => {
                    let detached = channel.detached();
                    let loading_earlier = channel.loading_earlier;
                    // Older messages being read stay, a window from now on,
                    // which is said before it shows.
                    if main && load.newest() && channel.keep_reading(&page) {
                        let _ = events.send(Event::HistoryLoaded {
                            room: room.clone(),
                            direction: Direction::Later,
                            history: channel.history(),
                        });
                    }
                    channel.loaded(load, page);
                    if main && load == Load::Earlier {
                        channel.let_go_below_view();
                    }
                    if load.newest() && loading_earlier && !channel.loading_earlier {
                        earlier_dropped =
                            Some((room.clone(), Direction::Earlier, channel.history()));
                    }
                    changed = true;
                    // The latest page reached the window, which shows with
                    // the newest messages now, as when a later page does.
                    if detached && !channel.detached() && load.newest() {
                        direction = Direction::Later;
                    }
                    // Its messages show, but what waits for the latest page
                    // still does.
                    (load != Load::Early || direction == Direction::Later)
                        .then(|| channel.history())
                }
                (Ok(_), None) => Some(History::Failed),
                (Err(error), channel) => {
                    if let Some(channel) = channel {
                        match load {
                            // What comes live shows without it.
                            Load::Latest => channel.awaited = false,
                            Load::Early => {}
                            Load::Earlier => channel.loading_earlier = false,
                            Load::Later => channel.loading_later = false,
                            // What showed shows on.
                            Load::Around(_) => {
                                channel.focusing = false;
                                changed = true;
                            }
                        }
                    }
                    let _ = events.send(Event::RoomError {
                        room: room.clone(),
                        message: error,
                    });
                    Some(History::Failed)
                }
            };
            history_loaded = history.map(|history| (room, direction, history));
        }
        (_, None) => {}
        (Done::Sent { nonce, result, .. }, Some(channel)) => {
            if let Some((error, said)) = channel.sent(&nonce, result) {
                // Away from it, a notification tells of it too.
                let body = match discord {
                    Some(discord) => super::render::said_in(discord, &room, &said),
                    None => said,
                };
                let _ = events.send(Event::SendFailed {
                    room: room.clone(),
                    body,
                });
                let _ = events.send(Event::RoomError {
                    room,
                    message: error,
                });
            }
            changed = true;
        }
        (Done::Uploading { nonce, stage, .. }, Some(channel)) => {
            changed = channel.uploading(&nonce, stage);
        }
        (Done::Queued { nonce, until, .. }, Some(channel)) => {
            changed = channel.queued(&nonce, until);
        }
        (Done::Offline { nonce, waiting, .. }, Some(channel)) => {
            changed = channel.offline(&nonce, waiting);
        }
        (Done::Deleted { id, result, .. }, Some(channel)) => match result {
            Ok(()) => {
                channel.deleted(&id);
                changed = true;
            }
            Err(error) => {
                let _ = events.send(Event::RoomError {
                    room,
                    message: error,
                });
            }
        },
        (
            Done::Pinned {
                id, pinned, result, ..
            },
            Some(channel),
        ) => match result {
            Ok(()) => {
                channel.pinned(&id, pinned);
                changed = true;
            }
            Err(error) => {
                // The pins took it off as it was asked for.
                if !pinned {
                    let _ = events.send(Event::UnpinRefused {
                        room: room.clone(),
                        item: format!("d:{id}"),
                    });
                }
                let _ = events.send(Event::RoomError {
                    room,
                    message: error,
                });
            }
        },
        (Done::Original { id, result, .. }, Some(channel)) => {
            channel.original(&id, result);
            changed = true;
        }
        (Done::Source { id, said, .. }, Some(channel)) => {
            channel.source(&id, said);
            changed = true;
        }
        (
            Done::Picture {
                url,
                picture,
                light,
                ..
            },
            Some(channel),
        ) => {
            if light {
                channel.light_picture(url, picture);
            } else {
                channel.picture(url, picture);
            }
            changed = true;
        }
        (Done::FirstFrame { url, frame, .. }, Some(channel)) => {
            changed = channel.first_frame(url, frame);
        }
        (
            Done::OwnPicture {
                nonce, at, picture, ..
            },
            Some(channel),
        ) => {
            changed = channel.own_picture(&nonce, at, picture);
        }
        (Done::Failed { message, .. }, Some(_)) => {
            let _ = events.send(Event::RoomError { room, message });
        }
        // Handled above.
        (
            Done::Typing { .. } | Done::MembersLate { .. } | Done::AutoBump(_) | Done::Waiting(_),
            Some(_),
        ) => {}
    }
    // A page is said to have come once it's published, so the timeline has
    // it, but a window before it: until then the timeline stays as it was.
    let say = |(room, direction, history)| {
        let _ = events.send(Event::HistoryLoaded {
            room,
            direction,
            history,
        });
    };
    let (window, page) = match history_loaded {
        Some(loaded @ (_, Direction::Around, _)) => (Some(loaded), None),
        loaded => (None, loaded),
    };
    window.map(say);
    if changed
        && let Some(shown) = shown
        && let (Some(discord), Some(channel)) = (discord, channels.shown_mut(&shown))
    {
        publish(channel, discord, done, events);
    }
    page.map(say);
    earlier_dropped.map(say);
}

/// Applies a gateway event to the open channel and those kept. Missed
/// events reload the open one; the others load again when next opened.
pub fn live(
    event: Result<Live, RecvError>,
    discord: &Discord,
    channels: &mut Channels,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    let event = match event.map(|live| {
        super::interactions::live(live, events)
            .and_then(|live| super::family::live(live, events))
            .and_then(|live| super::linked::live(live, events))
            .and_then(|live| super::bookmarks::live(live, discord, events))
    }) {
        Ok(Some(live)) => Ok(live),
        Ok(None) => return,
        Err(missed) => Err(missed),
    };
    // Message Logger and ghost pings see a message before the channels
    // change it.
    if let Ok(event) = &event {
        super::logger::observe(event, discord, channels, events);
        super::send_trail::observe(event, discord);
        crate::alert_history::observe(event, discord);
        super::kept_search::observe(event, discord, channels);
    }
    if let Ok(Live::ActivityFeedStale { refresh_after_ms }) = &event {
        let wait = discord.activity_feed_stale_wait(*refresh_after_ms);
        let events = events.clone();
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let _ = events.send(Event::ActivityFeedDue);
        });
        return;
    }
    if let Ok(Live::FavoriteGifs(favorites)) = &event {
        let _ = events.send(Event::FavoriteGifs(Ok(gifs::favorites(favorites))));
        tokio::spawn(backcord_discord::service::keep_favorite_gifs(
            favorites.clone(),
        ));
        return;
    }
    if let Ok(Live::FriendSuggested(person)) = &event {
        let person = super::own_people::suggestion((**person).clone());
        let _ = events.send(Event::FriendSuggested(person));
        return;
    }
    if let Ok(Live::FriendSuggestionGone(user)) = &event {
        let _ = events.send(Event::FriendSuggestionGone(user.clone()));
        return;
    }
    if let Ok(Live::QuestStatus(status)) = &event {
        if let Some((quest, status)) = crate::quests::QuestStatus::parse(status) {
            let _ = events.send(Event::Quests(crate::quests::QuestAnswer::Status {
                quest,
                status,
            }));
        }
        return;
    }
    if let Ok(Live::QuestsBlocked(until)) = &event {
        let until = until.as_deref().and_then(|at| {
            let at = chrono::DateTime::parse_from_rfc3339(at).ok()?;
            u64::try_from(at.timestamp_millis()).ok()
        });
        let _ = events.send(Event::Quests(crate::quests::QuestAnswer::Blocked(until)));
        return;
    }
    if let Ok(Live::BoostsChanged) = &event {
        let _ = events.send(Event::BoostsChanged(None));
        return;
    }
    if let Ok(Live::PowerUpsChanged(guild)) = &event {
        let _ = events.send(Event::BoostsChanged(Some(discord::server_id(guild))));
        return;
    }
    if let Ok(Live::MfaRequired { id, methods }) = &event {
        let methods = methods
            .iter()
            .map(|&method| super::server_settings::method(method))
            .collect();
        let _ = events.send(Event::MfaRequired { id: *id, methods });
        return;
    }
    if let Ok(Live::MfaGone(id)) = &event {
        let _ = events.send(Event::MfaFinished {
            id: *id,
            result: Ok(()),
        });
        return;
    }
    if let Ok(Live::ServerSettings { guild, settings }) = &event {
        let _ = events.send(Event::ServerSettingsChanged {
            server: discord::server_id(guild),
            settings: Box::new(super::server_settings::guild_settings(
                DiscordSettings::clone(settings),
            )),
        });
        return;
    }
    if let Ok(Live::SettingsListStale { guild, list }) = &event {
        use backcord_discord::service::SettingsList;
        let _ = events.send(Event::ServerSettingsStale {
            server: discord::server_id(guild),
            section: match list {
                SettingsList::Webhooks => crate::chat::SettingsSection::Webhooks,
                SettingsList::Invites => crate::chat::SettingsSection::Invites,
                SettingsList::AutoMod => crate::chat::SettingsSection::AutoMod,
            },
        });
        return;
    }
    if let Ok(Live::SoundboardSounds { guild, sounds }) = &event {
        let _ = events.send(Event::ServerSounds {
            server: discord::server_id(guild),
            sounds: sounds
                .iter()
                .cloned()
                .map(super::expressions::live_sound)
                .collect(),
        });
        return;
    }
    if let Ok(Live::ServerRole { guild, role }) = &event {
        let _ = events.send(Event::ServerRoleChanged {
            server: discord::server_id(guild),
            role: Box::new(super::roles::detail((**role).clone(), 0)),
        });
        return;
    }
    if let Ok(Live::ServerJoinRequest {
        guild,
        id,
        status,
        request,
        created,
    }) = &event
    {
        let _ = events.send(Event::ApplicationChanged {
            server: discord::server_id(guild),
            id: id.clone(),
            status: status
                .as_deref()
                .and_then(crate::chat::ApplicationStatus::of),
            request: request
                .as_ref()
                .map(|request| Box::new(super::people::join_request((**request).clone()))),
            created: *created,
        });
        return;
    }
    if let Ok(Live::ServerBan { guild, ban, banned }) = &event {
        let _ = events.send(Event::ServerBan {
            server: discord::server_id(guild),
            ban: Box::new(super::server_settings::ban((**ban).clone())),
            banned: *banned,
        });
        return;
    }
    if let Ok(Live::ServerMemberLeft { guild, user }) = &event {
        let _ = events.send(Event::MemberLeft {
            server: discord::server_id(guild),
            user: user.clone(),
        });
        return;
    }
    if let Ok(Live::ServerMemberJoined {
        guild,
        user,
        name,
        joined,
    }) = &event
    {
        let _ = events.send(Event::MemberJoined {
            server: discord::server_id(guild),
            user: user.clone(),
            name: name.clone(),
            joined: *joined,
        });
        return;
    }
    if let Ok(Live::ServerModerated { guild, entry }) = &event {
        let log = serde_json::json!({ "audit_log_entries": [entry] });
        let _ = events.send(Event::Moderated {
            server: discord::server_id(guild),
            log: Box::new(super::audit_log::parse(&log)),
        });
        return;
    }
    if let Ok(Live::ServerStickers { guild, stickers }) = &event {
        let _ = events.send(Event::ServerStickers {
            server: discord::server_id(guild),
            stickers: stickers
                .iter()
                .cloned()
                .map(super::expressions::server_sticker)
                .collect(),
        });
        return;
    }
    if let Ok(Live::ThreadDeleted { guild, thread }) = &event {
        let _ = events.send(Event::ThreadDeleted {
            room: discord::room_id(guild, thread),
        });
        return;
    }
    if let Ok(Live::SoundboardSound(sound)) = &event {
        if let Some(guild) = &sound.guild {
            let _ = events.send(Event::ServerSoundChanged {
                server: discord::server_id(guild),
                sound: Box::new(super::expressions::live_sound(sound.clone())),
            });
        }
        return;
    }
    if let Ok(Live::SoundboardSoundDeleted { guild, sound }) = &event {
        let _ = events.send(Event::ServerSoundDeleted {
            server: discord::server_id(guild),
            sound: sound.clone(),
        });
        return;
    }
    if let Ok(Live::ServerRoleDeleted { guild, role }) = &event {
        let _ = events.send(Event::ServerRoleDeleted {
            server: discord::server_id(guild),
            role: role.clone(),
        });
        return;
    }
    if let Ok(Live::PlacesUsed(places)) = &event {
        let places = account::places_used(places.clone());
        let _ = events.send(Event::PlacesUsed(Ok(places)));
        return;
    }
    if let Ok(Live::CommandsUsed(commands)) = &event {
        let commands = account::places_used(commands.clone());
        let _ = events.send(Event::CommandsUsed(Ok(commands)));
        return;
    }
    if let Ok(Live::Rpc(ask)) = &event {
        let _ = events.send(Event::Rpc(rpc_ask(ask)));
        return;
    }
    if let Ok(Live::Emojis(emojis)) = &event {
        let _ = events.send(Event::DiscordEmojis(account::emojis(emojis.clone())));
        return;
    }
    if let Ok(Live::ReactionNotify {
        guild,
        channel,
        user,
        name,
        emoji,
    }) = &event
    {
        notify(
            super::reaction_notices::notification(
                discord,
                guild.as_deref(),
                channel,
                user,
                name.as_deref(),
                emoji,
            ),
            events,
        );
        return;
    }
    if let Ok(Live::Notify {
        guild,
        message,
        verdict,
    }) = &event
    {
        notify(
            notification(discord, guild.as_deref(), message, *verdict),
            events,
        );
        return;
    }
    if let Ok(Live::Typing {
        guild,
        channel,
        user,
        name,
        style,
    }) = &event
    {
        // Nobody blocked is seen typing.
        if discord.snapshots().borrow().blocked.contains(user) {
            return;
        }
        let room = discord::room_id(
            guild.as_deref().unwrap_or(backcord_discord::ready::PRIVATE),
            channel,
        );
        channels.typing.entry(room.clone()).or_default().insert(
            user.clone(),
            super::channels::Typist {
                name: name.clone(),
                until: Instant::now() + TYPING,
                style: style.clone(),
            },
        );
        channels.typing_changed(&room, events);
        let done = done.clone();
        tokio::spawn(async move {
            tokio::time::sleep(TYPING).await;
            let _ = done.send(Done::Typing { room });
        });
        return;
    }
    // A message ends its author's typing.
    if let Ok(Live::Created(message)) = &event {
        let room = channels
            .typing
            .keys()
            .find(|room| {
                discord::parse_room(room).is_some_and(|(_, channel)| channel == message.channel_id)
            })
            .cloned();
        if let Some(room) = room
            && let Some(typing) = channels.typing.get_mut(&room)
            && typing.remove(&message.author_id).is_some()
        {
            channels.typing_changed(&room, events);
        }
    }
    match &event {
        Ok(event) => channels.follow(event),
        // Behind on live events, the kept channels load again when opened.
        Err(_) => channels.missed(),
    }
    // The thread beside the open channel follows as it does.
    if let Some(aside) = channels.aside.as_mut() {
        match &event {
            // Names may have learned nothing new; publishing only when it
            // did spares rendering every row again.
            Ok(Live::Members { .. } | Live::Names) => {
                if aside.names_changed(discord) {
                    publish(aside, discord, done, events);
                }
            }
            Ok(event) => {
                if aside.live(event) {
                    publish(aside, discord, done, events);
                }
            }
            Err(_) => aside.refresh(discord, done),
        }
    }
    let Some(channel) = channels.open.as_mut() else {
        return;
    };
    match event {
        Ok(Live::Members {
            channel: id,
            readers,
            members,
        }) => {
            if id == channel.channel || id == channel.members_of {
                let _ = events.send(Event::Members {
                    room: channel.room.clone(),
                    readers,
                    members: Ok(members.iter().cloned().map(chat_member).collect()),
                });
            }
            // The list taught Names its members' roles and nicknames, which
            // the messages show: their authors' colours follow.
            if channel.names_changed(discord) {
                publish(channel, discord, done, events);
            }
        }
        // A member or user changed somewhere: only a change Names learned
        // reaches the messages.
        Ok(Live::Names) => {
            if channel.names_changed(discord) {
                publish(channel, discord, done, events);
            }
        }
        Ok(event) => {
            if channel.live(&event) {
                // Read far above messages that keep coming: the timeline
                // is a window from now on, which is said before it shows.
                if channel.let_go_below_view() {
                    let _ = events.send(Event::HistoryLoaded {
                        room: channel.room.clone(),
                        direction: Direction::Later,
                        history: channel.history(),
                    });
                }
                publish(channel, discord, done, events);
            }
        }
        Err(_) => channel.refresh(discord, done),
    }
}

/// How long a notification waits for its author's picture: long enough for a
/// download on a usual connection, too short to feel late.
const NOTIFY_PICTURE: std::time::Duration = std::time::Duration::from_millis(600);

/// Hands on a notification, which waits a moment for its author's picture
/// where the window hasn't got it.
fn notify(notification: crate::chat::Notification, events: &UnboundedSender<Event>) {
    if !notification.told.quiet
        && let Some(avatar) = notification.avatar.clone()
    {
        let _ = events.send(Event::NotifyPicture(avatar.clone()));
        let events = events.clone();
        tokio::spawn(async move {
            tokio::time::sleep(NOTIFY_PICTURE).await;
            let _ = events.send(Event::NotifyDue(avatar));
        });
    }
    let _ = events.send(Event::Notify(notification));
}

/// Forwards a Discord message to another Discord conversation, as Discord's
/// client does, then sends `note` there. Discord turns down a forward
/// between networks.
/// Posts a poll in a Discord conversation, as [`Event::PollPosted`] says.
fn send_poll(
    discord: Result<&Discord, &str>,
    room: String,
    poll: crate::chat::NewPoll,
    events: &UnboundedSender<Event>,
) {
    let place =
        discord::parse_room(&room).map(|(guild, channel)| [guild, channel].map(str::to_owned));
    let (discord, Some([guild, channel])) = (discord, place) else {
        let _ = events.send(Event::PollPosted {
            room,
            result: Err(NOT_DISCORD.into()),
        });
        return;
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::PollPosted {
                room,
                result: Err(why.into()),
            });
            return;
        }
    };
    let poll = backcord_discord::api::NewPoll {
        question: poll.question,
        answers: poll
            .answers
            .into_iter()
            .map(|answer| backcord_discord::api::NewAnswer {
                text: answer.text,
                emoji: answer.emoji,
            })
            .collect(),
        hours: poll.hours,
        multiselect: poll.multiselect,
    };
    let events = events.clone();
    tokio::spawn(async move {
        let result = discord
            .send_poll(&guild, &channel, &poll)
            .await
            .map_err(|error| format!("Couldn't post the poll: {error}"));
        let _ = events.send(Event::PollPosted { room, result });
    });
}

/// Encrypted Messages: the answer to a message, an edit or a forward's note
/// that is in the clear while the encrypted chats' passwords can't be read,
/// as its room may be one of them, or that was written before its room's
/// was set; none when it may go.
fn in_the_clear(command: &Command) -> Option<Event> {
    let (room, body) = match command {
        Command::Send { room, body, .. } | Command::Edit { room, body, .. } => (room, body),
        Command::Forward {
            target,
            note: Some(note),
            ..
        } => (target, note),
        _ => return None,
    };
    let gif = matches!(command, Command::Send { options, .. } if options.gif);
    let why = crate::security::unsealed_refusal(room, body).or_else(|| {
        let (_, channel) = discord::parse_room(room).filter(|_| !gif)?;
        crate::security::written_clear(channel, body)
    })?;
    let room = room.clone();
    Some(match command {
        Command::Edit { item, .. } => Event::EditResult {
            room,
            item: item.clone(),
            result: Err(why.into()),
        },
        Command::Forward { .. } => Event::Forwarded {
            room,
            result: Err(ForwardFailure::Forward(why.into())),
        },
        _ => Event::SendResult {
            room,
            body: body.clone(),
            result: Err(why),
        },
    })
}

fn forward(
    discord: Result<&Discord, &str>,
    room: &str,
    items: &[String],
    target: &str,
    note: &Option<String>,
    silent: bool,
    events: &UnboundedSender<Event>,
) {
    let fail = |why: String| {
        let _ = events.send(Event::Forwarded {
            room: target.to_owned(),
            result: Err(ForwardFailure::Forward(why)),
        });
    };
    let discord = match discord {
        Ok(discord) => discord,
        Err(why) => return fail(why.into()),
    };
    let (Some((guild, channel)), Some((target_guild, target_channel))) =
        (discord::parse_room(room), discord::parse_room(target))
    else {
        return fail("Forwarding doesn't cross between Discord and Matrix.".into());
    };
    let Some(ids) = items
        .iter()
        .map(|item| sent_id(item).map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .filter(|ids| !ids.is_empty())
    else {
        return fail("You can forward that message once it has been sent.".into());
    };
    // Checked first, so a message too long to add isn't forwarded without it.
    if note
        .as_ref()
        .is_some_and(|note| note.chars().count() > MAX_CHARS_NITRO)
    {
        return fail("The message you added is over 4,000 characters.".into());
    }
    let (discord, events) = (discord.clone(), events.clone());
    let (source, place) = (
        [guild, channel].map(str::to_owned),
        [target_guild, target_channel].map(str::to_owned),
    );
    let (room, note, items) = (target.to_owned(), note.clone(), items.to_vec());
    tokio::spawn(async move {
        let [guild, channel] = &source;
        let [target_guild, target] = &place;
        // A friend with no DM listed: the DM is opened first.
        let opened;
        let target = match target.strip_prefix('@') {
            Some(user) => match discord.open_dm(user).await {
                Ok(dm) => {
                    opened = dm;
                    &opened
                }
                Err(error) => {
                    let _ = events.send(Event::Forwarded {
                        room,
                        result: Err(ForwardFailure::Forward(error.to_string())),
                    });
                    return;
                }
            },
            None => target,
        };
        // One after another, so they arrive in the order they were written,
        // a little apart; a limit or a failure of Discord's own is waited
        // out and tried again, and one refused doesn't hold back the rest.
        let pace = super::paced::Pace::FORWARD;
        let mut failures = Vec::new();
        let mut left = Vec::new();
        for (index, id) in ids.iter().enumerate() {
            if index > 0 {
                tokio::time::sleep(pace.wait()).await;
            }
            // One nonce for every try, so a lost answer doesn't post it twice.
            let nonce = backcord_discord::message::nonce();
            let went = super::paced::attempt(&pace, &|| false, || async {
                discord
                    .forward_as((guild, channel, id), (target_guild, target), silent, &nonce)
                    .await
                    .map_err(|error| super::paced::classify(&error))
            })
            .await;
            if let Err(why) = went {
                let why = why.unwrap_or_default();
                tracing::warn!(error = %why, "could not forward a message");
                failures.push(why);
                left.push(items[index].clone());
            }
        }
        let mut result = match failures.first() {
            None => Ok(()),
            Some(why) if ids.len() == 1 => Err(ForwardFailure::Forward(why.clone())),
            Some(why) => {
                let why = format!(
                    "{} of {} messages forwarded. {why}",
                    ids.len() - failures.len(),
                    ids.len()
                );
                Err(if left.len() == ids.len() {
                    ForwardFailure::Forward(why)
                } else {
                    ForwardFailure::Partly { left, why }
                })
            }
        };
        if let (Ok(()), Some(note)) = (&result, note) {
            let sending = discord.send_forward_note((target_guild, target), &note, silent);
            result = match crate::security::unless_sealed(target, &note, sending).await {
                Ok(sent) => sent.map_err(|error| {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not send a forward's note"
                    );
                    ForwardFailure::Note(error.to_string())
                }),
                Err(why) => Err(ForwardFailure::Note(why.into())),
            };
        }
        let _ = events.send(Event::Forwarded { room, result });
    });
}

/// The window's side of what an RPC program asks.
fn rpc_ask(ask: &backcord_discord::service::RpcAsk) -> crate::chat::RpcAsk {
    use crate::chat::RpcAsk;
    use backcord_discord::service::RpcAsk as Asked;
    match ask {
        Asked::OpenLink(link) => RpcAsk::OpenLink(link.clone()),
        Asked::Authorize { id, query } => RpcAsk::Authorize {
            id: *id,
            query: query.clone(),
        },
        Asked::Invites {
            id,
            application,
            name,
        } => RpcAsk::Invites {
            id: *id,
            application: application.clone(),
            name: name.clone(),
        },
        Asked::SelectVoice {
            guild,
            channel: Some(channel),
        } => RpcAsk::JoinVoice(discord::room_id(
            guild.as_deref().unwrap_or(backcord_discord::ready::PRIVATE),
            channel,
        )),
        Asked::SelectVoice { channel: None, .. } => RpcAsk::LeaveVoice,
        Asked::Mute(mute) => RpcAsk::Mute(*mute),
        Asked::Deafen(deaf) => RpcAsk::Deafen(*deaf),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Undo Send held one until the chat's password was set, and it went in
    /// the clear.
    #[test]
    fn a_message_written_before_its_chats_password_is_handed_back() {
        let room = "discord:1:424245";
        let send = |body: &str, gif| Command::Send {
            room: room.into(),
            body: body.into(),
            reply: None,
            options: crate::chat::SendOptions {
                gif,
                ..Default::default()
            },
            files: vec![],
        };
        let edit = Command::Edit {
            room: room.into(),
            item: "d:5".into(),
            body: "hi".into(),
            removed: vec![],
            added: vec![],
        };
        crate::security::test_encrypted_messages(true);
        assert!(in_the_clear(&send("hi", false)).is_none());
        crate::security::told_secret_chat(room, Some("a shared secret".into()), true);
        let refused = in_the_clear(&send("hi", false));
        let refused_edit = in_the_clear(&edit);
        let gif = in_the_clear(&send("https://tenor.com/view/1", true));
        crate::security::told_secret_chat(room, None, false);
        crate::security::test_encrypted_messages(false);
        assert!(matches!(
            refused,
            Some(Event::SendResult { result: Err(why), body, .. })
                if why == crate::security::WRITTEN_CLEAR && body == "hi"
        ));
        assert!(matches!(
            refused_edit,
            Some(Event::EditResult { result: Err(_), .. })
        ));
        assert!(gif.is_none(), "a GIF picked shows as one");
    }
}
