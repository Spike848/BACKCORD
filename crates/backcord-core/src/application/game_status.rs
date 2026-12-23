//! Status while playing, as Vencord's AutoDNDWhilePlaying does it: once a
//! game plays (one game detection found, or one a program says over Rich
//! Presence, unless Ignore Activities keeps it off; the Custom Activity
//! alone isn't one), the account's status goes to the one chosen, Do Not
//! Disturb unless another is; once no game plays, it goes back to the one
//! before, for as long as that one was still to last, unless it was
//! changed meanwhile. A status already the one chosen, or Invisible, is
//! left as it is. A game is known only while the account shares it
//! (Settings' Game Activity), so that switch turns this off too.

use super::{Application, Command, DiscordCommand, Effect};

/// Where status while playing stands.
#[derive(Debug, Default)]
pub(super) enum GameStatus {
    /// No game plays, or none since it was turned on.
    #[default]
    Idle,
    /// A game plays, and the status went from `before` to `set`, the one
    /// chosen then: the option may change, or go, before the game ends.
    /// `until` is when `before` was to end, in ms, if ever.
    Set {
        before: String,
        until: Option<u64>,
        set: String,
    },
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
                    effect = Some(set_status(chosen, None));
                    GameStatus::Set {
                        before: presence,
                        until: self.state.discord_status_until,
                        set: chosen.to_owned(),
                    }
                }
            },
            (GameStatus::Set { before, until, set }, false) => {
                // Changed by hand meanwhile: that one stays.
                if set == presence {
                    // One whose time ran out during the game is over, and
                    // Online follows, as when Discord's ends.
                    let over = until.is_some_and(|until| until <= crate::clock::now_ms());
                    effect = Some(if over {
                        set_status("online", None)
                    } else {
                        set_status(&before, until)
                    });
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

fn set_status(status: &str, until: Option<u64>) -> Effect {
    Effect::Backend(Command::Discord(DiscordCommand::SetStatus(
        status.to_owned(),
        until,
    )))
}
