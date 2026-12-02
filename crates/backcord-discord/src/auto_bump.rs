//! Auto-bump, an Extra Feature: DISBOARD's `/bump` sent as this account in
//! a channel it chose, as Discord's client sends an app's command (see
//! [`crate::interactions`]), and what DISBOARD answers read back. When to
//! send it is the core's (`backcord_core::discord_text`'s auto-bump); this
//! has the command and the reading of its answer.

use std::{sync::Arc, time::Duration};

use crate::commands::Command;

/// DISBOARD's application id, whose `/bump` is sent.
pub const DISBOARD: &str = "302050872383242240";
/// The command's name.
pub const BUMP: &str = "bump";
/// How long DISBOARD makes a server wait between bumps.
pub const EVERY: Duration = Duration::from_secs(2 * 60 * 60);
/// When to try again after an answer that says it's too early without
/// saying how long, or after a bump that failed.
pub const RETRY: Duration = Duration::from_secs(30 * 60);
/// How long to wait for DISBOARD's answer, past Discord's word that the
/// command reached it: a deferred answer takes a while to fill in.
pub const ANSWER_WAIT: Duration = Duration::from_secs(30);

/// Why a channel can't be bumped from, for the person.
pub const NO_CHANNEL: &str = "No server channel you can see has this ID.";
pub const NO_DISBOARD: &str = "DISBOARD isn't in this channel's server.";
pub const NOT_ALLOWED: &str = "You may not use DISBOARD's /bump in this channel.";
pub const NOT_CONNECTED: &str = "Discord isn't connected.";
pub const NO_ANSWER: &str = "DISBOARD didn't answer.";

/// The channel id `text` holds, spaces around it apart: a snowflake, 17 to
/// 20 digits. None for anything else.
pub fn channel_id(text: &str) -> Option<&str> {
    let id = text.trim();
    ((17..=20).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())).then_some(id)
}

/// What came of a bump, or of checking that it can be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// DISBOARD bumped the server.
    Bumped,
    /// DISBOARD says it's too early, and how long is left when it could be
    /// read.
    TooEarly(Option<Duration>),
    /// DISBOARD answered something else, as it wrote it.
    Answered(String),
    /// It can't be sent from this channel, and won't be until the setting
    /// changes: why, for the person.
    Unusable(&'static str),
    /// It wasn't sent, or wasn't answered: why, for the person.
    Failed(String),
}

/// Where a bump goes: the channel's server and DISBOARD's `/bump` there,
/// as the server's command index gives it.
#[derive(Clone, Debug)]
pub struct Target {
    pub guild: String,
    pub command: Arc<Command>,
}

/// What DISBOARD's answer means, from its text: its content and its
/// embeds' titles and descriptions.
pub fn read(text: &str) -> Outcome {
    let lower = text.to_lowercase();
    if lower.contains("bump done") {
        return Outcome::Bumped;
    }
    if let Some(left) = wait_in(&lower) {
        return Outcome::TooEarly(Some(left));
    }
    if lower.contains("please wait") || lower.contains("wait another") {
        return Outcome::TooEarly(None);
    }
    Outcome::Answered(text.trim().to_owned())
}

/// How long DISBOARD says is left, as "Please wait another 87 minutes"
/// says it: each number followed by hours, minutes or seconds, in English
/// or Italian, added up. None when no such number is in it.
pub fn wait_in(text: &str) -> Option<Duration> {
    // Runs of digits and of letters, apart: "1h 23m" and "1h23m" alike.
    let mut runs: Vec<&str> = Vec::new();
    let mut start = None;
    let kind = |c: char| {
        if c.is_ascii_digit() {
            1
        } else if c.is_alphabetic() {
            2
        } else {
            0
        }
    };
    let mut last = 0;
    for (at, c) in text.char_indices() {
        let now = kind(c);
        if now != last {
            if let Some(from) = start.take()
                && last != 0
            {
                runs.push(&text[from..at]);
            }
            if now != 0 {
                start = Some(at);
            }
            last = now;
        }
    }
    if let Some(from) = start
        && last != 0
    {
        runs.push(&text[from..]);
    }
    let mut seconds = 0u64;
    let mut found = false;
    for pair in runs.windows(2) {
        let Ok(number) = pair[0].parse::<u64>() else {
            continue;
        };
        let unit = pair[1].to_lowercase();
        let each = match unit.as_str() {
            "h" | "hr" | "hrs" | "hour" | "hours" | "ora" | "ore" => 3600,
            "m" | "min" | "mins" | "minute" | "minutes" | "minuto" | "minuti" => 60,
            "s" | "sec" | "secs" | "second" | "seconds" | "secondo" | "secondi" => 1,
            _ => continue,
        };
        seconds = seconds.saturating_add(number.saturating_mul(each));
        found = true;
    }
    (found && seconds > 0).then(|| Duration::from_secs(seconds))
}

/// The text of DISBOARD's answer to read: its content, then each embed's
/// title and description.
pub fn answer_text(message: &crate::message::Message) -> String {
    let mut text = message.content.clone();
    for embed in &message.embeds {
        for part in [&embed.title, &embed.description].into_iter().flatten() {
            text.push('\n');
            text.push_str(part);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_snowflake_is_a_channel_id() {
        assert_eq!(
            channel_id(" 1400000000000000102 "),
            Some("1400000000000000102")
        );
        assert_eq!(channel_id("12345"), None);
        assert_eq!(channel_id("#general"), None);
        assert_eq!(channel_id("<#1400000000000000102>"), None);
        assert_eq!(channel_id(""), None);
    }

    #[test]
    fn a_bump_done_is_read_as_bumped() {
        assert_eq!(
            read("Bump done! :thumbsup:\nCheck it out [on DISBOARD](https://disboard.org/)."),
            Outcome::Bumped
        );
    }

    #[test]
    fn too_early_says_how_long_is_left() {
        assert_eq!(
            read(
                "<@1234567890123456>, Please wait another 87 minutes until the server can be bumped"
            ),
            Outcome::TooEarly(Some(Duration::from_secs(87 * 60)))
        );
        assert_eq!(
            wait_in("please wait another 1h 23m"),
            Some(Duration::from_secs(3600 + 23 * 60))
        );
        assert_eq!(
            wait_in("attendi ancora 5 minuti"),
            Some(Duration::from_secs(300))
        );
        // A mention's digits are no time.
        assert_eq!(wait_in("<@123> please wait"), None);
        assert_eq!(read("Please wait a moment"), Outcome::TooEarly(None));
    }

    #[test]
    fn anything_else_is_kept_as_written() {
        assert_eq!(
            read(" This server isn't on DISBOARD. "),
            Outcome::Answered("This server isn't on DISBOARD.".into())
        );
    }
}
