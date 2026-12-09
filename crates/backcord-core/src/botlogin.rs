//! Bot Accounts: a bot's token as an account beside the people's (see
//! `backcord_discord::botlogin`). The window adds one from Switch Accounts,
//! marks the bots there, and hides what only a person's account has while
//! BACKCORD runs as one.

pub use backcord_discord::botlogin::{active, is_bot_account, missing_intents, take_notice};

use crate::activity_host::on_runtime;

/// Checks a bot's `token` with Discord and keeps it as a saved account,
/// to switch to from Switch Accounts; says how it went.
pub async fn add(token: String) -> Result<String, String> {
    on_runtime(async move {
        let name = backcord_discord::botlogin::add(&token)
            .await
            .map_err(|error| error.to_string())?;
        Ok(format!("Added the bot {name}: pick it in Switch Accounts."))
    })
    .await
}
