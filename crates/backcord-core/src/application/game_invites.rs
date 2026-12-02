//! Rich Presence invites: what joining one's game came to.

use super::*;

/// The most invites whose cards remember they were joined.
const JOINED: usize = 32;

impl Application {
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
