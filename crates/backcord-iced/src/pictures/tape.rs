//! A pass of a moving picture's frames as drawn, kept small and whole: each
//! frame as the pixels that changed since the one before, each of those as
//! how little it differs from the one expected there ([`pack`]). A picture
//! that loops is decoded and fitted for its first pass alone, and the later
//! ones cost one light walk over their pixels each ([`super::decoding`]): a
//! decoration or a name plate, mostly see-through or still, comes to a small
//! part of its frames' bytes, and an avatar where all of it moves to about
//! a third to four fifths of them.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The most bytes one picture's tape takes; one with more decodes each pass.
const MOST: usize = 4 * 1024 * 1024;
/// The most all of them take together.
const ROOM: usize = 48 * 1024 * 1024;
/// After this many frames a pass is measured by those it has: one on its way
/// to more than twice [`MOST`] is given up there, rather than filled first.
const MEASURED: usize = 16;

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
    /// How many frames its pass has.
    pass: usize,
    held: Held,
}

impl Tape {
    /// An empty one, for a pass of `pass` frames of `bytes` each.
    pub(super) fn new(bytes: usize, pass: usize) -> Self {
        Self {
            pass,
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
        let changed = packed(&self.now, frame);
        if !self.held.grow(changed.len()) {
            return false;
        }
        self.now.copy_from_slice(frame);
        self.frames.push(changed.into_boxed_slice());
        self.frames.len() != MEASURED || self.held.0 / MEASURED * self.pass <= MOST * 2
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

/// What turns `before` into `after`, of the same length: nothing for the
/// same frame, else the shorter of the two ways to expect a pixel
/// ([`expected`]), said first.
fn packed(before: &[u8], after: &[u8]) -> Vec<u8> {
    if before == after {
        return Vec::new();
    }
    let beside = pack(before, after, false, usize::MAX).unwrap_or_default();
    pack(before, after, true, beside.len()).unwrap_or(beside)
}

/// The pixels a packed frame can name again, by [`slot`].
const SEEN: usize = 64;

// What a packed frame is made of: a byte says what comes next, by its two
// highest bits, or by all of them from `SAME` on. Below `NEAR`, it's the slot
// of one of the pixels seen.
/// Each colour within 2 of the one expected.
const NEAR: u8 = 0b0100_0000;
/// Green within 32 of it, and red and blue within 8 of how far green is.
const CLOSE: u8 = 0b1000_0000;
/// 1 to 32 pixels as they were in the frame before.
const SAME: u8 = 0b1100_0000;
/// More of them, up to [`MOST_SAME`], with another byte.
const LONG_SAME: u8 = SAME + 32;
/// 1 to 14 more of the pixel just before.
const RUN: u8 = SAME + 48;
/// Three colours as they are, as see-through as expected.
const COLOURS: u8 = 0xfe;
/// A whole pixel as it is.
const WHOLE: u8 = 0xff;

const MOST_SAME: usize = 32 + 4096;
const MOST_RUN: usize = 14;

/// The pixel at `at`, counted in pixels.
fn pixel(frame: &[u8], at: usize) -> [u8; 4] {
    let mut pixel = [0; 4];
    pixel.copy_from_slice(&frame[at * 4..at * 4 + 4]);
    pixel
}

/// Where a pixel is kept among those seen.
fn slot([a, b, c, d]: [u8; 4]) -> usize {
    (usize::from(a) * 3 + usize::from(b) * 5 + usize::from(c) * 7 + usize::from(d) * 11) % SEEN
}

/// The pixel expected after `last`: the same again, or with `moves`, as far
/// from `last` as the frame before was here (`was`) from the pixel before it
/// (`was_last`), which suits a part that only grows lighter or darker.
fn expected(moves: bool, last: [u8; 4], was: [u8; 4], was_last: [u8; 4]) -> [u8; 4] {
    if !moves {
        return last;
    }
    std::array::from_fn(|at| {
        let value = i16::from(last[at]) + i16::from(was[at]) - i16::from(was_last[at]);
        value.clamp(0, 255) as u8
    })
}

/// `after` as what differs from `before`, its first byte whether it
/// `moves` ([`expected`]); none once it takes `most` bytes.
fn pack(before: &[u8], after: &[u8], moves: bool, most: usize) -> Option<Vec<u8>> {
    let pixels = after.len() / 4;
    let mut out = vec![u8::from(moves)];
    let mut seen = [[0u8; 4]; SEEN];
    let (mut last, mut was_last) = ([0u8; 4], [0u8; 4]);
    let mut at = 0;
    while at < pixels {
        if out.len() >= most {
            return None;
        }
        let (now, was) = (pixel(after, at), pixel(before, at));
        if now == was {
            let mut run = 1;
            while run < MOST_SAME
                && at + run < pixels
                && pixel(after, at + run) == pixel(before, at + run)
            {
                run += 1;
            }
            if run <= 32 {
                out.push(SAME + (run - 1) as u8);
            } else {
                let more = run - 33;
                out.extend([LONG_SAME + (more >> 8) as u8, (more & 0xff) as u8]);
            }
            at += run;
            last = pixel(after, at - 1);
            was_last = last;
            continue;
        }
        if now == last {
            let mut run = 1;
            while run < MOST_RUN && at + run < pixels && pixel(after, at + run) == last {
                run += 1;
            }
            out.push(RUN + (run - 1) as u8);
            at += run;
            was_last = pixel(before, at - 1);
            continue;
        }
        let kept = slot(now);
        if seen[kept] == now {
            out.push(kept as u8);
        } else {
            seen[kept] = now;
            let from = expected(moves, last, was, was_last);
            // How far each colour is, round past 255 too.
            let [red, green, blue] = [0, 1, 2].map(|at| now[at].wrapping_sub(from[at]));
            let (red_by, blue_by) = (red.wrapping_sub(green), blue.wrapping_sub(green));
            let near = [red, green, blue].map(|by| by.wrapping_add(2));
            if now[3] != from[3] {
                out.push(WHOLE);
                out.extend(now);
            } else if near.iter().all(|by| *by < 4) {
                out.push(NEAR | (near[0] << 4) | (near[1] << 2) | near[2]);
            } else if green.wrapping_add(32) < 64
                && red_by.wrapping_add(8) < 16
                && blue_by.wrapping_add(8) < 16
            {
                out.push(CLOSE | green.wrapping_add(32));
                out.push((red_by.wrapping_add(8) << 4) | blue_by.wrapping_add(8));
            } else {
                out.push(COLOURS);
                out.extend(&now[..3]);
            }
        }
        (last, was_last) = (now, was);
        at += 1;
    }
    (out.len() < most).then_some(out)
}

/// Turns the frame before into the one `packed` was made for.
fn unpack(packed: &[u8], frame: &mut [u8]) {
    let mut bytes = packed.iter().copied();
    // An unchanged frame is packed as nothing.
    let Some(moves) = bytes.next().map(|moves| moves != 0) else {
        return;
    };
    let mut next = || bytes.next().unwrap_or_default();
    let pixels = frame.len() / 4;
    let mut seen = [[0u8; 4]; SEEN];
    let (mut last, mut was_last) = ([0u8; 4], [0u8; 4]);
    let mut at = 0;
    while at < pixels {
        let what = next();
        if (SAME..RUN).contains(&what) {
            at += if what < LONG_SAME {
                usize::from(what - SAME) + 1
            } else {
                ((usize::from(what - LONG_SAME) << 8) | usize::from(next())) + 33
            };
            last = pixel(frame, at - 1);
            was_last = last;
            continue;
        }
        if (RUN..COLOURS).contains(&what) {
            let run = usize::from(what - RUN) + 1;
            at += run;
            was_last = pixel(frame, at - 1);
            for pixel in frame[(at - run) * 4..at * 4].chunks_exact_mut(4) {
                pixel.copy_from_slice(&last);
            }
            continue;
        }
        let was = pixel(frame, at);
        let now = if what < NEAR {
            seen[usize::from(what)]
        } else {
            let from = expected(moves, last, was, was_last);
            let now = match what {
                WHOLE => [next(), next(), next(), next()],
                COLOURS => [next(), next(), next(), from[3]],
                CLOSE.. => {
                    let green = (what & 63).wrapping_sub(32);
                    let others = next();
                    let red = (others >> 4).wrapping_sub(8).wrapping_add(green);
                    let blue = (others & 15).wrapping_sub(8).wrapping_add(green);
                    moved(from, [red, green, blue])
                }
                _ => moved(
                    from,
                    [(what >> 4) & 3, (what >> 2) & 3, what & 3].map(|by| by.wrapping_sub(2)),
                ),
            };
            seen[slot(now)] = now;
            now
        };
        frame[at * 4..at * 4 + 4].copy_from_slice(&now);
        (last, was_last) = (now, was);
        at += 1;
    }
}

/// `from` with each colour moved by so much, as see-through.
fn moved(from: [u8; 4], by: [u8; 3]) -> [u8; 4] {
    [
        from[0].wrapping_add(by[0]),
        from[1].wrapping_add(by[1]),
        from[2].wrapping_add(by[2]),
        from[3],
    ]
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
        let mut tape = Tape::new(160, frames.len());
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

    /// Bytes with no order to them, always the same ones.
    fn noise(seed: u32, length: usize) -> Vec<u8> {
        let mut state = seed;
        (0..length)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            })
            .collect()
    }

    /// An avatar's frame, `side` across, where all of it moves softly.
    fn soft(at: usize, side: usize) -> Vec<u8> {
        (0..side * side)
            .flat_map(|pixel| {
                let (x, y) = (pixel % side, pixel / side);
                let light = ((x + at * 3) * 2 + y) % 256;
                let grain = (x * 7 + y * 13 + at * 5) % 4;
                [
                    light as u8 / 2 + grain as u8,
                    (light / 3) as u8,
                    (y + at) as u8,
                    255,
                ]
            })
            .collect()
    }

    /// Every kind of frame comes back to the byte: noise, long still parts,
    /// long runs of one colour, see-through edges, soft movement.
    #[test]
    fn whatever_the_frame_it_comes_back_as_it_was() {
        const BYTES: usize = 128 * 128 * 4;
        let ground = noise(1, BYTES);
        let mut spots = ground.clone();
        for at in (0..BYTES / 4).step_by(4_500) {
            spots[at * 4..at * 4 + 4].copy_from_slice(&[1, 2, 3, 4]);
        }
        let near: Vec<u8> = ground.iter().map(|value| value.wrapping_add(1)).collect();
        let mut bands = vec![0; BYTES];
        for (at, pixel) in bands.chunks_exact_mut(4).enumerate() {
            pixel.fill((at / 37 % 5 * 60) as u8);
        }
        let frames = [
            vec![0; BYTES],
            ground,
            spots,
            near,
            bands,
            vec![255; BYTES],
            soft(0, 128),
            soft(1, 128),
            soft(1, 128),
        ];
        let mut now = vec![0; BYTES];
        for (before, after) in frames.iter().zip(&frames[1..]) {
            for moves in [false, true] {
                now.copy_from_slice(before);
                let packed = pack(before, after, moves, usize::MAX).expect("no bound");
                unpack(&packed, &mut now);
                assert!(now == *after);
            }
        }
    }

    #[test]
    fn a_still_part_takes_no_room() {
        let one = frame(7, &[]);
        assert!(packed(&one, &one).is_empty());
        // How it's packed, those before it, the pixel, those after it.
        assert_eq!(packed(&one, &frame(7, &[(30, 1)])).len(), 1 + 1 + 5 + 1);
    }

    /// An avatar 128 across that moves all over for 100 frames, 6.25 MiB as
    /// drawn, is kept, so it's decoded once.
    #[test]
    fn a_long_avatars_pass_is_kept() {
        let mut tape = Tape::new(128 * 128 * 4, 100);
        for at in 0..100 {
            assert!(tape.record(&soft(at, 128)), "frame {at}");
        }
        assert!(tape.held.0 < MOST);
        tape.rewind();
        for at in 0..100 {
            assert!(tape.advance());
            assert!(tape.frame() == soft(at, 128));
        }
    }

    #[test]
    fn a_tape_past_its_room_says_so() {
        let mut tape = Tape::new(MOST + 4, 1);
        assert!(!tape.record(&noise(1, MOST + 4)));
        assert!(!tape.record(&[1; 4]), "nor a frame of another size");
    }

    /// One that will never fit is given up early, not once it's full.
    #[test]
    fn a_pass_far_too_long_is_given_up_early() {
        let bytes = 64 * 64 * 4;
        let mut tape = Tape::new(bytes, 2_000);
        let kept = (0..2_000).take_while(|at| tape.record(&noise(*at, bytes)));
        assert_eq!(kept.count(), MEASURED - 1);
        assert!(tape.held.0 < MOST / 8);
    }
}
