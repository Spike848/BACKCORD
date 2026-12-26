//! What moving pictures may take of the threads that decode them. Every one
//! shows every frame, however many play, for as long as the threads keep up:
//! a loop decodes once and plays from what it kept ([`super::tape`]). Only
//! where they can't for seconds on end do the small ones (avatars,
//! decorations, emoji) all show one frame in two, three or four, evenly and
//! at their own pace, rather than each come late at random
//! ([`super::Player::show_every`]). In Game Mode, every moving picture does.

/// The longest side, in the display's pixels, of a small picture's frames:
/// a list's avatar in its decoration on a display at twice the pixels.
pub const SMALL: u32 = 96;
/// The most frames left out for one shown is one less than this.
pub const MOST: usize = 4;
/// One frame in how many a small picture shows at most while Battery mode
/// spares the battery (`widgets::sparing`).
pub const SPARED: usize = 2;
/// The part of the decoding threads' time, in hundredths, past which they
/// don't keep up.
pub const FULL: u64 = 85;
/// How many looks in a row, a second apart, find them [`FULL`] before frames
/// are left out: a page of pictures starting at once fills them for one.
pub const PATIENCE: u32 = 3;

/// One frame in how many the small pictures show from now on, having shown
/// one in `now`, with the threads busy `load` hundredths of the time and
/// found [`FULL`] `over` times in a row. It comes back a step at a time, and
/// only once they're well under it, so it doesn't go to and fro. In Game
/// Mode (`game`), as few as can be.
pub fn every(now: usize, load: u64, over: u32, game: bool) -> usize {
    if game {
        return MOST;
    }
    let every = if over >= PATIENCE {
        now + 1
    } else if load < FULL / 2 {
        now.saturating_sub(1)
    } else {
        now
    };
    every.clamp(1, MOST)
}

/// One frame in how many a small picture shows, of the `every` that
/// [`every`] found: with Battery mode `sparing` the battery, no more than one
/// in [`SPARED`].
pub fn small(every: usize, sparing: bool) -> usize {
    every.max(if sparing { SPARED } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frame_shows_while_the_threads_keep_up() {
        assert_eq!(every(1, 0, 0, false), 1);
        assert_eq!(every(1, FULL, 0, false), 1);
        assert_eq!(every(1, 100, PATIENCE - 1, false), 1, "a page starting");
    }

    #[test]
    fn past_it_frames_are_left_out_and_never_all() {
        assert_eq!(every(1, 100, PATIENCE, false), 2);
        assert_eq!(every(MOST, 100, PATIENCE, false), MOST);
        assert_eq!(every(1, 0, 0, true), MOST, "Game Mode");
    }

    #[test]
    fn on_battery_small_pictures_show_half_their_frames() {
        assert_eq!(small(1, false), 1);
        assert_eq!(small(1, true), SPARED);
        assert_eq!(small(MOST, true), MOST, "fewer already");
        assert_eq!(small(0, false), 1, "none looked at yet");
    }

    #[test]
    fn it_comes_back_a_step_at_a_time_once_well_under() {
        assert_eq!(every(3, FULL - 1, 0, false), 3, "not yet");
        assert_eq!(every(3, 0, 0, false), 2);
        assert_eq!(every(2, 0, 0, false), 1);
    }
}
