//! [`super::i420_to_rgba`]'s rows for processors with AVX2, the same to the
//! byte: each sum adds the same products in the same order, each rounded by
//! itself (so without FMA), eight pixels at a time. The compiler made four at
//! a time of the blending and one of the rest, as each pixel reads texels of
//! its own.

use std::{arch::x86_64::*, ops::Range};

use super::{Matrix, Runs};

/// The pixels of a block, worked out at once.
const BLOCK: usize = 8;
/// How many values more than its columns a blended row has room for.
pub(super) const ROOM: usize = BLOCK;

/// Whether this processor has what [`Rows`] needs.
pub(super) fn able() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
}

/// One axis's [`Runs`] as blocks read them. The last block's pixels past the
/// picture read its first texel, weighing nothing.
struct Blocks {
    width: usize,
    /// Each pixel is its own texel, whole.
    whole: bool,
    first: Vec<[i32; BLOCK]>,
    /// Of a block, each texel's eight weights; for a `width` of 2, in the
    /// order the block's texels are loaded in.
    weights: Vec<[f32; BLOCK]>,
}

impl Blocks {
    fn of(runs: &Runs, chroma: bool) -> Self {
        let (width, count) = (runs.width, runs.first.len());
        let weight = |pixel: usize, texel: usize| {
            let at = pixel * width + texel;
            if pixel < count { runs.weights[at] } else { 0.0 }
        };
        let mut blocks = Self {
            width,
            whole: !chroma && runs.is_identity(),
            first: Vec::with_capacity(count.div_ceil(BLOCK)),
            weights: Vec::new(),
        };
        for start in (0..count).step_by(BLOCK) {
            blocks.first.push(std::array::from_fn(|lane| {
                runs.first
                    .get(start + lane)
                    .map_or(0, |&first| first as i32)
            }));
            let mut add = |of: &dyn Fn(usize) -> (usize, usize)| {
                blocks.weights.push(std::array::from_fn(|lane| {
                    let (pixel, texel) = of(lane);
                    weight(start + pixel, texel)
                }));
            };
            if width == 2 && chroma {
                // Two pixels a vector, four apart: each weight twice, for Cb
                // and Cr.
                for pixel in 0..4 {
                    add(&|lane| (pixel + lane / 4 * 4, lane / 2 % 2));
                }
            } else if width == 2 {
                // Pixels 0, 1, 4 and 5, then 2, 3, 6 and 7.
                for pixel in [0, 2] {
                    add(&|lane| (pixel + lane / 4 * 4 + lane / 2 % 2, lane % 2));
                }
            } else {
                for texel in 0..width {
                    add(&|lane| (lane, texel));
                }
            }
        }
        blocks
    }
}

/// What every row of a picture is made with.
pub(super) struct Rows {
    luma: Blocks,
    chroma: Blocks,
    codes: Matrix,
}

impl Rows {
    pub(super) fn of(luma: &Runs, chroma: &Runs, codes: Matrix) -> Self {
        Self {
            luma: Blocks::of(luma, false),
            chroma: Blocks::of(chroma, true),
            codes,
        }
    }

    /// Whether `y` and `uv`, blended rows, hold all the blocks read.
    fn within(&self, y: &[f32], uv: &[f32]) -> bool {
        let reach = |blocks: &Blocks| {
            let last = blocks.first.as_flattened().iter().max();
            last.map_or(0, |&first| first as usize + blocks.width)
        };
        let luma = if self.luma.whole {
            self.luma.first.len() * BLOCK
        } else {
            reach(&self.luma)
        };
        y.len() >= luma && uv.len() >= reach(&self.chroma) * 2
    }

    /// Blends and draws the rows `band` into `out`, `width` pixels a row.
    /// `planes` are Y, Cb and Cr with their strides; `rows` gives a row's
    /// samples in the luma and in the chroma, and `columns` are those read of
    /// each.
    #[target_feature(enable = "avx2")]
    pub(super) fn draw<'a>(
        &self,
        band: Range<usize>,
        out: &mut [u8],
        width: usize,
        planes: [(&[u8], usize); 3],
        rows: impl Fn(usize) -> [&'a [(u32, f32)]; 2],
        columns: [Range<usize>; 2],
    ) {
        let [luma, chroma] = columns;
        let mut y = vec![0.0f32; luma.len() + self.luma.width + ROOM];
        let mut uv = vec![0.0f32; (chroma.len() + self.chroma.width) * 2];
        assert!(self.within(&y, &uv) && self.luma.first.len() == width.div_ceil(BLOCK));
        for (row, line) in band.zip(out.chunks_exact_mut(width * 4)) {
            let [in_luma, in_chroma] = rows(row);
            blend(&mut y[..luma.len()], planes[0], in_luma, &luma);
            blend_pairs(
                &mut uv[..chroma.len() * 2],
                [planes[1], planes[2]],
                in_chroma,
                &chroma,
            );
            let (blocks, rest) = line.as_chunks_mut::<{ BLOCK * 4 }>();
            for (index, to) in blocks.iter_mut().enumerate() {
                // SAFETY: the blended rows hold every block, as asserted.
                *to = unsafe { self.block(index, &y, &uv) };
            }
            if !rest.is_empty() {
                // SAFETY: as above: the blocks are the width's, rounded up.
                let last = unsafe { self.block(blocks.len(), &y, &uv) };
                rest.copy_from_slice(&last[..rest.len()]);
            }
        }
    }

    /// The eight pixels of block `index`.
    ///
    /// # Safety
    /// `index` is one of the blocks, and [`Self::within`] said `y` and `uv`
    /// hold them.
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn block(&self, index: usize, y: &[f32], uv: &[f32]) -> [u8; BLOCK * 4] {
        // SAFETY: the caller's promise, for both.
        let (luma, [cb, cr]) = unsafe {
            (
                luma(&self.luma, index, y.as_ptr()),
                chroma(&self.chroma, index, uv.as_ptr()),
            )
        };
        let codes = &self.codes;
        let by = |value, factor: f32| _mm256_mul_ps(value, _mm256_set1_ps(factor));
        let half = |value, offset: f32| _mm256_add_ps(value, _mm256_set1_ps(offset));
        let l = by(luma, codes.y);
        let red = half(_mm256_add_ps(l, by(cr, codes.cr_r)), codes.offset[0]);
        let green = _mm256_add_ps(_mm256_add_ps(l, by(cb, codes.cb_g)), by(cr, codes.cr_g));
        let green = half(green, codes.offset[1]);
        let blue = half(_mm256_add_ps(l, by(cb, codes.cb_b)), codes.offset[2]);
        let code = |value| {
            let value = _mm256_max_ps(value, _mm256_setzero_ps());
            _mm256_cvttps_epi32(_mm256_min_ps(value, _mm256_set1_ps(255.0)))
        };
        let pixels = _mm256_or_si256(
            _mm256_or_si256(code(red), _mm256_slli_epi32::<8>(code(green))),
            _mm256_or_si256(
                _mm256_slli_epi32::<16>(code(blue)),
                _mm256_set1_epi32(0xff00_0000_u32 as i32),
            ),
        );
        let mut to = [0; BLOCK * 4];
        // SAFETY: as many bytes as a vector has.
        unsafe { _mm256_storeu_si256(to.as_mut_ptr().cast(), pixels) };
        to
    }
}

/// The eight sums of block `index` of the row at `y`.
///
/// # Safety
/// Each pixel's texels are in the row.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn luma(blocks: &Blocks, index: usize, y: *const f32) -> __m256 {
    // SAFETY: the caller's promise; the weights are `width` vectors a block.
    unsafe {
        if blocks.whole {
            return _mm256_loadu_ps(y.add(index * BLOCK));
        }
        let first = blocks.first.get_unchecked(index);
        let weights = blocks.weights.as_ptr().add(index * blocks.width);
        let weight = |at: usize| _mm256_loadu_ps(weights.add(at).cast());
        if blocks.width == 2 {
            let four = |a: usize, b: usize| {
                let from = |lane: usize| y.add(first[lane] as usize).cast::<f64>();
                _mm_castpd_ps(_mm_loadh_pd(_mm_load_sd(from(a)), from(b)))
            };
            let one = _mm256_mul_ps(_mm256_set_m128(four(4, 5), four(0, 1)), weight(0));
            let two = _mm256_mul_ps(_mm256_set_m128(four(6, 7), four(2, 3)), weight(1));
            return _mm256_add_ps(
                _mm256_shuffle_ps::<0x88>(one, two),
                _mm256_shuffle_ps::<0xdd>(one, two),
            );
        }
        let first = _mm256_loadu_si256(first.as_ptr().cast());
        let texel = |at| _mm256_mul_ps(_mm256_i32gather_ps::<4>(y.add(at), first), weight(at));
        let mut sum = texel(0);
        for at in 1..blocks.width {
            sum = _mm256_add_ps(sum, texel(at));
        }
        sum
    }
}

/// As [`luma`] of a row of Cb and Cr side by side: the sums of each.
///
/// # Safety
/// As [`luma`].
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn chroma(blocks: &Blocks, index: usize, uv: *const f32) -> [__m256; 2] {
    // SAFETY: the caller's promise; the weights are `width` vectors a block,
    // or 4 where that's 2.
    unsafe {
        let first = blocks.first.get_unchecked(index);
        if blocks.width == 2 {
            let weights = blocks.weights.as_ptr().add(index * 4);
            let two = |at: usize| {
                let from = |lane: usize| _mm_loadu_ps(uv.add(first[lane] as usize * 2));
                let texels = _mm256_set_m128(from(at + 4), from(at));
                _mm256_castps_pd(_mm256_mul_ps(
                    texels,
                    _mm256_loadu_ps(weights.add(at).cast()),
                ))
            };
            // Each pixel's two texels added, Cb and Cr by themselves.
            let four = |a, b| {
                _mm256_add_ps(
                    _mm256_castpd_ps(_mm256_unpacklo_pd(a, b)),
                    _mm256_castpd_ps(_mm256_unpackhi_pd(a, b)),
                )
            };
            let (one, other) = (four(two(0), two(1)), four(two(2), two(3)));
            return [
                _mm256_shuffle_ps::<0x88>(one, other),
                _mm256_shuffle_ps::<0xdd>(one, other),
            ];
        }
        let weights = blocks.weights.as_ptr().add(index * blocks.width);
        let (low, high) = first.split_at(4);
        let low = _mm_loadu_si128(low.as_ptr().cast());
        let high = _mm_loadu_si128(high.as_ptr().cast());
        let mut sums = [_mm256_setzero_ps(); 2];
        for at in 0..blocks.width {
            let from = uv.add(at * 2).cast::<f64>();
            let low = _mm256_castpd_ps(_mm256_i32gather_pd::<8>(from, low));
            let high = _mm256_castpd_ps(_mm256_i32gather_pd::<8>(from, high));
            let in_order =
                |of| _mm256_castpd_ps(_mm256_permute4x64_pd::<0xd8>(_mm256_castps_pd(of)));
            let texels = [
                in_order(_mm256_shuffle_ps::<0x88>(low, high)),
                in_order(_mm256_shuffle_ps::<0xdd>(low, high)),
            ];
            let weight = _mm256_loadu_ps(weights.add(at).cast());
            for (sum, texel) in sums.iter_mut().zip(texels) {
                *sum = _mm256_add_ps(*sum, _mm256_mul_ps(texel, weight));
            }
        }
        sums
    }
}

/// [`super::blend_rows`].
#[inline]
#[target_feature(enable = "avx2")]
fn blend(
    blended: &mut [f32],
    (plane, stride): (&[u8], usize),
    rows: &[(u32, f32)],
    columns: &Range<usize>,
) {
    let line = |row: u32| &plane[row as usize * stride..][columns.clone()];
    let whole = blended.len() / BLOCK * BLOCK;
    // A row or two make most pictures: read together, they're added without
    // going through memory.
    for (nth, rows) in rows.chunks(2).enumerate() {
        let (one, by_one) = (line(rows[0].0), rows[0].1);
        let two = rows.get(1).map(|&(row, weight)| (line(row), weight));
        for at in (0..whole).step_by(BLOCK) {
            // SAFETY: each line is as long as `blended`, which has eight
            // values from `at` on.
            unsafe {
                let eight = |line: &[u8], weight: f32| {
                    let bytes = _mm_loadl_epi64(line.as_ptr().add(at).cast());
                    let values = _mm256_cvtepi32_ps(_mm256_cvtepu8_epi32(bytes));
                    _mm256_mul_ps(_mm256_set1_ps(weight), values)
                };
                let to = blended.as_mut_ptr().add(at);
                let mut sum = eight(one, by_one);
                if nth > 0 {
                    sum = _mm256_add_ps(_mm256_loadu_ps(to), sum);
                }
                if let Some((two, by_two)) = two {
                    sum = _mm256_add_ps(sum, eight(two, by_two));
                }
                _mm256_storeu_ps(to, sum);
            }
        }
    }
    if rows.is_empty() {
        blended.fill(0.0);
        return;
    }
    let rest = columns.start + whole..columns.end;
    super::blend_rows(&mut blended[whole..], plane, stride, rows, rest);
}

/// [`super::blend_pairs`].
#[inline]
#[target_feature(enable = "avx2")]
fn blend_pairs(
    pairs: &mut [f32],
    planes: [(&[u8], usize); 2],
    rows: &[(u32, f32)],
    columns: &Range<usize>,
) {
    let lines =
        |row: u32| planes.map(|(plane, stride)| &plane[row as usize * stride..][columns.clone()]);
    let whole = columns.len() / BLOCK * BLOCK;
    for (nth, &(row, weight)) in rows.iter().enumerate() {
        let [one, other] = lines(row);
        let weight = _mm256_set1_ps(weight);
        for at in (0..whole).step_by(BLOCK) {
            // SAFETY: each line has eight bytes from `at` on, and `pairs`
            // twice as many values.
            unsafe {
                let one = _mm_loadl_epi64(one.as_ptr().add(at).cast());
                let other = _mm_loadl_epi64(other.as_ptr().add(at).cast());
                let both = _mm_unpacklo_epi8(one, other);
                for (half, bytes) in [both, _mm_srli_si128::<8>(both)].into_iter().enumerate() {
                    let values = _mm256_cvtepi32_ps(_mm256_cvtepu8_epi32(bytes));
                    let mut sum = _mm256_mul_ps(weight, values);
                    let to = pairs.as_mut_ptr().add(at * 2 + half * BLOCK);
                    if nth > 0 {
                        sum = _mm256_add_ps(_mm256_loadu_ps(to), sum);
                    }
                    _mm256_storeu_ps(to, sum);
                }
            }
        }
    }
    if rows.is_empty() {
        pairs.fill(0.0);
        return;
    }
    let rest = columns.start + whole..columns.end;
    let [(one, by_one), (other, by_other)] = planes;
    super::blend_pairs(
        &mut pairs[whole * 2..],
        (one, other),
        (by_one, by_other),
        rows,
        rest,
    );
}
