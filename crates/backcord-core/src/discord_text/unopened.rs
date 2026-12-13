//! A message sent to a Discord channel that isn't on screen, as a reply
//! from a notification sends: straight to Discord, shown in no timeline.
//! The application made its text as the composer makes a message; here it
//! gets its nonce, waits out a slowmode as Send Queue does, and one Discord
//! refuses comes back as a message that failed to send.

use super::*;
use crate::chat::SendOptions;

/// Sends `body` to `room`, a Discord channel or DM that isn't open. It
/// answers at once, as the open channel does once a message is queued;
/// Discord's refusal comes later as [`Event::SendFailed`], with why as
/// [`Event::RoomError`].
pub(super) fn send(
    discord: &Discord,
    room: String,
    body: String,
    reply: Option<String>,
    options: SendOptions,
    events: &UnboundedSender<Event>,
) {
    let place =
        discord::parse_room(&room).map(|(guild, channel)| [guild, channel].map(str::to_owned));
    let Some([guild, channel]) = place else {
        let _ = events.send(Event::SendResult {
            room,
            body,
            result: Err(commands::NOT_DISCORD),
        });
        return;
    };
    if body.trim().is_empty() || body.chars().count() > MAX_CHARS_NITRO {
        let _ = events.send(Event::SendResult {
            room,
            body,
            result: Err("Discord messages must contain text and be at most 4,000 characters."),
        });
        return;
    }
    // A reply goes to a message Discord has, in the same channel.
    let reply = reply
        .as_deref()
        .and_then(render::sent_id)
        .map(str::to_owned);
    let _ = events.send(Event::SendResult {
        room: room.clone(),
        body: body.clone(),
        result: Ok(()),
    });
    let (discord, events) = (discord.clone(), events.clone());
    let queue = crate::extras::send_queue();
    tokio::spawn(async move {
        // Written during a slowmode: Send Queue holds it until it ends.
        if let Some(wait) = options
            .not_before
            .and_then(|until| until.duration_since(std::time::SystemTime::now()).ok())
        {
            tokio::time::sleep(wait).await;
        }
        let nonce = backcord_discord::message::nonce();
        let mut tries = 0;
        let error = loop {
            let sent = open_channel::send_once(
                &discord,
                &guild,
                &channel,
                &nonce,
                &body,
                reply.as_deref(),
                options,
                &[],
                None,
                None,
            )
            .await;
            let (error, asked) = match sent {
                Ok(_) => return,
                Err(failure) => failure,
            };
            // With Send Queue, a message Discord held back goes again
            // after the wait Discord asked for, as in an open channel.
            let Some(wait) = open_channel::queue_wait(queue, tries, asked) else {
                break error;
            };
            tries += 1;
            tokio::time::sleep(wait).await;
        };
        tracing::warn!(%error, "Discord didn't take a message sent to a channel not open");
        let said = discord.render(None, &body);
        let _ = events.send(Event::SendFailed {
            room: room.clone(),
            body: said,
        });
        let _ = events.send(Event::RoomError {
            room,
            message: error,
        });
    });
}
