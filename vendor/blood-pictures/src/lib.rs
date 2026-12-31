//! Pictures decoded by the Blood language's own decoders (<https://blood-lang.org>):
//! the same pixels as the `image` crate's (a JPEG's as libjpeg-turbo's, up to 3
//! from it), a WebP's in about half the time.
//! They're on Windows alone, need a processor with AVX2 (2013 and later) and
//! refuse what they don't know; the caller has its own decoder for the rest.

/// The JPEG, PNG or still WebP in `data`, whose head says it's `width` by
/// `height`, as RGBA with straight alpha. None when this decoder can't.
pub fn picture(data: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    #[cfg(all(windows, target_env = "msvc", target_arch = "x86_64"))]
    {
        unsafe extern "C" {
            fn backcord_picture(
                data: *const u8,
                data_len: usize,
                out: *mut u8,
                out_len: usize,
            ) -> u32;
        }
        if !able() || data.is_empty() || width == 0 || height == 0 {
            return None;
        }
        let pixels = u64::from(width).checked_mul(u64::from(height))?;
        let len = usize::try_from(pixels.checked_mul(4)?).ok()?;
        let mut out = vec![0; len];
        // SAFETY: both slices live through the call and don't overlap. It
        // writes at most `len` bytes and keeps neither pointer.
        let done = unsafe { backcord_picture(data.as_ptr(), data.len(), out.as_mut_ptr(), len) };
        (done == 1).then_some(out)
    }
    #[cfg(not(all(windows, target_env = "msvc", target_arch = "x86_64")))]
    {
        let _ = (data, width, height);
        None
    }
}

/// Blood builds for x86-64-v3.
#[cfg(all(windows, target_env = "msvc", target_arch = "x86_64"))]
fn able() -> bool {
    is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("bmi1")
        && is_x86_feature_detected!("bmi2")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("lzcnt")
        && is_x86_feature_detected!("movbe")
}
