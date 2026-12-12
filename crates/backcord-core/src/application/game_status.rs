//! Status while playing, as Vencord's AutoDNDWhilePlaying does it: once a
//! game plays (one game detection found, or one a program says over Rich
//! Presence, unless Ignore Activities keeps it off; the Custom Activity
//! alone isn't one), the account's status goes to the one chosen, Do Not
//! Disturb unless another is; once no game plays, it goes back to the one
//! before, unless it was changed meanwhile. A status already the one
//! chosen, or Invisible, is left as it is. A game is known only while the
//! account shares it (Settings' Game Activity), so that switch turns this
//! off too.

use super::{Application, Command, DiscordCommand, Effect};

/// Where status while playing stands.
#[derive(Debug, Default)]
pub(super) enum GameStatus {
    /// No game plays, or none since it was turned on.
    #[default]
    Idle,
    /// A game plays, and the status went from `before` to `set`, the one
    /// chosen then: the option may change, or go, before the game ends.
    Set { before: String, set: String },
    /// A game plays, and the status was left as it was.
    Left,
}

impl Application {
    /// The status change the game played calls for, if any: the one chosen
    /// as one starts, the one from before once none plays. Asked with each
    /// snapshot and as the setting changes; nothing while the account isn't
    /// online.
    pub(super) fn follow_game(&mut self) -> Option<Effect> {
        if self.state.preview || !self.state.discord_online {
            return None;
        }
        let presence = self.state.discord_presence.clone()?;
        #[cfg(feature = "discord")]
        let playing = self
            .discord
            .as_deref()
            .is_some_and(|snapshot| snapshot.game_running);
        #[cfg(not(feature = "discord"))]
        let playing = false;
        let mut effect = None;
        self.game_status = match (std::mem::take(&mut self.game_status), playing) {
            (GameStatus::Idle, true) => match self.state.status_while_playing.as_deref() {
                None => GameStatus::Idle,
                Some(chosen) if presence == chosen || presence == "invisible" => GameStatus::Left,
                Some(chosen) => {
                    effect = Some(set_status(chosen));
                    GameStatus::Set {
                        before: presence,
                        set: chosen.to_owned(),
                    }
                }
            },
            (GameStatus::Set { before, set }, false) => {
                // Changed by hand meanwhile: that one stays.
                if set == presence {
                    effect = Some(set_status(&before));
                }
                GameStatus::Idle
            }
            (GameStatus::Left, false) => GameStatus::Idle,
            (state, _) => state,
        };
        effect
    }
}

/// The statuses it may set.
pub const STATUSES_WHILE_PLAYING: [&str; 3] = ["dnd", "idle", "invisible"];

fn set_status(status: &str) -> Effect {
    Effect::Backend(Command::Discord(DiscordCommand::SetStatus(
        status.to_owned(),
        None,
    )))
}
