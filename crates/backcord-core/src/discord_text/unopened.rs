//! A message sent to a Discord channel that isn't on screen, as a reply
//! from a notification sends: straight to Discord, shown in no timeline.
//! The application made its text as the composer makes a message; here it
//! gets its nonce, waits out a slowmode as Send Queue does, waits for a
//! connection when there's none, shows as not sent after a restart that came
//! first, and one Discord
//! refuses comes back as a message that failed to send.

use super::{
    open_channel::After,
    waiting::{self, Sends, Waiting},
    *,
};
use crate::chat::SendOptions;

/// Sends `body` to `room`, a Discord channel or DM that isn't open. It
/// answers at once, as the open channel does once a message is queued;
/// Discord's refusal comes later as [`Event::SendFailed`], with why as
/// [`Event::RoomError`], and how it ended as [`Event::SendEnded`] when
/// asked for.
pub(super) fn send(
    discord: &Discord,
    room: String,
    body: String,
    reply: Option<String>,
    options: SendOptions,
    sends: Sends,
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
    let nonce = backcord_discord::message::nonce();
    // One whose sender hears how it ended is kept by it.
    sends.add(
        Waiting::new(&room, &nonce, &body, reply.as_deref(), options),
        options.report.is_none(),
    );
    tokio::spawn(async move {
        // Written during a slowmode: Send Queue holds it until it ends.
        if let Some(until) = options.not_before
            && let Ok(wait) = until.duration_since(std::time::SystemTime::now())
        {
            sends.waits(&nonce, waiting::LONGEST, Some(until));
            tokio::select! {
                biased;
                // The next start shows it as not sent.
                () = sends.kept_over(&nonce) => return,
                () = tokio::time::sleep(wait) => {}
            }
        }
        let mut tries = 0;
        let mut offline = open_channel::Offline::new(discord.snapshots(), sends.clone());
        let error = loop {
            if !sends.going(&nonce).await {
                return;
            }
            let attempted = tokio::time::Instant::now();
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
            let open_channel::Unsent { error, asked, lost } = match sent {
                Ok(_) => {
                    sends.done(&nonce);
                    if let Some(report) = options.report {
                        let _ = events.send(Event::SendEnded { report, sent: true });
                    }
                    if let Some(id) = options.replaces
                        && let Err(error) = discord.delete(&channel, &id.to_string()).await
                    {
                        let _ = events.send(Event::RoomError {
                            room,
                            message: format!("Could not delete the message: {error}"),
                        });
                    }
                    return;
                }
                Err(failure) => failure,
            };
            // With no connection it goes once there's one again.
            if let Some(lost) = lost {
                offline.lost(lost, attempted);
                sends.lost(&nonce, lost);
                sends.waits(&nonce, offline.left(), None);
                match offline.wait().await {
                    After::Again => continue,
                    After::TooLate => break error,
                    After::Left => return,
                }
            }
            // With Send Queue, a message Discord held back goes again
            // after the wait Discord asked for, as in an open channel.
            let Some(wait) = open_channel::queue_wait(queue, tries, asked)
                .filter(|wait| offline.held(*wait))
            else {
                break error;
            };
            tries += 1;
            let until = std::time::SystemTime::now() + wait;
            sends.waits(&nonce, offline.left(), Some(until));
            tokio::select! {
                biased;
                () = sends.kept_over(&nonce) => return,
                () = tokio::time::sleep(wait) => {}
            }
        };
        sends.done(&nonce);
        tracing::warn!(%error, "Discord didn't take a message sent to a channel not open");
        if let Some(report) = options.report {
            let _ = events.send(Event::SendEnded {
                report,
                sent: false,
            });
        }
        let said = render::said_in(&discord, &room, &body);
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
