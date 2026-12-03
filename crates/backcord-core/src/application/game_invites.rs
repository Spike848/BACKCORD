//! Rich Presence invites: what joining one's game came to, and what
//! listening along came to.

use super::*;

/// The most invites whose cards remember they were joined.
const JOINED: usize = 32;

impl Application {
    /// Whether the open conversation may be invited to listen along: a
    /// Discord DM or channel this account may write in, while its Spotify
    /// plays, as Discord's "Invite to Listen Along" is offered.
    pub fn can_invite_to_listen_along(&self) -> bool {
        self.state.spotify.as_ref().is_some_and(|now| now.playing)
            && self.state.conversation_that(|_| true).is_some_and(|room| {
                room.network == Network::Discord
                    && self.state.discord_online
                    && self.state.forum().is_none()
                    && self.state.can_write_in(&room.id)
            })
    }

    /// What Listen Along came to, in Discord's words where it has them.
    pub(super) fn listened_along(
        &mut self,
        message: Option<String>,
        result: Result<crate::chat::ListenAlong, String>,
    ) {
        use crate::chat::ListenAlong;
        let notice = match result {
            Ok(ListenAlong::Playing) => {
                if let Some(message) = message {
                    let joined = &mut self.state.joined_games;
                    if !joined.contains(&message) {
                        if joined.len() >= JOINED {
                            joined.remove(0);
                        }
                        joined.push(message);
                    }
                }
                return;
            }
            Ok(ListenAlong::Already) => "You're already along for this ride.".to_owned(),
            Ok(ListenAlong::Yourself) => "Listen along with someone else, not yourself.".into(),
            Ok(ListenAlong::Premium) => "Sorry pal, looks like you aren't a Spotify Premium \
                member! Premium members are able to listen along with other Spotify listeners."
                .into(),
            Ok(ListenAlong::NoDevice) => {
                "Open Spotify on a device first, then try to listen along again.".into()
            }
            Ok(ListenAlong::NoSpotify) => {
                "Connect a Spotify account to listen along. Spotify did not answer.".into()
            }
            Ok(ListenAlong::Refused) => "Spotify wouldn't play it.".into(),
            Ok(ListenAlong::Ended) => "They aren't listening to Spotify any more.".into(),
            Err(error) => format!("Couldn't listen along: {error}"),
        };
        self.state.notice = Some(notice);
    }

    pub(super) fn game_joined(
        &mut self,
        invite: &crate::chat::GameInvite,
        result: Result<crate::chat::GameJoin, String>,
    ) {
        use crate::chat::GameJoin;
        match result {
            Ok(GameJoin::Joined) => {
                let joined = &mut self.state.joined_games;
                if !joined.contains(&invite.message) {
                    if joined.len() >= JOINED {
                        joined.remove(0);
                    }
                    joined.push(invite.message.clone());
                }
            }
            Ok(GameJoin::Ended) => self.state.notice = Some("Game has ended.".into()),
            Ok(GameJoin::NotRunning) => {
                self.state.notice = Some(format!("{} is not detected", invite.name));
            }
            Err(error) => self.state.notice = Some(format!("Couldn't join the game: {error}")),
        }
    }
}
