//! What a Discord channel's permissions turn off for this account, which
//! the composer and Forward To say in Discord's words: attachments, embeds,
//! other servers' stickers and voice messages; and where Forward To may not
//! send what's forwarded, and the friends it finds with no DM yet. See
//! "Writing" in docs/client/writing.md and "Forwarding" in
//! docs/discord/messages.md.

use super::*;

/// What a Discord channel doesn't let this account send; nothing for a DM,
/// or a server whose roles aren't known yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Disabled {
    /// Attach Files.
    pub attachments: bool,
    /// Embed Links.
    pub embeds: bool,
    /// Use External Stickers.
    pub external_stickers: bool,
    /// Attach Files and Send Voice Messages both.
    pub voice_messages: bool,
}

impl Disabled {
    /// Discord's words for each.
    pub const ATTACHMENTS: &'static str = "Attachments are disabled in this channel.";
    pub const EMBEDS: &'static str = "Embeds are disabled in this channel.";
    pub const EXTERNAL_STICKERS: &'static str = "External stickers are disabled in this channel.";
    pub const VOICE_MESSAGES: &'static str = "Voice messages are disabled in this channel.";
}

/// Why Forward To greys a place, in Discord's words.
pub const FORWARD_TO_AGE_RESTRICTED: &str =
    "You can't forward messages to this age-restricted channel.";
pub const FORWARD_FROM_AGE_RESTRICTED: &str =
    "Messages cannot be forwarded from age-restricted to unrestricted channels.";

impl Application {
    /// What `room`, a Discord server's channel or thread, doesn't let this
    /// account send, as its roles and the channel's overwrites say.
    pub fn disabled_in(&self, room: &str) -> Disabled {
        #[cfg(feature = "discord")]
        if let Some((server, Some(id), me)) = self.discord_place(room)
            && !server.roles.is_empty()
            && let Some(channel) = server.server.channel(id)
        {
            use backcord_discord::ready::permission::{
                ATTACH_FILES, EMBED_LINKS, SEND_VOICE_MESSAGES, USE_EXTERNAL_STICKERS,
            };
            let held = server.channel_permissions(channel, me, &server.marks.roles);
            let voice = ATTACH_FILES | SEND_VOICE_MESSAGES;
            return Disabled {
                attachments: held & ATTACH_FILES == 0,
                embeds: held & EMBED_LINKS == 0,
                external_stickers: held & USE_EXTERNAL_STICKERS == 0,
                voice_messages: held & voice != voice,
            };
        }
        let _ = room;
        Disabled::default()
    }

    /// Whether `room` is an age-restricted channel this Discord account
    /// may not see yet, as its age isn't confirmed: Discord's client shows
    /// a notice that asks for the age check in its place. Until READY
    /// tells of the account, and in the preview, nothing is gated.
    pub fn age_gated(&self, room: &str) -> bool {
        #[cfg(feature = "discord")]
        let unconfirmed = self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .is_some_and(|account| !account.nsfw_allowed);
        #[cfg(not(feature = "discord"))]
        let unconfirmed = false;
        unconfirmed && !self.state.preview && self.channel_nsfw(room)
    }

    /// Whether the Discord account may see age-restricted content.
    fn sees_age_restricted(&self) -> bool {
        #[cfg(feature = "discord")]
        return self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .is_some_and(|account| account.nsfw_allowed);
        #[cfg(not(feature = "discord"))]
        false
    }

    /// Why what's being forwarded can't go to `to`, which Forward To lists
    /// greyed with it, as Discord's client does: an age-restricted channel
    /// this account may not see such content in, an unrestricted one for
    /// messages from an age-restricted channel, or a channel that turns off
    /// what the messages carry.
    pub fn forward_refusal(&self, to: &ChatRoom) -> Option<&'static str> {
        let forwarding = self.state.forwarding.as_ref()?;
        if Network::of(&forwarding.room) != Network::Discord || self.state.preview {
            return None;
        }
        if to.mark.age_restricted && !self.sees_age_restricted() {
            return Some(FORWARD_TO_AGE_RESTRICTED);
        }
        let from_restricted = self
            .state
            .rooms
            .iter()
            .any(|room| room.id == forwarding.room && room.mark.age_restricted);
        if from_restricted && !to.mark.age_restricted {
            return Some(FORWARD_FROM_AGE_RESTRICTED);
        }
        let disabled = self.disabled_in(&to.id);
        if disabled == Disabled::default() {
            return None;
        }
        forwarding
            .items
            .iter()
            .filter_map(|item| self.state.message(item))
            .find_map(|message| {
                if message.voice.is_some() && disabled.voice_messages {
                    Some(Disabled::VOICE_MESSAGES)
                } else if !message.attachments.is_empty() && disabled.attachments {
                    Some(Disabled::ATTACHMENTS)
                } else if !message.embeds.is_empty() && disabled.embeds {
                    Some(Disabled::EMBEDS)
                } else {
                    None
                }
            })
    }
}

/// How many friends with no DM Forward To lists at once.
const FORWARD_PEOPLE: usize = 8;

impl AppState {
    /// The Discord friends Forward To offers that have no DM listed, by
    /// `discord::person_target`: those its search finds, and those chosen.
    pub fn forward_people(&self) -> Vec<&chat::Friend> {
        let Some(forwarding) = &self.forwarding else {
            return vec![];
        };
        if Network::of(&forwarding.room) != Network::Discord || self.preview {
            return vec![];
        }
        let query = forwarding.query.trim().to_lowercase();
        self.friends
            .iter()
            .filter(|friend| {
                !self
                    .rooms
                    .iter()
                    .any(|room| room.direct && room.person.as_deref() == Some(friend.id.as_str()))
            })
            .filter(|friend| {
                forwarding
                    .chosen
                    .contains(&discord::person_target(&friend.id))
                    || (!query.is_empty() && friend.name.to_lowercase().contains(&query))
            })
            .take(FORWARD_PEOPLE)
            .collect()
    }

    /// The friend a [`discord::person_target`] names, by name.
    pub(super) fn forward_person_name(&self, target: &str) -> Option<String> {
        let user = discord::target_person(target)?;
        self.friends
            .iter()
            .find(|friend| friend.id == user)
            .map(|friend| format!("@{}", friend.name))
    }
}
