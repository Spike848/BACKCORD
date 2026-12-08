//! Reaction notifications, as Discord's Notifications settings have them:
//! which reactions to this account's messages notify it (all, only those
//! in DMs, or none), kept in its settings, and the notification itself,
//! "Reacted 👍 to your message". See "Reaction notifications" in
//! docs/discord/messages.md.

use super::*;
use crate::chat::Notification;

/// Sets which reactions notify, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    _events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::ReactionNotifications(kind)) = command else {
        return Some(command);
    };
    let Ok(discord) = discord else {
        return None;
    };
    let discord = discord.clone();
    // The setting comes back with the next snapshot; one that didn't
    // change shows as it was.
    tokio::spawn(async move {
        if let Err(error) = discord.set_reaction_notifications(kind).await {
            tracing::warn!(
                error = format!("{error:#}"),
                kind,
                "could not change which reactions notify"
            );
        }
    });
    None
}

/// The notification of someone's reaction to this account's message in
/// `channel` of `guild`, or a DM with none.
pub(super) fn notification(
    discord: &Discord,
    guild: Option<&str>,
    channel: &str,
    user: &str,
    name: Option<&str>,
    emoji: &str,
) -> Notification {
    let place = guild.unwrap_or(backcord_discord::ready::PRIVATE);
    let author = discord
        .name(place, user)
        .or_else(|| name.map(str::to_owned))
        .unwrap_or_else(|| "Someone".to_owned());
    Notification {
        room: discord::room_id(place, channel),
        author,
        body: format!("Reacted {emoji} to your message"),
        avatar: Some(discord.avatar(guild, user)),
        mention: false,
        english_body: false,
        told: Default::default(),
    }
}
