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

/// The status a game's took the place of, kept on disk while it does: with
/// BACKCORD closed during the game, it comes back at the next start.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GameBefore {
    /// Whose, by Discord user id.
    pub account: String,
    /// The status from before, and when it was to end, in ms, if ever.
    pub before: String,
    pub until: Option<u64>,
    /// The one set for the game.
    pub set: String,
}

/// Where status while playing stands.
#[derive(Debug, Default)]
pub(super) enum GameStatus {
    /// No game plays, or none since it was turned on.
    #[default]
    Idle,
    /// A game plays, and the status went from `before` to `set`, the one
    /// chosen then: the option may change, or go, before the game ends.
    Set(GameBefore),
    /// A game plays, and the status was left as it was.
    Left,
}

impl Application {
    /// The status a game's took the place of, while it does: what the
    /// window keeps on disk, for [`super::Action::GameBefore`] to give back.
    pub fn game_before(&self) -> Option<&GameBefore> {
        match &self.game_status {
            GameStatus::Set(before) => Some(before),
            _ => self.game_kept.as_ref(),
        }
    }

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
        // One left by the last run, or as the account was left before.
        let user = self.state.discord_user.as_deref();
        if matches!(self.game_status, GameStatus::Idle)
            && let Some(kept) = self
                .game_kept
                .take_if(|kept| Some(kept.account.as_str()) == user)
        {
            self.game_status = GameStatus::Set(kept);
        }
        let account = user.unwrap_or_default().to_owned();
        let mut effect = None;
        self.game_status = match (std::mem::take(&mut self.game_status), playing) {
            (GameStatus::Idle, true) => match self.state.status_while_playing.as_deref() {
                None => GameStatus::Idle,
                Some(chosen) if presence == chosen || presence == "invisible" => GameStatus::Left,
                Some(chosen) => {
                    effect = Some(set_status(chosen, None));
                    GameStatus::Set(GameBefore {
                        account,
                        before: presence,
                        until: self.state.discord_status_until,
                        set: chosen.to_owned(),
                    })
                }
            },
            (
                GameStatus::Set(GameBefore {
                    before, until, set, ..
                }),
                false,
            ) => {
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
