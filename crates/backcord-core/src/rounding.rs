//! `roundf`, what `f32::round` calls on Windows, without the detours the C
//! runtime's takes: it looks at the number's class and raises flags nobody
//! reads, and drawing rounds each edge and glyph it places. In its place for
//! all of BACKCORD, as the linker finds it before the C runtime's.

/// `value` rounded to the nearest whole number, halves away from zero, to
/// the bit what the C runtime gives.
#[cfg_attr(windows, unsafe(no_mangle))]
pub extern "C" fn roundf(value: f32) -> f32 {
    /// The largest number under a half: a half itself would take the number
    /// just under one half up to one.
    const HALF: f32 = 0.499_999_97;
    /// From here on every number is whole.
    const WHOLE: f32 = 8_388_608.0;
    if value.abs() < WHOLE {
        // SAFETY: under WHOLE it fits an i32, and is a number.
        let cut: i32 = unsafe { (value + HALF.copysign(value)).to_int_unchecked() };
        return (cut as f32).copysign(value);
    }
    value
}

#[cfg(test)]
mod tests {
    /// Every step-th number there is, as the standard library rounds it.
    fn same(step: usize) {
        std::thread::scope(|scope| {
            for part in 0..16_u32 {
                scope.spawn(move || {
                    for low in (0..1 << 28).step_by(step) {
                        let value = f32::from_bits(part << 28 | low);
                        let (ours, theirs) = (super::roundf(value), value.round());
                        assert!(
                            ours.to_bits() == theirs.to_bits()
                                || (ours.is_nan() && theirs.is_nan()),
                            "{value:e}: {ours} and not {theirs}"
                        );
                    }
                });
            }
        });
    }

    #[test]
    fn it_rounds_as_the_standard_library_does() {
        same(509);
        for value in [0.5, 0.499_999_97, 1.5, 2.5, 4_194_304.5, 8_388_607.5, 0.0] {
            assert_eq!(super::roundf(value), f32::round(value));
            assert_eq!(
                super::roundf(-value).to_bits(),
                f32::round(-value).to_bits()
            );
        }
    }

    /// All four billion of them.
    #[test]
    #[ignore = "takes some seconds with optimizations, minutes without"]
    fn it_rounds_every_number_there_is_the_same() {
        same(1);
    }
}
