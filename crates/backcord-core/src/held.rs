//! What BACKCORD's memory is taken by, for DevTools' memory table and the
//! log's `memory:` lines: the core's part of it, over the rows and tallies
//! of [`backcord_discord::held`]. The pictures and frames alive are counted
//! as they're made and go, whoever holds them, so those no cache knows of
//! show too; everything else is worked out when asked for. What Windows
//! says of the process is in `process_memory.rs`.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
};

pub use backcord_discord::held::*;

use crate::chat::ChatMessage;

/// The pixels of every decoded picture alive (`chat::Pixels`).
pub static PICTURES: Tally = Tally::new();
/// The frames of cameras and videos alive, in the window's memory.
pub static FRAMES: Tally = Tally::new();
/// The soundboard's files the call keeps.
pub static SOUNDS: Tally = Tally::new();
/// The noise suppression networks loaded. What one takes isn't known: the
/// count says how many there are.
pub static NETWORKS: Tally = Tally::new();
/// The decoders of a call's cameras. What one takes isn't known, on the
/// graphics card above all: the count says how many there are.
pub static CAMERA_DECODERS: Tally = Tally::new();

/// Rows gathered from more than one thread: each adds its own when it gets
/// to it, and nobody waits for another.
#[derive(Clone, Default)]
pub struct Sheet(Arc<Mutex<Vec<Row>>>);

impl Sheet {
    pub fn add(&self, rows: Vec<Row>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(rows);
    }

    /// The rows added until now.
    pub fn take(&self) -> Vec<Row> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// About what a message as the window shows it takes: itself, its texts, and
/// room for what it carries, whose own texts aren't gone through. Its
/// previews' pixels are [`PICTURES`]'.
fn message(message: &ChatMessage) -> u64 {
    let texts: u64 = [
        &message.id,
        &message.item,
        &message.author,
        &message.sender,
        &message.body,
        &message.time,
    ]
    .into_iter()
    .chain(&message.avatar)
    .chain(&message.application_id)
    .chain(&message.history)
    .map(|words| text(words))
    .sum();
    let carried = size_of_val(&*message.reactions)
        + size_of_val(&*message.attachments)
        + size_of_val(&*message.embeds)
        + size_of_val(&*message.cards)
        + size_of_val(&*message.mentions)
        + size_of_val(&*message.emoji)
        + size_of_val(&*message.sounds);
    (size_of::<ChatMessage>() + carried) as u64 + texts
}

/// The messages of the timelines kept, each once however many hold it. It
/// goes through thousands: not for the window's thread.
pub fn messages(timelines: &[Arc<Vec<Arc<ChatMessage>>>]) -> Row {
    let mut seen = HashSet::new();
    let bytes = timelines
        .iter()
        .flat_map(|timeline| timeline.iter())
        .filter(|kept| seen.insert(Arc::as_ptr(kept)))
        .map(|kept| message(kept))
        .sum();
    Row::new("Chat", "Messages as shown", bytes, seen.len())
}

/// What's held by nobody in particular: the pictures and frames alive, a
/// call's sound, the replay, the logs.
pub fn everywhere() -> Vec<Row> {
    let mut rows = vec![
        PICTURES.row("Pictures", "Decoded pictures"),
        FRAMES.row("Pictures", "Video frames"),
    ];
    #[cfg(feature = "discord")]
    {
        let (spare, frames) = crate::discord_audio::spare_held();
        let (replay, replayed) = crate::clips::held();
        let (log, logged) = crate::message_log::held();
        let (gifs, gif_files) = crate::gif_files::held();
        rows.extend([
            Row::new("Pictures", "Files of GIFs searched", gifs, gif_files),
            Row::new("Call", "Sound frames to use again", spare, frames),
            SOUNDS.row("Call", "Soundboard files"),
            Row {
                bytes: None,
                ..NETWORKS.row("Call", "Noise suppression networks")
            },
            Row::new("Call", "Replay kept for clips", replay, replayed),
            VOICES.row("Call", "Voices with their decoders"),
            CAMERA_PACKETS.row("Call", "Camera packets waiting for others"),
            CAMERA_FRAMES.row("Call", "Camera frames waiting to be decoded"),
            Row {
                bytes: None,
                ..CAMERA_DECODERS.row("Call", "Camera decoders")
            },
            Row::new("Logs", "Message Logger", log, logged),
        ]);
    }
    rows.push(Row::sum(
        "Logs",
        "DevTools' payloads",
        backcord_discord::devtools::held() as u64,
    ));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(body: &str) -> Arc<ChatMessage> {
        Arc::new(ChatMessage {
            body: body.to_owned(),
            ..ChatMessage::default()
        })
    }

    #[test]
    fn a_message_two_timelines_hold_counts_once() {
        let (one, other) = (said("one"), said(&"x".repeat(5000)));
        let alone = messages(&[Arc::new(vec![one.clone(), other.clone()])]);
        assert_eq!(alone.count, Some(2));
        assert!(alone.bytes > Some(5000 + 2 * size_of::<ChatMessage>() as u64));
        let both = messages(&[
            Arc::new(vec![one.clone(), other.clone()]),
            Arc::new(vec![other]),
            Arc::new(vec![one]),
        ]);
        assert_eq!(both, alone);
    }

    /// Of what a call holds, only what's known to be bytes counts as named:
    /// the decoders are told by their number.
    #[cfg(feature = "discord")]
    #[test]
    fn a_calls_voices_and_cameras_have_their_rows() {
        let _decoder = CAMERA_DECODERS.hold(0);
        let rows = everywhere();
        let row = |name: &str| {
            let mut found = rows.iter().filter(|row| row.name == name);
            let row = found.next().expect(name);
            assert!(found.next().is_none(), "{name} twice");
            assert_eq!(row.area, "Call");
            assert!(!row.part, "{name}");
            row
        };
        for name in [
            "Voices with their decoders",
            "Camera packets waiting for others",
            "Camera frames waiting to be decoded",
        ] {
            assert!(row(name).bytes.is_some(), "{name}");
        }
        let decoders = row("Camera decoders");
        assert_eq!(decoders.bytes, None);
        assert!(decoders.count >= Some(1));
    }

    #[test]
    fn rows_from_other_threads_come_together() {
        let sheet = Sheet::default();
        let other = sheet.clone();
        std::thread::spawn(move || other.add(vec![Row::new("Test", "Other", 2, 1)]))
            .join()
            .expect("the thread");
        sheet.add(vec![Row::new("Test", "Own", 1, 1)]);
        assert_eq!(named(&sheet.take()), 3);
        assert!(sheet.take().is_empty());
    }
}
