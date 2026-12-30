//! [`super::packed`] and [`super::unpack`] for processors with AVX2, the same
//! bytes to the byte. All sixteen pixels of a block are worked on in the
//! order the picture has them, and a block's bits are put back all at once,
//! by turning each 8 by 8 square of them about its diagonal, whatever their
//! number. Against the same steps compiled for any x86-64 processor, frames
//! unpack 1.7 to 9 times as fast and pack 2.3 to 5.4 times.

use std::arch::x86_64::*;

use super::{ABOVE, ALPHA, BEFORE, BY_GREEN, MOST_SAME, SAME, SIDE};

/// A block's bytes, and its pixels in the picture's order.
const BLOCK: usize = SIDE * 4;
type Pixels = [__m256i; 2];

/// Whether this processor has what [`packed`] and [`unpack`] need.
pub(super) fn able() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
        && std::arch::is_x86_feature_detected!("bmi1")
        && std::arch::is_x86_feature_detected!("lzcnt")
}

#[inline]
#[target_feature(enable = "avx2")]
fn read(from: &[u8; BLOCK]) -> Pixels {
    // SAFETY: a block is two times 32 bytes.
    unsafe {
        [
            _mm256_loadu_si256(from.as_ptr().cast()),
            _mm256_loadu_si256(from.as_ptr().add(32).cast()),
        ]
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn write(pixels: Pixels, to: &mut [u8; BLOCK]) {
    // SAFETY: a block is two times 32 bytes.
    unsafe {
        _mm256_storeu_si256(to.as_mut_ptr().cast(), pixels[0]);
        _mm256_storeu_si256(to.as_mut_ptr().add(32).cast(), pixels[1]);
    }
}

/// The block at the start of `row`; past its end there are clear pixels.
#[inline]
#[target_feature(enable = "avx2")]
fn block(row: &[u8]) -> Pixels {
    if let Some(row) = row.first_chunk() {
        return read(row);
    }
    let mut end = [0; BLOCK];
    end[..row.len()].copy_from_slice(row);
    read(&end)
}

/// Writes `pixels` over the first of `row`, as many as it has.
#[inline]
#[target_feature(enable = "avx2")]
fn put(pixels: Pixels, row: &mut [u8]) {
    if let Some(row) = row.first_chunk_mut() {
        return write(pixels, row);
    }
    let mut end = [0; BLOCK];
    write(pixels, &mut end);
    row.copy_from_slice(&end[..row.len()]);
}

#[inline]
#[target_feature(enable = "avx2")]
fn add(to: Pixels, by: Pixels) -> Pixels {
    [_mm256_add_epi8(to[0], by[0]), _mm256_add_epi8(to[1], by[1])]
}

#[inline]
#[target_feature(enable = "avx2")]
fn take(from: Pixels, by: Pixels) -> Pixels {
    [
        _mm256_sub_epi8(from[0], by[0]),
        _mm256_sub_epi8(from[1], by[1]),
    ]
}

/// All ones, then none: from `16 - n` on, the first `n` of sixteen bytes.
const FIRST: [u8; 32] = {
    let mut first = [0; 32];
    let mut at = 0;
    while at < 16 {
        first[at] = 255;
        at += 1;
    }
    first
};

/// The first `bits` planes of `from` as two 8 by 8 squares of bits: those of
/// the first eight pixels, a plane a byte, then those of the last eight.
#[inline]
#[target_feature(enable = "avx2")]
fn planes(from: &[u8; 16], bits: usize) -> __m128i {
    let keep = &FIRST[16 - bits * 2..][..16];
    // SAFETY: both are sixteen bytes.
    let (from, keep) = unsafe {
        (
            _mm_loadu_si128(from.as_ptr().cast()),
            _mm_loadu_si128(keep.as_ptr().cast()),
        )
    };
    let halves = _mm_setr_epi8(0, 2, 4, 6, 8, 10, 12, 14, 1, 3, 5, 7, 9, 11, 13, 15);
    _mm_shuffle_epi8(_mm_and_si128(from, keep), halves)
}

/// Each square of bits turned about its diagonal, so a byte is a pixel.
#[inline]
#[target_feature(enable = "avx2")]
fn turned(bits: __m256i) -> __m256i {
    #[inline]
    #[target_feature(enable = "avx2")]
    fn swapped<const BY: i32>(bits: __m256i, which: i64) -> __m256i {
        let apart = _mm256_xor_si256(bits, _mm256_srli_epi64::<BY>(bits));
        let apart = _mm256_and_si256(apart, _mm256_set1_epi64x(which));
        let both = _mm256_xor_si256(apart, _mm256_slli_epi64::<BY>(apart));
        _mm256_xor_si256(bits, both)
    }
    let bits = swapped::<7>(bits, 0x00AA_00AA_00AA_00AA);
    let bits = swapped::<14>(bits, 0x0000_CCCC_0000_CCCC);
    swapped::<28>(bits, 0x0000_0000_F0F0_F0F0)
}

/// As [`super::folded`].
#[inline]
#[target_feature(enable = "avx2")]
fn folded(values: __m256i) -> __m256i {
    let below = _mm256_cmpgt_epi8(_mm256_setzero_si256(), values);
    _mm256_xor_si256(_mm256_add_epi8(values, values), below)
}

/// As [`super::unfolded`].
#[inline]
#[target_feature(enable = "avx2")]
fn unfolded(values: __m256i) -> __m256i {
    let odd = _mm256_and_si256(values, _mm256_set1_epi8(1));
    let half = _mm256_and_si256(_mm256_srli_epi16::<1>(values), _mm256_set1_epi8(0x7f));
    _mm256_xor_si256(half, _mm256_sub_epi8(_mm256_setzero_si256(), odd))
}

/// The bits the largest of each colour takes.
#[inline]
#[target_feature(enable = "avx2,lzcnt")]
fn widths(pixels: Pixels) -> [u32; 4] {
    let all = _mm256_or_si256(pixels[0], pixels[1]);
    let all = _mm_or_si128(
        _mm256_castsi256_si128(all),
        _mm256_extracti128_si256::<1>(all),
    );
    let all = _mm_or_si128(all, _mm_srli_si128::<8>(all));
    let all = _mm_or_si128(all, _mm_srli_si128::<4>(all));
    (_mm_cvtsi128_si32(all) as u32)
        .to_le_bytes()
        .map(|all| 8 - all.leading_zeros())
}

/// A block's red, green, blue and alpha.
#[inline]
#[target_feature(enable = "avx2")]
fn lanes(pixels: Pixels) -> [__m128i; 4] {
    let apart = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15,
    ));
    let first = _mm256_shuffle_epi8(pixels[0], apart);
    let last = _mm256_shuffle_epi8(pixels[1], apart);
    let four = [
        _mm256_castsi256_si128(first),
        _mm256_extracti128_si256::<1>(first),
        _mm256_castsi256_si128(last),
        _mm256_extracti128_si256::<1>(last),
    ];
    let red_green = [
        _mm_unpacklo_epi32(four[0], four[1]),
        _mm_unpacklo_epi32(four[2], four[3]),
    ];
    let blue_alpha = [
        _mm_unpackhi_epi32(four[0], four[1]),
        _mm_unpackhi_epi32(four[2], four[3]),
    ];
    [
        _mm_unpacklo_epi64(red_green[0], red_green[1]),
        _mm_unpackhi_epi64(red_green[0], red_green[1]),
        _mm_unpacklo_epi64(blue_alpha[0], blue_alpha[1]),
        _mm_unpackhi_epi64(blue_alpha[0], blue_alpha[1]),
    ]
}

/// The pixels of a block whose red and green are one, blue and alpha the
/// other.
#[inline]
#[target_feature(enable = "avx2")]
fn pixels(red_green: __m256i, blue_alpha: __m256i) -> Pixels {
    #[inline]
    #[target_feature(enable = "avx2")]
    fn mixed(pairs: __m256i) -> __m256i {
        let red_green = _mm256_castsi256_si128(pairs);
        let blue_alpha = _mm256_extracti128_si256::<1>(pairs);
        _mm256_set_m128i(
            _mm_unpackhi_epi16(red_green, blue_alpha),
            _mm_unpacklo_epi16(red_green, blue_alpha),
        )
    }
    let red_blue = _mm256_permute2x128_si256::<0x20>(red_green, blue_alpha);
    let green_alpha = _mm256_permute2x128_si256::<0x31>(red_green, blue_alpha);
    [
        mixed(_mm256_unpacklo_epi8(red_blue, green_alpha)),
        mixed(_mm256_unpackhi_epi8(red_blue, green_alpha)),
    ]
}

/// As [`super::packed`].
#[target_feature(enable = "avx2,bmi1,lzcnt")]
pub(super) fn packed(before: &[u8], after: &[u8], width: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if before == after || width == 0 {
        return out;
    }
    let row = width * 4;
    let none = vec![0; row];
    let greens = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        1, -1, 1, -1, 5, -1, 5, -1, 9, -1, 9, -1, 13, -1, 13, -1,
    ));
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
        for x in (0..row).step_by(BLOCK) {
            let (block_now, block_was) = (block(&now[x..]), block(&was[x..]));
            let moved = take(block_now, block_was);
            let any = _mm256_or_si256(moved[0], moved[1]);
            if _mm256_testz_si256(any, any) != 0 {
                if same == MOST_SAME {
                    out.extend_from_slice(&(SAME | (same - 1) << 2).to_le_bytes());
                    same = 0;
                }
                same += 1;
                continue;
            }
            if same > 0 {
                out.extend_from_slice(&(SAME | (same - 1) << 2).to_le_bytes());
                same = 0;
            }
            let (above, above_was) = (block(&now_above[x..]), block(&was_above[x..]));
            let below = take(block_now, above);
            let both = take(below, take(block_was, above_was));
            let mut best = (u32::MAX, 0, block_now, [0; 4]);
            // In the order of their kinds: before, above, both.
            for (kind, left) in (0..).zip([moved, below, both]) {
                let green = [
                    _mm256_shuffle_epi8(left[0], greens),
                    _mm256_shuffle_epi8(left[1], greens),
                ];
                for (kind, left) in [(kind, left), (kind | BY_GREEN, take(left, green))] {
                    let left = [folded(left[0]), folded(left[1])];
                    let each = widths(left);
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
            // As much as a block ever takes: its start, the bits of its
            // alpha, and eight planes of each colour.
            let mut made = [0; 3 + 8 * 2 * 4];
            made[..2].copy_from_slice(&start.to_le_bytes());
            let mut length = 2;
            if each[3] > 0 {
                made[2] = each[3] as u8;
                length = 3;
            }
            for (lane, bits) in lanes(left).into_iter().zip(each) {
                for bit in 0..bits {
                    // The bit is each byte's highest, of which one is made.
                    let highest = _mm_sll_epi16(lane, _mm_cvtsi32_si128(7 - bit as i32));
                    let plane = _mm_movemask_epi8(highest) as u16;
                    made[length..length + 2].copy_from_slice(&plane.to_le_bytes());
                    length += 2;
                }
            }
            out.extend_from_slice(&made[..length]);
        }
    }
    out
}

/// As [`super::unpack`].
#[target_feature(enable = "avx2,bmi1,lzcnt")]
pub(super) fn unpack(mut packed: &[u8], frame: &mut [u8], width: usize) {
    let row = width * 4;
    if packed.is_empty() || row == 0 {
        return;
    }
    let blocks = width.div_ceil(SIDE);
    let none = vec![0; row];
    // The row above, and the one it's at, as they were in the frame before.
    let (mut was_above, mut was) = (vec![0; row], vec![0; row]);
    // Whether the row above is as it was, and so stands for `was_above`.
    let mut stayed = true;
    let mut same = 0usize;
    for y in 0..frame.len() / row {
        if same >= blocks {
            same -= blocks;
            stayed = true;
            continue;
        }
        let (done, now) = frame.split_at_mut(y * row);
        let now = &mut now[..row];
        let above = if y == 0 {
            &none[..]
        } else {
            &done[(y - 1) * row..]
        };
        was.copy_from_slice(now);
        let before_above = if stayed { above } else { &was_above[..] };
        let mut x = 0;
        while x < row {
            if same > 0 {
                let run = same.min((row - x).div_ceil(BLOCK));
                same -= run;
                x += run * BLOCK;
                continue;
            }
            let Some((start, rest)) = packed.split_first_chunk() else {
                return;
            };
            packed = rest;
            let start = u16::from_le_bytes(*start);
            if start & 3 == SAME {
                same = usize::from(start >> 2) + 1;
                continue;
            }
            let mut alpha = 0;
            if start & ALPHA != 0
                && let Some((bits, rest)) = packed.split_first()
            {
                alpha = usize::from(*bits).min(8);
                packed = rest;
            }
            let bits = |by: u32| usize::from(start >> by & 15).min(8);
            let each = [bits(4), bits(8), bits(12), alpha];
            let blue = (each[0] + each[1]) * 2;
            let at = [0, each[0] * 2, blue, blue + each[2] * 2];
            let length = at[3] + alpha * 2;
            // Each colour is read as sixteen bytes, whatever it takes.
            let mut end = [0; 8 * 2 * 4 + 16];
            let from = match packed.first_chunk() {
                Some(from) => from,
                None => {
                    end[..packed.len()].copy_from_slice(packed);
                    &end
                }
            };
            packed = packed.get(length..).unwrap_or_default();
            let lane = |lane: usize| match from[at[lane]..].first_chunk() {
                Some(from) => planes(from, each[lane]),
                None => _mm_setzero_si128(),
            };
            let mut red_green = unfolded(turned(_mm256_set_m128i(lane(1), lane(0))));
            let mut blue_alpha = unfolded(turned(_mm256_set_m128i(lane(3), lane(2))));
            if start & BY_GREEN != 0 {
                let green = _mm256_permute2x128_si256::<0x81>(red_green, red_green);
                red_green = _mm256_add_epi8(red_green, green);
                blue_alpha = _mm256_add_epi8(blue_alpha, green);
            }
            let left = pixels(red_green, blue_alpha);
            let expected = match start & 3 {
                BEFORE => block(&now[x..]),
                ABOVE => block(&above[x..row]),
                _ => take(
                    add(block(&now[x..]), block(&above[x..row])),
                    block(&before_above[x..row]),
                ),
            };
            put(add(expected, left), &mut now[x..]);
            x += BLOCK;
        }
        std::mem::swap(&mut was, &mut was_above);
        stayed = false;
    }
}
