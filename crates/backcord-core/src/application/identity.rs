//! Identity in the window (see `crate::identity`): its dialog asks for a
//! random identity, with the password when the username changes too.

use super::*;
use crate::identity::{IdentityAnswer, IdentityAsk};

/// What's done in Identity's dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityInput {
    /// A new random identity; with the password, a new username too.
    Randomize {
        password: String,
    },
    Dismiss,
}

impl Application {
    pub(super) fn identity_input(&mut self, input: IdentityInput) -> Vec<Effect> {
        match input {
            IdentityInput::Randomize { password } => {
                if self.state.identity.busy || self.state.preview || !self.state.discord_linked {
                    return vec![];
                }
                self.state.identity.busy = true;
                self.state.identity.last = None;
                let password = (!password.is_empty()).then_some(password);
                vec![Effect::Backend(Command::Discord(DiscordCommand::Identity(
                    IdentityAsk::Randomize { password },
                )))]
            }
            IdentityInput::Dismiss => {
                self.state.identity.last = None;
                vec![]
            }
        }
    }

    pub(super) fn identity_answered(&mut self, answer: IdentityAnswer) -> Vec<Effect> {
        let IdentityAnswer::Done(result) = answer;
        self.state.identity.busy = false;
        self.state.identity.last = Some(result);
        vec![]
    }
}
