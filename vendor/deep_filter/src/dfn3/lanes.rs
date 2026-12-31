//! Eight values at once, as the networks' sums (`super::run`) take them, by
//! what the processor has. A module each, of the same names.

/// AVX, a product and its sum rounded once together, as FMA does.
pub mod fused {
    pub use super::apart::{
        add, add_up, div, greater, lesser, mul, read, settled, splat, write, zero, Eight, TOGETHER,
    };
    pub use std::arch::x86_64::_mm256_fmadd_ps as by_add;
}

/// AVX, a product rounded before it's added.
pub mod apart {
    use std::arch::x86_64::*;

    /// How many sums a matrix is read once for: more than fit the registers,
    /// yet reading it is what takes the time.
    pub const TOGETHER: usize = 4;

    // `greater` and `lesser` give their second where the first is no number.
    pub use std::arch::x86_64::{
        __m256 as Eight, _mm256_add_ps as add, _mm256_div_ps as div, _mm256_loadu_ps as read,
        _mm256_max_ps as greater, _mm256_min_ps as lesser, _mm256_mul_ps as mul,
        _mm256_set1_ps as splat, _mm256_setzero_ps as zero, _mm256_storeu_ps as write,
    };

    /// `a` by `b`, and `sum`.
    #[target_feature(enable = "avx")]
    #[inline]
    pub fn by_add(a: Eight, b: Eight, sum: Eight) -> Eight {
        _mm256_add_ps(_mm256_mul_ps(a, b), sum)
    }

    /// Values too small to be normal as 0 of their sign, as tract's curves
    /// have the processor take them.
    #[target_feature(enable = "avx")]
    #[inline]
    pub fn settled(x: Eight) -> Eight {
        let size = _mm256_andnot_ps(_mm256_set1_ps(-0.0), x);
        let tiny = _mm256_cmp_ps::<_CMP_LT_OQ>(size, _mm256_set1_ps(f32::MIN_POSITIVE));
        _mm256_andnot_ps(_mm256_and_ps(tiny, size), x)
    }

    #[target_feature(enable = "avx")]
    #[inline]
    pub fn add_up(lanes: [Eight; 4]) -> f32 {
        let [a, b, c, d] = lanes;
        let all = _mm256_add_ps(_mm256_add_ps(a, b), _mm256_add_ps(c, d));
        let four = _mm_add_ps(_mm256_castps256_ps128(all), _mm256_extractf128_ps::<1>(all));
        let two = _mm_add_ps(four, _mm_movehl_ps(four, four));
        _mm_cvtss_f32(_mm_add_ss(two, _mm_shuffle_ps::<1>(two, two)))
    }
}

/// SSE2, which every x86-64 processor has, two fours for each eight.
pub mod halves {
    use std::arch::x86_64::*;

    pub type Eight = [__m128; 2];
    pub const TOGETHER: usize = 2;

    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn zero() -> Eight {
        [_mm_setzero_ps(); 2]
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn splat(x: f32) -> Eight {
        [_mm_set1_ps(x); 2]
    }

    /// # Safety
    /// `from` is the first of eight values to read.
    #[target_feature(enable = "sse2")]
    #[inline]
    pub unsafe fn read(from: *const f32) -> Eight {
        // SAFETY: the caller has eight there.
        unsafe { [_mm_loadu_ps(from), _mm_loadu_ps(from.add(4))] }
    }

    /// # Safety
    /// `to` is the first of eight values to write.
    #[target_feature(enable = "sse2")]
    #[inline]
    pub unsafe fn write(to: *mut f32, x: Eight) {
        // SAFETY: the caller has room for eight there.
        unsafe {
            _mm_storeu_ps(to, x[0]);
            _mm_storeu_ps(to.add(4), x[1]);
        }
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn add(a: Eight, b: Eight) -> Eight {
        [_mm_add_ps(a[0], b[0]), _mm_add_ps(a[1], b[1])]
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn mul(a: Eight, b: Eight) -> Eight {
        [_mm_mul_ps(a[0], b[0]), _mm_mul_ps(a[1], b[1])]
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn div(a: Eight, b: Eight) -> Eight {
        [_mm_div_ps(a[0], b[0]), _mm_div_ps(a[1], b[1])]
    }

    /// The greater of each, and `b`'s where `a`'s is no number.
    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn greater(a: Eight, b: Eight) -> Eight {
        [_mm_max_ps(a[0], b[0]), _mm_max_ps(a[1], b[1])]
    }

    /// The lesser of each, and `b`'s where `a`'s is no number.
    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn lesser(a: Eight, b: Eight) -> Eight {
        [_mm_min_ps(a[0], b[0]), _mm_min_ps(a[1], b[1])]
    }

    /// `a` by `b`, and `sum`.
    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn by_add(a: Eight, b: Eight, sum: Eight) -> Eight {
        add(mul(a, b), sum)
    }

    /// As `super::apart::settled`.
    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn settled(x: Eight) -> Eight {
        let mut out = x;
        for at in 0..2 {
            let size = _mm_andnot_ps(_mm_set1_ps(-0.0), x[at]);
            let tiny = _mm_cmplt_ps(size, _mm_set1_ps(f32::MIN_POSITIVE));
            out[at] = _mm_andnot_ps(_mm_and_ps(tiny, size), x[at]);
        }
        out
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    pub fn add_up(lanes: [Eight; 4]) -> f32 {
        let [a, b, c, d] = lanes;
        let all = add(add(a, b), add(c, d));
        let four = _mm_add_ps(all[0], all[1]);
        let two = _mm_add_ps(four, _mm_movehl_ps(four, four));
        _mm_cvtss_f32(_mm_add_ss(two, _mm_shuffle_ps::<1>(two, two)))
    }
}
