//! The budget over every moving picture playing: the bytes of the frames
//! the small ones keep, and the time a second all of them take to decode.
//! Past it the small ones (avatars, decorations, emoji) all show one frame
//! in two, three or four, each still at its own pace, rather than some of
//! them holding still ([`super::Player::show_every`]). In Game Mode, every
//! moving picture does.

/// The longest side, in the display's pixels, of a small picture's frames:
/// a list's avatar in its decoration on a display at twice the pixels.
pub const SMALL: u32 = 96;
/// The most frames left out for one shown is one less than this.
pub const MOST: usize = 4;
/// The most time a second, in milliseconds, all moving pictures together
/// take to decode before the small ones show fewer frames, on a processor
/// of up to 15 cores; a larger one has room for more ([`share`]).
const DECODE_MS: u64 = 500;

/// How many times [`DECODE_MS`] this processor has room for: once for each
/// eight of its cores, up to three.
pub fn share() -> u64 {
    static SHARE: std::sync::LazyLock<u64> = std::sync::LazyLock::new(|| {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        (cores as u64 / 8).clamp(1, 3)
    });
    *SHARE
}

/// One frame in how many the small pictures show so that their whole
/// passes, `bytes` in all, take no more than `room`.
pub fn for_bytes(bytes: usize, room: usize) -> usize {
    bytes.div_ceil(room.max(1)).clamp(1, MOST)
}

/// One frame in how many the small pictures show from now on, having shown
/// one in `now`: enough left out for `bytes` ([`for_bytes`]), and one step
/// more while decoding takes over its budget. It comes back a step at a
/// time, and only once decoding is well under it, so it doesn't go to and
/// fro. In Game Mode (`game`), as few as can be.
pub fn every(now: usize, bytes: usize, room: usize, decode_ms: u64, game: bool) -> usize {
    if game {
        return MOST;
    }
    let for_time = if decode_ms > DECODE_MS {
        now + 1
    } else if decode_ms < DECODE_MS / 2 {
        now.saturating_sub(1)
    } else {
        now
    };
    for_bytes(bytes, room).max(for_time).clamp(1, MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: usize = 1000;

    #[test]
    fn within_the_budget_every_frame_shows() {
        assert_eq!(every(1, 0, ROOM, 0, false), 1);
        assert_eq!(every(1, ROOM, ROOM, DECODE_MS, false), 1);
    }

    #[test]
    fn past_it_frames_are_left_out_and_never_all() {
        assert_eq!(for_bytes(ROOM + 1, ROOM), 2);
        assert_eq!(for_bytes(2 * ROOM + 1, ROOM), 3);
        assert_eq!(for_bytes(usize::MAX, ROOM), MOST);
        assert_eq!(every(1, 0, ROOM, DECODE_MS + 1, false), 2);
        assert_eq!(every(MOST, 0, ROOM, u64::MAX, false), MOST);
        assert_eq!(every(1, 0, ROOM, 0, true), MOST, "Game Mode");
    }

    #[test]
    fn it_comes_back_a_step_at_a_time_once_well_under() {
        assert_eq!(every(3, 0, ROOM, DECODE_MS - 1, false), 3, "not yet");
        assert_eq!(every(3, 0, ROOM, 0, false), 2);
        assert_eq!(every(2, 0, ROOM, 0, false), 1);
        assert_eq!(every(3, 2 * ROOM, ROOM, 0, false), 2, "no more than fit");
    }
}
