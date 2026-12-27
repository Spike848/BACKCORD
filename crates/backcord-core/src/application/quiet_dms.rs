//! Which DMs have gone quiet, for the window's folder of muted and quiet
//! chats. See "Rail and sidebar" in docs/client/navigation.md.

use std::collections::HashSet;

use super::*;

impl Application {
    /// The Discord DMs and groups with no message since `since`, in Unix
    /// milliseconds, by room id. One nobody ever wrote in counts from when
    /// it was made.
    pub fn dms_quiet_since(&self, since: u64) -> HashSet<String> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = self.discord.as_ref() {
            return snapshot
                .conversations
                .iter()
                .filter(|dm| {
                    let last = match dm.last_message {
                        0 => dm.id.parse().unwrap_or_default(),
                        last => last,
                    };
                    last > 0 && backcord_discord::message::snowflake_ms(&last.to_string()) < since
                })
                .map(|dm| crate::discord::room_id(backcord_discord::ready::PRIVATE, &dm.id))
                .collect();
        }
        let _ = since;
        HashSet::new()
    }
}
