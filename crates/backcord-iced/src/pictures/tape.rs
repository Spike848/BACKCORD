//! A pass of a moving picture's frames as drawn, kept small: each frame as
//! the pixels that changed since the one before. A picture that loops is
//! decoded and fitted for its first pass alone, and the later ones cost a
//! copy each ([`super::decoding`]): a decoration or a name plate, mostly
//! see-through or still, comes to a small part of its frames' bytes.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The most bytes one picture's tape takes; one with more decodes each pass.
const MOST: usize = 4 * 1024 * 1024;
/// The most all of them take together.
const ROOM: usize = 48 * 1024 * 1024;
/// Unchanged pixels between two changed ones that are kept with them, as
/// starting another run takes as many bytes.
const GAP: usize = 2;

/// The bytes all tapes take now.
static TAPED: AtomicUsize = AtomicUsize::new(0);

/// A tape's part of [`ROOM`], given back as it drops.
struct Held(usize);

impl Held {
    /// Takes `bytes` more; whether there was room.
    fn grow(&mut self, bytes: usize) -> bool {
        if self.0 + bytes > MOST {
            return false;
        }
        if TAPED.fetch_add(bytes, Ordering::Relaxed) + bytes > ROOM {
            TAPED.fetch_sub(bytes, Ordering::Relaxed);
            return false;
        }
        self.0 += bytes;
        true
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        TAPED.fetch_sub(self.0, Ordering::Relaxed);
    }
}

pub(super) struct Tape {
    frames: Vec<Box<[u8]>>,
    /// The frame it's at, whole.
    now: Vec<u8>,
    /// The next frame's place, as it plays.
    at: usize,
    held: Held,
}

impl Tape {
    /// An empty one, of frames of `bytes` each.
    pub(super) fn new(bytes: usize) -> Self {
        Self {
            frames: Vec::new(),
            now: vec![0; bytes],
            at: 0,
            held: Held(0),
        }
    }

    /// Keeps `frame` after those before it; whether there was room.
    pub(super) fn record(&mut self, frame: &[u8]) -> bool {
        if frame.len() != self.now.len() {
            return false;
        }
        let changed = pack(&self.now, frame);
        if !self.held.grow(changed.len()) {
            return false;
        }
        self.now.copy_from_slice(frame);
        self.frames.push(changed.into_boxed_slice());
        true
    }

    /// Back before its first frame.
    pub(super) fn rewind(&mut self) {
        self.at = 0;
        self.now.fill(0);
    }

    /// Goes on to its next frame; false at its end.
    pub(super) fn advance(&mut self) -> bool {
        let Some(changed) = self.frames.get(self.at) else {
            return false;
        };
        unpack(changed, &mut self.now);
        self.at += 1;
        true
    }

    /// The frame it's at.
    pub(super) fn frame(&self) -> Vec<u8> {
        self.now.clone()
    }

    /// The bytes it takes.
    pub(super) fn bytes(&self) -> usize {
        self.held.0 + self.now.len()
    }
}

/// What turns `before` into `after`, of the same length: runs of pixels,
/// each after how many it leaves as they are and how many it has.
fn pack(before: &[u8], after: &[u8]) -> Vec<u8> {
    let pixels = after.len() / 4;
    let same = |at: usize| before[at * 4..at * 4 + 4] == after[at * 4..at * 4 + 4];
    let mut packed = Vec::new();
    let mut at = 0;
    loop {
        let start = at;
        while at < pixels && same(at) {
            at += 1;
        }
        if at == pixels {
            return packed;
        }
        let from = at;
        // Just past the last changed pixel.
        let mut end = at + 1;
        at = end;
        while at < pixels && at - end <= GAP {
            if !same(at) {
                end = at + 1;
            }
            at += 1;
        }
        at = end;
        packed.extend_from_slice(&((from - start) as u32).to_le_bytes());
        packed.extend_from_slice(&((end - from) as u32).to_le_bytes());
        packed.extend_from_slice(&after[from * 4..end * 4]);
    }
}

/// Turns the frame before into the one `packed` was made for.
fn unpack(mut packed: &[u8], frame: &mut [u8]) {
    let mut at = 0;
    while let Some((&[a, b, c, d, e, f, g, h], rest)) = packed.split_first_chunk::<8>() {
        at += u32::from_le_bytes([a, b, c, d]) as usize * 4;
        let bytes = u32::from_le_bytes([e, f, g, h]) as usize * 4;
        frame[at..at + bytes].copy_from_slice(&rest[..bytes]);
        at += bytes;
        packed = &rest[bytes..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of 40 pixels, all `ground` but those given.
    fn frame(ground: u8, changed: &[(usize, u8)]) -> Vec<u8> {
        let mut frame = vec![ground; 160];
        for (at, value) in changed {
            frame[at * 4..at * 4 + 4].fill(*value);
        }
        frame
    }

    #[test]
    fn a_tape_plays_the_very_frames_it_was_given_pass_after_pass() {
        let frames = [
            frame(0, &[(3, 9), (39, 1)]),
            frame(0, &[(3, 9), (39, 1)]),
            frame(7, &[(0, 1), (2, 1), (5, 1), (20, 4)]),
            frame(7, &[]),
        ];
        let mut tape = Tape::new(160);
        for frame in &frames {
            assert!(tape.record(frame));
        }
        for _ in 0..2 {
            tape.rewind();
            for frame in &frames {
                assert!(tape.advance());
                assert_eq!(tape.frame(), *frame);
            }
            assert!(!tape.advance(), "its end");
        }
    }

    #[test]
    fn a_still_part_takes_no_room() {
        let one = frame(7, &[]);
        assert!(pack(&one, &one).is_empty());
        // One pixel, and what says where it goes.
        assert_eq!(pack(&one, &frame(7, &[(30, 1)])).len(), 12);
    }

    #[test]
    fn a_tape_past_its_room_says_so() {
        let mut tape = Tape::new(MOST + 4);
        assert!(!tape.record(&vec![1; MOST + 4]));
        assert!(!tape.record(&[1; 4]), "nor a frame of another size");
    }
}
