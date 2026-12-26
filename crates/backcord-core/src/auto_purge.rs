//! Solo media and Solo testo, two plug-ins in Settings › Plugins, each off
//! until turned on: in a chat asked for, a run every so often deletes the
//! messages that don't fit what it keeps. Solo media keeps the messages
//! with media and deletes those of words alone; Solo testo keeps words and
//! deletes the messages with media. What counts as media, and which
//! messages a run may delete, is `backcord_discord::purge_kind`'s: a
//! message with words and media counts as media.
//!
//! A chat's menu turns one on for that chat with how often it runs, and
//! offers Stop while it's on; one chat runs one of them at a time, and
//! choosing the other stops the first. The first run reads the chat's whole
//! history, the next ones only what came after the newest message the last
//! whole run read. The window keeps the chats asked for in `layout.json`,
//! so they go on after a restart.

use serde::{Deserialize, Serialize};

/// What a chat keeps: Solo media, or Solo testo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PurgeMode {
    MediaOnly,
    TextOnly,
}

impl PurgeMode {
    pub const ALL: [PurgeMode; 2] = [PurgeMode::MediaOnly, PurgeMode::TextOnly];

    /// Its name, as the plug-in's card has it.
    pub fn name(self) -> &'static str {
        match self {
            PurgeMode::MediaOnly => "Media Only",
            PurgeMode::TextOnly => "Text Only",
        }
    }

    /// The other one.
    pub fn other(self) -> PurgeMode {
        match self {
            PurgeMode::MediaOnly => PurgeMode::TextOnly,
            PurgeMode::TextOnly => PurgeMode::MediaOnly,
        }
    }
}

/// How often a chat's menu offers to run, in minutes: 1, 5, 15 and 30
/// minutes, an hour, six hours and a day.
pub const EVERY: [u32; 7] = [1, 5, 15, 30, 60, 360, 1440];
/// The longest a custom time may be: a week, in minutes.
pub const MOST_MINUTES: u32 = 7 * 24 * 60;

/// A custom time as written, in whole minutes from 1 to [`MOST_MINUTES`].
pub fn minutes(written: &str) -> Option<u32> {
    written
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|minutes| (1..=MOST_MINUTES).contains(minutes))
}

/// How far back the clock goes, in milliseconds, before it was put back
/// rather than kept in step.
const CLOCK_STEP: u64 = 30_000;

/// One chat Solo media or Solo testo runs in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoPurgeChat {
    /// The chat's room id: a Discord channel, thread, DM or group.
    pub room: String,
    /// The Discord account that asked for it, by its id: it runs with that
    /// one's login alone. None for a chat kept from before accounts were
    /// told apart, which waits until it's started again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// Its name as it was asked for, for the notices.
    #[serde(default)]
    pub name: String,
    pub mode: PurgeMode,
    /// How often it runs, in minutes.
    pub every_min: u32,
    /// The newest message the last whole run read: the next reads only
    /// those after it. None until a first run read the whole history.
    #[serde(default)]
    pub newest: Option<String>,
    /// When the next run is due, in Unix milliseconds; the first is due at
    /// once.
    #[serde(skip)]
    pub next_ms: u64,
    /// A run is going on, and how many it deleted so far.
    #[serde(skip)]
    pub running: bool,
    #[serde(skip)]
    pub deleted: u32,
}

impl AutoPurgeChat {
    /// How often it runs, in milliseconds.
    pub fn every_ms(&self) -> u64 {
        u64::from(self.every_min.clamp(1, MOST_MINUTES)) * 60_000
    }

    /// Whether it runs while `user` is the account connected.
    pub fn runs_for(&self, user: Option<&str>) -> bool {
        self.user.is_some() && self.user.as_deref() == user
    }

    /// With the clock before this, in Unix milliseconds, it was put back
    /// since the last run: the next is further off than one ever is.
    pub fn put_back_before(&self) -> u64 {
        self.next_ms.saturating_sub(self.every_ms() + CLOCK_STEP)
    }

    /// Whether a run is due at `now`, or the clock was put back since the
    /// last, which would keep the next waiting as much longer.
    pub fn due(&self, now: u64) -> bool {
        !self.running && (now >= self.next_ms || now < self.put_back_before())
    }
}

/// How a run goes, as the backend tells it: how many it deleted so far,
/// and once it `ended`, the newest message it read, whether it read all
/// it was to read, and why it stopped early, if it did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunReport {
    pub deleted: u32,
    pub ended: bool,
    pub newest: Option<String>,
    pub whole: bool,
    pub error: Option<String>,
}

/// The chats asked for, and how each plug-in is set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoPurges {
    pub chats: Vec<AutoPurgeChat>,
    pub media_only: bool,
    pub text_only: bool,
    /// "Others' too where I may": others' messages are deleted where this
    /// account may manage messages, for each plug-in.
    pub media_others: bool,
    pub text_others: bool,
    /// Counted up each time what the window keeps of the chats changes.
    pub version: u64,
}

impl AutoPurges {
    /// Whether the plug-in for `mode` is on.
    pub fn on(&self, mode: PurgeMode) -> bool {
        match mode {
            PurgeMode::MediaOnly => self.media_only,
            PurgeMode::TextOnly => self.text_only,
        }
    }

    /// Whether `mode` deletes others' messages where it may.
    pub fn others(&self, mode: PurgeMode) -> bool {
        match mode {
            PurgeMode::MediaOnly => self.media_others,
            PurgeMode::TextOnly => self.text_others,
        }
    }

    /// The chat `room`, if one of them runs there.
    pub fn of(&self, room: &str) -> Option<&AutoPurgeChat> {
        self.chats.iter().find(|chat| chat.room == room)
    }

    /// The chat `room` while its plug-in is on: what its menu offers to
    /// stop and its header shows.
    pub fn active(&self, room: &str) -> Option<&AutoPurgeChat> {
        self.of(room).filter(|chat| self.on(chat.mode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_time_is_whole_minutes_up_to_a_week() {
        assert_eq!(minutes(" 45 "), Some(45));
        assert_eq!(minutes("0"), None);
        assert_eq!(minutes("1.5"), None);
        assert_eq!(minutes("10081"), None);
        assert_eq!(minutes("10080"), Some(MOST_MINUTES));
    }

    #[test]
    fn a_chat_is_due_at_once_then_every_so_often() {
        let mut chat = AutoPurgeChat {
            room: "discord:1:2".into(),
            user: None,
            name: String::new(),
            mode: PurgeMode::MediaOnly,
            every_min: 5,
            newest: None,
            next_ms: 0,
            running: false,
            deleted: 0,
        };
        assert!(chat.due(1));
        assert!(!chat.runs_for(None) && !chat.runs_for(Some("1")));
        chat.user = Some("1".into());
        assert!(chat.runs_for(Some("1")) && !chat.runs_for(Some("2")));
        chat.running = true;
        assert!(!chat.due(1));
        chat.running = false;
        chat.next_ms = 1 + chat.every_ms();
        assert!(!chat.due(300_000));
        assert!(chat.due(300_001));
    }

    /// Run two hours ahead and the clock then set right, a chat rested two
    /// hours too long.
    #[test]
    fn a_clock_put_back_does_not_hold_a_chat() {
        let now = 1_800_000_000_000;
        let mut chat: AutoPurgeChat =
            serde_json::from_str(r#"{"room":"discord:1:2","mode":"media_only","every_min":5}"#)
                .unwrap();
        assert_eq!(chat.put_back_before(), 0, "never run");
        chat.next_ms = now + chat.every_ms();
        assert!(!chat.due(now));
        assert!(!chat.due(now - CLOCK_STEP), "kept in step");
        assert!(chat.due(now - CLOCK_STEP - 1));
        assert!(chat.due(now - 7_200_000));
        chat.running = true;
        assert!(!chat.due(now - 7_200_000), "one at a time");
    }

    #[test]
    fn what_is_kept_on_disk_leaves_the_run_out() {
        let chat = AutoPurgeChat {
            room: "discord:1:2".into(),
            user: Some("7".into()),
            name: "general".into(),
            mode: PurgeMode::TextOnly,
            every_min: 60,
            newest: Some("9".into()),
            next_ms: 123,
            running: true,
            deleted: 4,
        };
        let kept = serde_json::to_string(&chat).unwrap();
        assert_eq!(
            kept,
            r#"{"room":"discord:1:2","user":"7","name":"general","mode":"text_only","every_min":60,"newest":"9"}"#
        );
        let read: AutoPurgeChat = serde_json::from_str(&kept).unwrap();
        assert_eq!(read.next_ms, 0);
        assert!(!read.running);
        assert_eq!(read.newest.as_deref(), Some("9"));
    }
}
