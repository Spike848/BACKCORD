//! The areas of what's shared that this account hides from whoever watches: a
//! password, an address. Each is smeared in the picture itself, before it's
//! kept, previewed, clipped or encoded by the processor or the graphics card,
//! so what's there never leaves. A picture they can't be laid on isn't sent.

use super::{over::AGAIN, *};

/// The most cells an area is averaged into, across and down.
const CELLS: u32 = 8;
/// A cell is at least this part of the picture's height: taller than a line
/// of any text, whose letters it can't give back.
const CELL_PART: u32 = 18;
/// What a cell's average is rounded to, so little is left of what made it.
const STEP: u32 = 8;
/// The parts between one cell's middle and the next.
const BETWEEN: u32 = 256;
/// How long who watches keeps the last picture, still bare, while the screen
/// is captured again: past it, and the blur's own wait, a black one goes.
const ANEW: Duration = Duration::from_millis(700);

/// Smears what `picture`, which has `view` of the source, shows of `areas`;
/// false when one couldn't be, and the picture must not be used.
fn smeared(picture: &mut I420Buffer, view: View, areas: &[Area]) -> bool {
    let size = (picture.width(), picture.height());
    let strides = picture.strides();
    let least = (size.1 / CELL_PART).max(16);
    let (y, u, v) = picture.data_mut();
    areas
        .iter()
        .filter_map(|area| area.place(view, size))
        .all(|[left, top, right, bottom]| {
            let halved = [left / 2, top / 2, right.div_ceil(2), bottom.div_ceil(2)];
            smear(y, strides.0, [left, top, right, bottom], least).is_some()
                && smear(u, strides.1, halved, least / 2).is_some()
                && smear(v, strides.2, halved, least / 2).is_some()
        })
}

/// How many cells `length` has, none smaller than `least` but one alone.
fn cells(length: u32, least: u32) -> u32 {
    (length / least.max(1)).clamp(1, CELLS)
}

/// For each place along `length`: the cell before it, the one after, and how
/// far it is between their middles, of [`BETWEEN`].
fn between(length: u32, count: u32) -> impl Iterator<Item = (usize, usize, u32)> {
    let (long, many) = (u64::from(length), u64::from(count));
    (0..long).map(move |at| {
        // Twice the place, in parts of a cell, from the first one's middle.
        let along = ((2 * at + 1) * many * u64::from(BETWEEN) / (2 * long))
            .saturating_sub(u64::from(BETWEEN) / 2)
            .min((many - 1) * u64::from(BETWEEN));
        let cell = (along / u64::from(BETWEEN)) as usize;
        let after = (cell + 1).min(count as usize - 1);
        (cell, after, (along % u64::from(BETWEEN)) as u32)
    })
}

/// Puts a few averages of a plane's `left, top, right, bottom`, running into
/// each other, in place of what's there; none if the plane doesn't hold it.
fn smear(
    plane: &mut [u8],
    stride: u32,
    [left, top, right, bottom]: [u32; 4],
    least: u32,
) -> Option<()> {
    let (across, down) = (right.checked_sub(left)?, bottom.checked_sub(top)?);
    if across == 0 || down == 0 {
        return Some(());
    }
    let end = (u64::from(bottom) - 1) * u64::from(stride) + u64::from(right);
    if right > stride || end > plane.len() as u64 {
        return None;
    }
    let (columns, rows) = (cells(across, least), cells(down, least));
    let row_at = |row: u32| {
        let start = (top + row) as usize * stride as usize + left as usize;
        start..start + across as usize
    };
    let mut averages = [[0_u32; CELLS as usize]; CELLS as usize];
    for (row, line) in (0..rows).zip(&mut averages) {
        let lines = down * row / rows..down * (row + 1) / rows;
        for (column, average) in (0..columns).zip(line) {
            let part =
                (across * column / columns) as usize..(across * (column + 1) / columns) as usize;
            let mut sum = 0_u64;
            for line in lines.clone() {
                let bytes = plane.get(row_at(line))?.get(part.clone())?;
                sum += bytes.iter().map(|byte| u64::from(*byte)).sum::<u64>();
            }
            let count = (part.len() * lines.len()).max(1) as u64;
            *average = (sum / count) as u32 / STEP * STEP + STEP / 2;
        }
    }
    let along: Vec<_> = between(across, columns).collect();
    for (row, (above, below, part)) in (0..down).zip(between(down, rows)) {
        let mut line = [0_u32; CELLS as usize];
        for (column, mixed) in line.iter_mut().enumerate() {
            *mixed = averages[above][column] * (BETWEEN - part) + averages[below][column] * part;
        }
        let bytes = plane.get_mut(row_at(row))?;
        for (byte, &(before, after, part)) in bytes.iter_mut().zip(&along) {
            let mixed = line[before] * (BETWEEN - part) + line[after] * part;
            *byte = (mixed / (BETWEEN * BETWEEN)) as u8;
        }
    }
    Some(())
}

impl Sink {
    /// These areas are hidden from now on: in the last picture too, which is
    /// what who watches still sees where nothing moves.
    pub(super) fn hide(&mut self, areas: Vec<Area>) {
        let areas = if areas.len() > MOST_AREAS {
            vec![Area::WHOLE]
        } else {
            areas
        };
        if areas == self.showing.areas {
            return;
        }
        let new = |area: &Area| !self.showing.areas.contains(area);
        let more = areas.iter().any(new);
        self.showing.areas = areas;
        if self.showing.paused() {
            // Going on films it anew, and hides them.
            return;
        }
        // What one gone or moved hid is only in a new picture.
        self.recapture = true;
        self.showing.renew_board();
        if !more {
            return;
        }
        self.thumbnail = None;
        self.preview_again();
        crate::browser_share::forget();
        if !self.blur {
            let anew = if portal_picks() { Duration::ZERO } else { ANEW };
            self.veil = Some(Instant::now() + anew);
        }
        let showing = &mut self.showing;
        if let Some((picture, view)) = &mut showing.over.clean {
            if smeared(picture, *view, &showing.areas) {
                showing.over.owed = AGAIN;
            } else {
                showing.over.clean = None;
            }
        }
    }

    /// Hides the areas in `picture`, which has `view` of the source; false
    /// when they couldn't be, and it goes nowhere.
    pub(super) fn hidden_in(&self, picture: &mut I420Buffer, view: View) -> bool {
        let areas = &self.showing.areas;
        if areas.is_empty() || smeared(picture, view, areas) {
            return true;
        }
        tracing::warn!("a picture whose hidden areas couldn't be covered isn't sent");
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Area = Area {
        left: 0.25,
        top: 0.25,
        right: 0.75,
        bottom: 0.5,
    };

    /// A picture of black and white stripes a few pixels wide, as text is.
    fn striped(width: u32, height: u32) -> I420Buffer {
        let mut picture = I420Buffer::new(width, height);
        let stride = picture.strides().0 as usize;
        let (y, u, v) = picture.data_mut();
        for (at, byte) in y.iter_mut().enumerate() {
            *byte = if (at % stride / 3).is_multiple_of(2) {
                16
            } else {
                235
            };
        }
        for (at, byte) in u.iter_mut().chain(v).enumerate() {
            *byte = if at % 5 < 2 { 40 } else { 220 };
        }
        picture
    }

    /// The most a pixel differs from the next in a row of the picture's
    /// brightness, from `left` to `right`.
    fn sharpest(picture: &I420Buffer, row: u32, left: u32, right: u32) -> u8 {
        let start = (row * picture.strides().0) as usize;
        let row = &picture.data().0[start + left as usize..start + right as usize];
        let apart = row.windows(2).map(|pair| pair[0].abs_diff(pair[1]));
        apart.max().unwrap_or(0)
    }

    #[test]
    fn an_area_is_smeared_past_reading_and_nothing_else_is() {
        for (width, height) in [(1280, 720), (1920, 1080), (641, 361)] {
            let mut picture = striped(width, height);
            assert!(smeared(&mut picture, View::WHOLE, &[BOX]));
            for row in [height / 4, height * 3 / 8, height / 2 - 1] {
                let most = sharpest(&picture, row, width / 4, width * 3 / 4);
                assert!(most <= 2, "{width}: {most}");
            }
            let bare = striped(width, height);
            let foot = (height * 3 / 4 * picture.strides().0) as usize;
            assert!(picture.data().0[foot..] == bare.data().0[foot..]);
            assert_eq!(sharpest(&picture, 0, 0, width), 219);
        }
    }

    #[test]
    fn colour_goes_too_and_brightness_stays_about_what_it_was() {
        let mut picture = striped(1280, 720);
        assert!(smeared(&mut picture, View::WHOLE, &[Area::WHOLE]));
        let (y, u, v) = picture.data();
        assert!(y.iter().all(|light| (110..140).contains(light)));
        let (least, most) = (u.iter().min().unwrap(), u.iter().max().unwrap());
        assert!(most - least <= 16, "{least} to {most}");
        assert!(v.iter().all(|red| (120..180).contains(red)));
    }

    #[test]
    fn it_follows_the_source_as_viewers_are_brought_nearer() {
        // The area's middle fills what's seen.
        let near = View {
            x: 0.5,
            y: 0.375,
            zoom: 4.0,
        };
        let mut picture = striped(1280, 720);
        assert!(smeared(&mut picture, near, &[BOX]));
        assert!(sharpest(&picture, 360, 0, 1280) <= 2);
        // Elsewhere it isn't seen.
        let away = View { y: 0.875, ..near };
        let mut picture = striped(1280, 720);
        assert!(smeared(&mut picture, away, &[BOX]));
        assert_eq!(sharpest(&picture, 360, 0, 1280), 219);
    }

    #[test]
    fn a_plane_too_short_for_it_is_refused() {
        let mut plane = vec![0; 100];
        assert!(smear(&mut plane, 10, [0, 0, 10, 10], 4).is_some());
        assert!(smear(&mut plane, 10, [0, 0, 10, 11], 4).is_none());
        assert!(smear(&mut plane, 10, [0, 0, 11, 2], 4).is_none());
        assert!(smear(&mut plane, 10, [4, 0, 2, 2], 4).is_none());
    }

    /// The most two pixels side by side differ in the preview's middle row,
    /// inside the area.
    fn previewed(frames: &Frames) -> Option<u8> {
        frames.take(|width, height, pixels| {
            let start = (height * 3 / 8 * width + width * 3 / 8) as usize;
            let row = &pixels[start * 4..(start + width as usize / 4) * 4];
            let reds: Vec<u8> = row.chunks_exact(4).map(|pixel| pixel[0]).collect();
            let apart = reds.windows(2).map(|pair| pair[0].abs_diff(pair[1]));
            apart.max().unwrap_or(0)
        })
    }

    #[test]
    fn the_next_picture_has_them_hidden_and_a_still_one_is_sent_again() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = super::super::showing::tests::sink(&frames);
        sink.frame(&mut striped(640, 360), Instant::now()).unwrap();
        assert!(previewed(&frames).is_some_and(|most| most > 100));
        controls.send(Control::Areas(vec![BOX])).unwrap();
        sink.previewed = None;
        sink.frame(&mut striped(640, 360), Instant::now()).unwrap();
        assert!(previewed(&frames).is_some_and(|most| most <= 6));
        assert!(std::mem::take(&mut sink.recapture), "nothing may move");
        // The one kept for this window's own view hides a new one too.
        controls.send(Control::Areas(vec![Area::WHOLE])).unwrap();
        sink.heed();
        assert!(sink.veil.is_some(), "a black one goes if no other comes");
        let mut kept = Some(striped(640, 360));
        sink.previewed = None;
        sink.draw_hidden(&mut kept);
        assert!(previewed(&frames).is_some_and(|most| most <= 6));
        // Gone, the screen is captured again without, and nothing is veiled.
        sink.veil = None;
        controls.send(Control::Areas(Vec::new())).unwrap();
        sink.recapture = false;
        sink.heed();
        assert!(sink.recapture && sink.veil.is_none());
        // Something else shared keeps them where they were.
        controls.send(Control::Areas(vec![BOX])).unwrap();
        sink.heed();
        sink.taken_over();
        assert_eq!(sink.showing.areas, [BOX]);
    }

    #[test]
    fn more_than_there_may_be_hide_everything() {
        let frames = Frames::create(16, 16).unwrap();
        let (mut sink, controls) = super::super::showing::tests::sink(&frames);
        let many = vec![BOX; MOST_AREAS + 1];
        controls.send(Control::Areas(many)).unwrap();
        sink.heed();
        assert_eq!(sink.showing.areas, [Area::WHOLE]);
    }
}
