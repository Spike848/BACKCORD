//! [`super::one_by_one`] for processors with AVX2, the same to the byte: the
//! rows that go into one are added up first, whole, so a pixel is taken apart
//! once however many go into one.

use std::arch::x86_64::*;

use super::Windows;

/// The most rows of bytes a column's 16 bits add up.
const MOST: usize = 257;

/// Averages as [`super::one_by_one`] does, where the processor has AVX2 and
/// the sums have the room; false where it did nothing.
pub(super) fn averages<const N: usize>(
    pixels: &[[u8; N]],
    wide: usize,
    (across, down): (Windows<'_>, Windows<'_>),
    out: &mut [u8],
) -> bool {
    if !std::arch::is_x86_feature_detected!("avx2")
        || down.iter().any(|(top, bottom)| bottom - top > MOST)
    {
        return false;
    }
    let mut columns = vec![[0u16; N]; wide];
    for (&(top, bottom), out) in down.iter().zip(out.chunks_exact_mut(across.len() * 4)) {
        columns.fill([0; N]);
        for row in pixels[top * wide..bottom * wide].chunks_exact(wide) {
            // SAFETY: the processor has AVX2.
            #[allow(unsafe_code, reason = "vector instructions")]
            unsafe {
                if N == 4 {
                    add_clear(row.as_flattened(), columns.as_flattened_mut());
                } else {
                    add(row.as_flattened(), columns.as_flattened_mut());
                }
            }
        }
        // SAFETY: as above.
        #[allow(unsafe_code, reason = "vector instructions")]
        unsafe {
            share(&columns, across, bottom - top, out.as_chunks_mut().0);
        }
    }
    true
}

/// Adds a row's bytes to its columns.
#[target_feature(enable = "avx2")]
fn add(row: &[u8], columns: &mut [u16]) {
    for (column, value) in columns.iter_mut().zip(row) {
        *column += u16::from(*value);
    }
}

/// Adds a row of RGBA, premultiplied, to its columns.
#[target_feature(enable = "avx2")]
fn add_clear(row: &[u8], columns: &mut [u16]) {
    let (blocks, rest) = row.as_chunks::<32>();
    let (wides, lasts) = columns.as_chunks_mut::<32>();
    let opaque = _mm256_set1_epi32(0x00ff_ffff);
    // The alpha itself goes by 255, which leaves it as it is.
    let keep = _mm256_set1_epi64x(0x00ff_0000_0000_0000);
    let alphas = _mm256_setr_epi8(
        6, 7, 6, 7, 6, 7, 6, 7, 14, 15, 14, 15, 14, 15, 14, 15, 6, 7, 6, 7, 6, 7, 6, 7, 14, 15, 14,
        15, 14, 15, 14, 15,
    );
    let (half, one) = (_mm256_set1_epi16(127), _mm256_set1_epi16(1));
    for (block, wide) in blocks.iter().zip(wides) {
        // SAFETY: a block is 32 bytes, and a wide 32 times two.
        #[allow(unsafe_code, reason = "vector instructions")]
        let (pixels, sums) = unsafe {
            (
                _mm256_loadu_si256(block.as_ptr().cast()),
                [0, 16].map(|at| wide.as_mut_ptr().add(at).cast::<__m256i>()),
            )
        };
        let whole = _mm256_cmpeq_epi8(_mm256_or_si256(pixels, opaque), _mm256_set1_epi8(-1));
        let whole = _mm256_movemask_epi8(whole) == -1;
        let halves = [
            _mm256_cvtepu8_epi16(_mm256_castsi256_si128(pixels)),
            _mm256_cvtepu8_epi16(_mm256_extracti128_si256::<1>(pixels)),
        ];
        for (mut value, sum) in halves.into_iter().zip(sums) {
            if !whole {
                let by = _mm256_or_si256(_mm256_shuffle_epi8(value, alphas), keep);
                // Over 255, to the nearest: exact for all there are.
                value = _mm256_add_epi16(_mm256_mullo_epi16(value, by), half);
                let more = _mm256_add_epi16(_mm256_srli_epi16::<8>(value), one);
                value = _mm256_srli_epi16::<8>(_mm256_add_epi16(value, more));
            }
            // SAFETY: each is a half of its wide.
            #[allow(unsafe_code, reason = "vector instructions")]
            unsafe {
                _mm256_storeu_si256(sum, _mm256_add_epi16(_mm256_loadu_si256(sum), value));
            }
        }
    }
    for (pixel, sums) in rest.chunks_exact(4).zip(lasts.chunks_exact_mut(4)) {
        let alpha = u32::from(pixel[3]);
        for (at, sum) in sums.iter_mut().enumerate() {
            let value = u32::from(pixel[at]) * if at == 3 { 255 } else { alpha } + 127;
            *sum += ((value + 1 + (value >> 8)) >> 8) as u16;
        }
    }
}

/// Averages `rows` rows' columns `across` into pixels. In single precision a
/// whole number over another gives the same whole part as dividing them does:
/// there are 20 bits of an average's sum at the most, and where the quotient
/// isn't whole it's further from the next than it's rounded by.
#[target_feature(enable = "avx2")]
fn share<const N: usize>(
    columns: &[[u16; N]],
    across: Windows<'_>,
    rows: usize,
    out: &mut [[u8; 4]],
) {
    let over =
        |sum: __m128i, count: __m128| _mm_cvttps_epi32(_mm_div_ps(_mm_cvtepi32_ps(sum), count));
    let bytes = _mm_setr_epi8(0, 4, 8, 12, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1);
    for (&(first, end), out) in across.iter().zip(out) {
        let count = ((end - first) * rows) as u32;
        let mut sum = _mm_setzero_si128();
        for column in &columns[first..end] {
            let four = if N == 4 {
                // SAFETY: four times 16 bits are the eight bytes it reads.
                #[allow(unsafe_code, reason = "vector instructions")]
                unsafe {
                    _mm_loadl_epi64(column.as_ptr().cast())
                }
            } else {
                let (red, green) = (u64::from(column[0]), u64::from(column[1]));
                let blue = u64::from(column[2]);
                _mm_cvtsi64_si128((red | green << 16 | blue << 32).cast_signed())
            };
            sum = _mm_add_epi32(sum, _mm_cvtepu16_epi32(four));
        }
        if N == 3 {
            sum = _mm_insert_epi32::<3>(sum, (255 * count) as i32);
        }
        if count >= 4096 {
            let sums: [u32; 4] = [
                _mm_extract_epi32::<0>(sum),
                _mm_extract_epi32::<1>(sum),
                _mm_extract_epi32::<2>(sum),
                _mm_extract_epi32::<3>(sum),
            ]
            .map(i32::cast_unsigned);
            *out = super::straight(sums.map(|sum| (sum + count / 2) / count));
            continue;
        }
        let half = _mm_set1_epi32((count / 2) as i32);
        let mut average = over(_mm_add_epi32(sum, half), _mm_set1_ps(count as f32));
        let alpha = _mm_extract_epi32::<3>(average);
        if alpha == 0 {
            *out = [0; 4];
            continue;
        }
        if alpha != 255 {
            // The colours over their alpha, which itself stays.
            let whole = _mm_sub_epi32(_mm_slli_epi32::<8>(average), average);
            let whole = _mm_add_epi32(whole, _mm_set1_epi32(alpha / 2));
            let colours = over(whole, _mm_set1_ps(alpha as f32));
            let colours = _mm_min_epi32(colours, _mm_set1_epi32(255));
            average = _mm_insert_epi32::<3>(colours, alpha);
        }
        *out = _mm_cvtsi128_si32(_mm_shuffle_epi8(average, bytes)).to_le_bytes();
    }
}
