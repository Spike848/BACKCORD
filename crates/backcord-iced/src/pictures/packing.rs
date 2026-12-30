//! What turns one frame into the next, kept small ([`packed`]), and back
//! ([`unpack`]) at little more than a copy's cost: for [`super::tape`], whose
//! frames are unpacked for as long as a picture plays.
//!
//! A frame goes row by row in blocks of [`SIDE`] pixels. One as it was in the
//! frame before costs nothing but its part of a run. Any other is what
//! differs from what's expected there: the frame before ([`BEFORE`]), the row
//! above ([`ABOVE`]), or as far from the row above as it was in the frame
//! before ([`BOTH`]), whichever leaves the least. Red and blue may go by how
//! far from green they are. Each colour then takes as many bits a pixel as
//! the block's furthest one needs, a bit of all sixteen at a time, so a
//! processor puts a whole block back at once, none of it hanging on the pixel
//! beside it.

use std::sync::{Mutex, PoisonError};

use iced::{Size, advanced::image::Handle};

#[cfg(target_arch = "x86_64")]
mod wide;

/// The pixels of a block.
const SIDE: usize = 16;

/// A colour of a block's pixels.
type Lane = [u8; SIDE];
/// A block: its red, green, blue and alpha.
type Block = [Lane; 4];

// A block's start, two bytes: what's expected in the two lowest bits, whether
// red and blue go by green, whether alpha differs (the bits it takes come in
// a byte of their own then), and the bits a pixel of the three colours.
const BEFORE: u16 = 0;
const ABOVE: u16 = 1;
const BOTH: u16 = 2;
/// As many blocks as the other bits say, and one, are as they were.
const SAME: u16 = 3;
const BY_GREEN: u16 = 4;
const ALPHA: u16 = 8;
const MOST_SAME: u16 = u16::MAX >> 2;

/// The first pixels of `row` as a block; past its end there are clear ones.
#[inline(always)]
fn block(row: &[u8]) -> Block {
    let mut block = [[0; SIDE]; 4];
    if let Some(row) = row.first_chunk::<{ SIDE * 4 }>() {
        for at in 0..SIDE {
            block[0][at] = row[at * 4];
            block[1][at] = row[at * 4 + 1];
            block[2][at] = row[at * 4 + 2];
            block[3][at] = row[at * 4 + 3];
        }
    } else {
        for at in 0..row.len() / 4 {
            block[0][at] = row[at * 4];
            block[1][at] = row[at * 4 + 1];
            block[2][at] = row[at * 4 + 2];
            block[3][at] = row[at * 4 + 3];
        }
    }
    block
}

/// Writes `block` over the first pixels of `row`, as many as it has.
#[inline(always)]
fn put(block: &Block, row: &mut [u8]) {
    if let Some(row) = row.first_chunk_mut::<{ SIDE * 4 }>() {
        for at in 0..SIDE {
            row[at * 4] = block[0][at];
            row[at * 4 + 1] = block[1][at];
            row[at * 4 + 2] = block[2][at];
            row[at * 4 + 3] = block[3][at];
        }
    } else {
        for at in 0..row.len() / 4 {
            row[at * 4] = block[0][at];
            row[at * 4 + 1] = block[1][at];
            row[at * 4 + 2] = block[2][at];
            row[at * 4 + 3] = block[3][at];
        }
    }
}

/// Each of `to` moved by so much, round past 255.
#[inline(always)]
fn add(to: &mut Lane, by: &Lane) {
    for at in 0..SIDE {
        to[at] = to[at].wrapping_add(by[at]);
    }
}

#[inline(always)]
fn take(from: &mut Lane, by: &Lane) {
    for at in 0..SIDE {
        from[at] = from[at].wrapping_sub(by[at]);
    }
}

/// Small differences either way as small numbers: 0, -1, 1, -2, 2 and on.
#[inline(always)]
fn folded(lane: &mut Lane) {
    for value in lane {
        *value = (*value << 1) ^ (0u8.wrapping_sub(*value >> 7));
    }
}

#[inline(always)]
fn unfolded(lane: &mut Lane) {
    for value in lane {
        *value = (*value >> 1) ^ (0u8.wrapping_sub(*value & 1));
    }
}

/// The bits the largest of `lane` takes.
#[inline(always)]
fn bits(lane: &Lane) -> u32 {
    let mut all = 0;
    for value in lane {
        all |= *value;
    }
    8 - all.leading_zeros()
}

/// Which pixel each bit of a plane is.
const BIT: Lane = [1, 2, 4, 8, 16, 32, 64, 128, 1, 2, 4, 8, 16, 32, 64, 128];

/// Writes the lowest `bits` of each of `lane`, one bit of all of them after
/// another.
#[inline(always)]
fn put_bits(lane: &Lane, bits: u32, out: &mut Vec<u8>) {
    for bit in 0..bits {
        let mut plane = 0u16;
        for (at, value) in lane.iter().enumerate() {
            plane |= u16::from(value >> bit & 1) << at;
        }
        out.extend_from_slice(&plane.to_le_bytes());
    }
}

/// What [`put_bits`] wrote, at the start of `from`, which goes on past it.
#[inline(always)]
fn take_bits(from: &mut &[u8], bits: u32) -> Lane {
    let mut lane = [0; SIDE];
    let Some((planes, rest)) = from.split_at_checked(bits as usize * 2) else {
        return lane;
    };
    *from = rest;
    let mut bit = 0;
    while bit < bits as usize {
        let (low, high) = (planes[bit * 2], planes[bit * 2 + 1]);
        let mut plane = [low; SIDE];
        for value in &mut plane[8..] {
            *value = high;
        }
        for at in 0..SIDE {
            let set = if plane[at] & BIT[at] == 0 {
                0
            } else {
                1u8 << bit
            };
            lane[at] |= set;
        }
        bit += 1;
    }
    lane
}

/// What's expected of a block, by its kind.
#[inline(always)]
fn expected(kind: u16, before: &Block, above: &Block, above_before: &Block) -> Block {
    match kind {
        BEFORE => *before,
        ABOVE => *above,
        _ => {
            let mut from = *before;
            for lane in 0..4 {
                add(&mut from[lane], &above[lane]);
                take(&mut from[lane], &above_before[lane]);
            }
            from
        }
    }
}

/// What turns `before` into `after`, both `width` pixels wide: nothing for
/// the same frame.
pub(super) fn packed(before: &[u8], after: &[u8], width: usize) -> Vec<u8> {
    #[cfg(target_arch = "x86_64")]
    if wide::able() {
        // SAFETY: this processor has what it needs.
        return unsafe { wide::packed(before, after, width) };
    }
    packed_anywhere(before, after, width)
}

/// [`packed`] for a processor of any kind.
fn packed_anywhere(before: &[u8], after: &[u8], width: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if before == after || width == 0 {
        return out;
    }
    let row = width * 4;
    let none = vec![0; row];
    let mut same = 0u16;
    for y in 0..after.len() / row {
        let now = &after[y * row..][..row];
        let was = &before[y * row..][..row];
        let (now_above, was_above) = if y == 0 {
            (&none[..], &none[..])
        } else {
            (
                &after[(y - 1) * row..][..row],
                &before[(y - 1) * row..][..row],
            )
        };
        let mut x = 0;
        while x < row {
            let end = (x + SIDE * 4).min(row);
            if now[x..end] == was[x..end] {
                if same == MOST_SAME {
                    out.extend_from_slice(&(SAME | (same - 1) << 2).to_le_bytes());
                    same = 0;
                }
                same += 1;
                x = end;
                continue;
            }
            if same > 0 {
                out.extend_from_slice(&(SAME | (same - 1) << 2).to_le_bytes());
                same = 0;
            }
            let block_now = block(&now[x..end]);
            let around = [
                block(&was[x..end]),
                block(&now_above[x..end]),
                block(&was_above[x..end]),
            ];
            let mut best = (u32::MAX, 0u16, block_now, [0; 4]);
            for kind in [BEFORE, ABOVE, BOTH] {
                let from = expected(kind, &around[0], &around[1], &around[2]);
                let mut left = block_now;
                for lane in 0..4 {
                    take(&mut left[lane], &from[lane]);
                }
                let mut by_green = left;
                let green = left[1];
                take(&mut by_green[0], &green);
                take(&mut by_green[2], &green);
                for (kind, mut left) in [(kind, left), (kind | BY_GREEN, by_green)] {
                    let mut each = [0; 4];
                    for lane in 0..4 {
                        folded(&mut left[lane]);
                        each[lane] = bits(&left[lane]);
                    }
                    let all = each[0] + each[1] + each[2] + each[3];
                    if all < best.0 {
                        best = (all, kind, left, each);
                    }
                }
            }
            let (_, kind, left, each) = best;
            let mut start = kind | (each[0] << 4 | each[1] << 8 | each[2] << 12) as u16;
            if each[3] > 0 {
                start |= ALPHA;
            }
            out.extend_from_slice(&start.to_le_bytes());
            if each[3] > 0 {
                out.push(each[3] as u8);
            }
            for lane in 0..4 {
                put_bits(&left[lane], each[lane], &mut out);
            }
            x = end;
        }
    }
    out
}

/// How a still kept by itself begins ([`still`]), before its width, its
/// height and how many rows each of its bands has: no kind of picture file
/// does. Each band follows, after how many bytes it takes, packed as a frame
/// of its own, so several threads unpack them at once.
const STILL: [u8; 8] = *b"\0bk-pack";

/// The fewest pixels' bytes worth a band of a still, about a thousandth of a
/// second to unpack: a smaller one is one band, unpacked where it's asked for.
const BAND: usize = 512 * 1024;
/// The most bands of a still, and the most threads that unpack one. There are
/// more bands than threads, so one whose rows take longer isn't waited for.
const MOST_BANDS: usize = 16;
const MOST_THREADS: usize = 8;

/// A still of straight RGBA for the GPU to upload, packed: about a third of a
/// photo's bytes. It's unpacked in the frame that uploads it, at some 500 MB
/// a second for each thread that does, so it's for a large one drawn for as
/// long as the window shows. As it is where the CPU draws, from the very
/// bytes, or where packing leaves out little.
pub(crate) fn still(width: u32, height: u32, pixels: Vec<u8>) -> Handle {
    if crate::renderer::gpu()
        && let Some(kept) = packed_still(width, height, &pixels)
    {
        return Handle::from_bytes(kept);
    }
    Handle::from_rgba(width, height, pixels)
}

fn packed_still(width: u32, height: u32, pixels: &[u8]) -> Option<Vec<u8>> {
    let row = width as usize * 4;
    let rows = band_rows(row, height as usize);
    let mut kept = [
        &STILL[..],
        &width.to_le_bytes(),
        &height.to_le_bytes(),
        &(rows as u32).to_le_bytes(),
    ]
    .concat();
    let clear = vec![0; (rows * row).min(pixels.len())];
    for band in pixels.chunks((rows * row).max(1)) {
        let frame = packed(&clear[..band.len()], band, width as usize);
        kept.extend_from_slice(&(frame.len() as u32).to_le_bytes());
        kept.extend_from_slice(&frame);
        if kept.len() > pixels.len() / 4 * 3 {
            return None;
        }
    }
    kept.shrink_to_fit();
    Some(kept)
}

/// How many rows each band has of a still of `height` rows of `row` bytes;
/// the last may have fewer.
fn band_rows(row: usize, height: usize) -> usize {
    height.div_ceil((row * height / BAND).clamp(1, MOST_BANDS))
}

/// The size in front of a packed still, how many rows a band has, and the
/// bands behind them.
fn opened(kept: &[u8]) -> Option<(Size<u32>, usize, &[u8])> {
    let kept = kept.strip_prefix(&STILL)?;
    let (width, kept) = kept.split_first_chunk()?;
    let (height, kept) = kept.split_first_chunk()?;
    let (rows, bands) = kept.split_first_chunk()?;
    let size = Size::new(u32::from_le_bytes(*width), u32::from_le_bytes(*height));
    Some((size, u32::from_le_bytes(*rows) as usize, bands))
}

/// Each band of a still, packed; none for one cut short.
fn bands(mut kept: &[u8]) -> Option<Vec<&[u8]>> {
    let mut bands = Vec::new();
    while !kept.is_empty() {
        let (length, rest) = kept.split_first_chunk()?;
        let (band, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        bands.push(band);
        kept = rest;
    }
    Some(bands)
}

/// The size of a still made by [`still`]; none for any other bytes.
pub(super) fn still_size(kept: &[u8]) -> Option<Size<u32>> {
    opened(kept).map(|(size, ..)| size)
}

/// Its pixels.
pub(super) fn still_pixels(kept: &[u8]) -> Option<Vec<u8>> {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    still_pixels_by(kept, threads.min(MOST_THREADS))
}

/// [`still_pixels`], unpacked by `threads` threads at the most, this one
/// among them.
fn still_pixels_by(kept: &[u8], threads: usize) -> Option<Vec<u8>> {
    let (size, rows, kept) = opened(kept)?;
    let bands = bands(kept)?;
    let width = size.width as usize;
    let mut pixels = vec![0; width * size.height as usize * 4];
    let left = Mutex::new(
        bands
            .iter()
            .zip(pixels.chunks_mut((rows * width * 4).max(1))),
    );
    let next = || left.lock().unwrap_or_else(PoisonError::into_inner).next();
    let work = || {
        while let Some((packed, band)) = next() {
            unpack(packed, band, width);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads.min(bands.len()) {
            // Without one of them, the others do its bands.
            drop(
                std::thread::Builder::new()
                    .name("backcord-unpack".into())
                    .spawn_scoped(scope, work),
            );
        }
        work();
    });
    Some(pixels)
}

/// Turns the frame before into the one `packed` was made for, both `width`
/// pixels wide.
pub(super) fn unpack(packed: &[u8], frame: &mut [u8], width: usize) {
    #[cfg(target_arch = "x86_64")]
    if wide::able() {
        // SAFETY: this processor has what it needs.
        return unsafe { wide::unpack(packed, frame, width) };
    }
    unpack_anywhere(packed, frame, width);
}

/// [`unpack`] for a processor of any kind.
fn unpack_anywhere(mut packed: &[u8], frame: &mut [u8], width: usize) {
    let row = width * 4;
    if packed.is_empty() || row == 0 {
        return;
    }
    // The row above, and the one it's at, as they were in the frame before.
    let (mut was_above, mut was) = (vec![0; row], vec![0; row]);
    let mut above = vec![0; row];
    let mut same = 0u16;
    for now in frame.chunks_exact_mut(row) {
        was.copy_from_slice(now);
        let mut x = 0;
        while x < row {
            let end = (x + SIDE * 4).min(row);
            if same > 0 {
                let run = (usize::from(same) * SIDE * 4).min((row - x).next_multiple_of(SIDE * 4));
                same -= (run / (SIDE * 4)) as u16;
                x += run;
                continue;
            }
            let Some((start, rest)) = packed.split_first_chunk() else {
                return;
            };
            packed = rest;
            let start = u16::from_le_bytes(*start);
            if start & 3 == SAME {
                same = (start >> 2) + 1;
                continue;
            }
            let mut alpha = 0;
            if start & ALPHA != 0
                && let Some((bits, rest)) = packed.split_first()
            {
                alpha = u32::from(*bits).min(8);
                packed = rest;
            }
            let start = u32::from(start);
            let each = [start >> 4 & 15, start >> 8 & 15, start >> 12 & 15, alpha];
            let mut left = [[0; SIDE]; 4];
            for lane in 0..4 {
                if each[lane] > 0 {
                    left[lane] = take_bits(&mut packed, each[lane].min(8));
                    unfolded(&mut left[lane]);
                }
            }
            if start as u16 & BY_GREEN != 0 {
                let green = left[1];
                add(&mut left[0], &green);
                add(&mut left[2], &green);
            }
            let kind = start as u16 & 3;
            put_moved(
                kind,
                &left,
                &mut now[x..end],
                &above[x..end],
                &was_above[x..end],
            );
            x = end;
        }
        std::mem::swap(&mut was, &mut was_above);
        above.copy_from_slice(now);
    }
}

/// Writes the block that's `left` from what's expected over `now`, which has
/// it as it was.
#[inline(always)]
fn put_moved(kind: u16, left: &Block, now: &mut [u8], above: &[u8], was_above: &[u8]) {
    let mut by = [0u8; SIDE * 4];
    put(left, &mut by);
    let length = now.len();
    if let (Some(now), Some(above), Some(was_above)) = (
        now.first_chunk_mut::<{ SIDE * 4 }>(),
        above.first_chunk::<{ SIDE * 4 }>(),
        was_above.first_chunk::<{ SIDE * 4 }>(),
    ) {
        match kind {
            BEFORE => {
                for at in 0..SIDE * 4 {
                    now[at] = now[at].wrapping_add(by[at]);
                }
            }
            ABOVE => {
                for at in 0..SIDE * 4 {
                    now[at] = above[at].wrapping_add(by[at]);
                }
            }
            _ => {
                for at in 0..SIDE * 4 {
                    now[at] = now[at]
                        .wrapping_add(above[at])
                        .wrapping_sub(was_above[at])
                        .wrapping_add(by[at]);
                }
            }
        }
        return;
    }
    for at in 0..length {
        let from = match kind {
            BEFORE => now[at],
            ABOVE => above[at],
            _ => now[at].wrapping_add(above[at]).wrapping_sub(was_above[at]),
        };
        now[at] = from.wrapping_add(by[at]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// A frame `width` wide where all of it moves softly, see-through at
    /// its edges.
    fn soft(at: usize, width: usize, height: usize) -> Vec<u8> {
        (0..width * height)
            .flat_map(|pixel| {
                let (x, y) = (pixel % width, pixel / width);
                let light = ((x + at * 3) * 2 + y) % 256;
                let grain = (x * 7 + y * 13 + at * 5) % 4;
                [
                    light as u8 / 2 + grain as u8,
                    (light / 3) as u8,
                    (y + at) as u8,
                    if x < 5 { (x * 50 + at) as u8 } else { 255 },
                ]
            })
            .collect()
    }

    /// Every kind of frame comes back to the byte, whatever its size: noise,
    /// long still parts, a changed pixel here and there, flat colours,
    /// see-through edges, soft movement, small differences round past 255.
    #[test]
    fn whatever_the_frame_it_comes_back_as_it_was() {
        for (width, height) in [(128, 128), (400, 297), (17, 9), (16, 3), (3, 5), (1, 1)] {
            let bytes = width * height * 4;
            let ground = noise(1, bytes);
            let mut spots = ground.clone();
            for at in (0..bytes / 4).step_by(4_500) {
                spots[at * 4..at * 4 + 4].copy_from_slice(&[1, 2, 3, 4]);
            }
            let near: Vec<u8> = ground.iter().map(|value| value.wrapping_add(1)).collect();
            let mut bands = vec![0; bytes];
            for (at, pixel) in bands.chunks_exact_mut(4).enumerate() {
                pixel.fill((at / 37 % 5 * 60) as u8);
            }
            let frames = [
                vec![0; bytes],
                ground,
                spots,
                near,
                bands,
                vec![255; bytes],
                soft(0, width, height),
                soft(1, width, height),
                soft(1, width, height),
                noise(9, bytes),
            ];
            let mut now = vec![0; bytes];
            for (at, (before, after)) in frames.iter().zip(&frames[1..]).enumerate() {
                let packed = packed(before, after, width);
                unpack(&packed, &mut now, width);
                assert!(now == *after, "frame {at} at {width} by {height}");
                // The same on every processor.
                assert!(packed == packed_anywhere(before, after, width));
                let mut anywhere = before.clone();
                unpack_anywhere(&packed, &mut anywhere, width);
                assert!(anywhere == *after, "frame {at} at {width} by {height}");
            }
        }
    }

    /// An unchanged frame takes nothing, and one pixel that changed what its
    /// block does, after the run of those before it.
    #[test]
    fn a_still_part_takes_no_room() {
        let one = vec![7; 64 * 20 * 4];
        assert!(packed(&one, &one, 64).is_empty());
        let mut other = one.clone();
        other[(64 * 10 + 33) * 4] = 8;
        assert_eq!(packed(&one, &other, 64).len(), 2 + 2 + 2 * 2);
    }

    /// The part of a picture where all of it moves that stays as it was
    /// costs far less than its pixels.
    #[test]
    fn soft_movement_takes_a_small_part() {
        let (before, after) = (soft(4, 128, 128), soft(5, 128, 128));
        let taken = packed(&before, &after, 128).len();
        assert!(taken < after.len() * 2 / 5, "{taken} of {}", after.len());
    }

    /// A still kept packed comes back as it was, says its size without being
    /// unpacked, and takes a small part of it; one that packs badly isn't.
    #[test]
    fn a_still_kept_packed_comes_back_as_it_was() {
        let pixels = soft(3, 200, 101);
        let kept = packed_still(200, 101, &pixels).expect("it packs");
        assert!(kept.len() < pixels.len() / 2, "{}", kept.len());
        assert_eq!(still_size(&kept), Some(Size::new(200, 101)));
        assert!(still_pixels(&kept).expect("its pixels") == pixels);
        assert!(packed_still(200, 101, &noise(1, pixels.len())).is_none());
        assert_eq!(still_size(b"\x89PNG\r\n\x1a\n and what follows"), None);
        assert_eq!(still_pixels(&kept[..11]), None, "cut short");
    }

    /// A large still in bands comes back to the byte whoever unpacks it, one
    /// thread, two, or more than it has bands: at odd sizes, with fewer rows
    /// than bands, with clear bands, which take nothing.
    #[test]
    fn a_still_in_bands_comes_back_as_it_was() {
        for (width, height, count) in [
            (701, 801, 4),
            (1283, 1721, 16),
            (150_001, 3, 3),
            (300_000, 1, 1),
            (17, 17_001, 2),
            (300, 200, 1),
        ] {
            let mut pixels = soft(3, width, height);
            let middle = pixels.len() / 4 / 2 * 4;
            let clear = middle..middle + pixels.len() / 4 / 3 * 4;
            pixels[clear].fill(0);
            let kept = packed_still(width as u32, height as u32, &pixels).expect("it packs");
            let (size, rows, frames) = opened(&kept).expect("its start");
            assert_eq!(size, Size::new(width as u32, height as u32));
            let frames = bands(frames).expect("its bands");
            assert_eq!(frames.len(), count, "{width} by {height}");
            assert_eq!(height.div_ceil(rows), count);
            for threads in [1, 2, 8, 40] {
                let came = still_pixels_by(&kept, threads).expect("its pixels");
                assert!(came == pixels, "{width} by {height}, {threads} threads");
            }
            assert!(still_pixels(&kept).expect("its pixels") == pixels);
            assert_eq!(still_pixels(&kept[..kept.len() - 1]), None, "cut short");
        }
    }

    /// What the background picture costs the frame that uploads it: as one
    /// frame unpacked by one thread, as it was, and in bands by more. Run with
    /// `cargo test -p backcord-iced --profile measure --lib unpack_cost --
    /// --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn unpack_cost() {
        let (width, height) = (2560, 1440);
        let mut pixels = soft(3, width, height);
        // Grain, as a photo has.
        for (pixel, grain) in pixels
            .chunks_exact_mut(4)
            .zip(noise(5, width * height * 3).chunks_exact(3))
        {
            for (value, grain) in pixel.iter_mut().zip(grain) {
                *value = value.wrapping_add(grain % 8);
            }
        }
        let whole = packed(&vec![0; pixels.len()], &pixels, width);
        let kept = packed_still(width as u32, height as u32, &pixels).expect("it packs");
        let time = |work: &dyn Fn() -> Vec<u8>| {
            let mut times: Vec<_> = (0..40)
                .map(|_| {
                    let began = std::time::Instant::now();
                    let came = std::hint::black_box(work());
                    let took = began.elapsed();
                    assert!(came == pixels);
                    took
                })
                .collect();
            times.sort();
            (times[times.len() / 2], times[times.len() - 1])
        };
        println!(
            "{width} by {height}, {} bytes: {} in one piece, {} in bands (median, slowest)",
            pixels.len(),
            whole.len(),
            kept.len()
        );
        let one = time(&|| {
            let mut now = vec![0; pixels.len()];
            unpack(&whole, &mut now, width);
            now
        });
        println!("  in one piece, as before: {one:?}");
        for threads in [1, 2, 4, 8] {
            let bands = time(&|| still_pixels_by(&kept, threads).expect("its pixels"));
            println!("  in bands, {threads} threads: {bands:?}");
        }
        let window = time(&|| still_pixels(&kept).expect("its pixels"));
        println!("  as the window does: {window:?}");
    }

    /// The CPU draws from the very bytes, so there it stays as it is.
    #[test]
    fn a_still_stays_as_it_is_where_the_cpu_draws() {
        assert!(!crate::renderer::gpu(), "as the tests draw");
        let still = still(200, 101, soft(3, 200, 101));
        assert!(matches!(still, Handle::Rgba { .. }));
    }

    /// Bytes that aren't a packed frame's, or are cut short, never fail.
    #[test]
    fn whatever_it_reads_it_goes_on() {
        let whole = packed(&noise(1, 40 * 9 * 4), &noise(2, 40 * 9 * 4), 40);
        for bytes in [&whole[..whole.len() / 2], &noise(3, 5000), &[1]] {
            unpack(bytes, &mut noise(1, 40 * 9 * 4), 40);
            unpack_anywhere(bytes, &mut noise(1, 40 * 9 * 4), 40);
        }
    }
}
