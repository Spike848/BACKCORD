//! High Contrast Focus: while the window's switch has it on, whatever has
//! the keys (a field, the composer, a dialog's button picked with Tab or
//! the arrows) is ringed in one strong colour and a thick line, in place of
//! the theme's thin accent. The window sets it (`mq10.rs`); the controls
//! read it as they draw.

use std::sync::atomic::{AtomicU64, Ordering};

use iced::{Border, Color, border};

/// The ring as packed: its colour's RGBA in the low 32 bits, its width in
/// tenths of a pixel above them; 0 while it's off.
static RING: AtomicU64 = AtomicU64::new(0);

/// Turns it on with `colour` and a line `width` pixels thick, or off.
pub fn set(ring: Option<(Color, f32)>) {
    let packed = ring.map_or(0, |(colour, width)| {
        let [r, g, b, a] = colour.into_rgba8();
        let tenths = (width.clamp(1.0, 8.0) * 10.0).round() as u64;
        (tenths << 32) | u64::from(u32::from_be_bytes([r, g, b, a]))
    });
    RING.store(packed, Ordering::Relaxed);
}

/// The ring's colour and width, while it's on.
pub fn ring() -> Option<(Color, f32)> {
    let packed = RING.load(Ordering::Relaxed);
    if packed == 0 {
        return None;
    }
    let [r, g, b, a] = (packed as u32).to_be_bytes();
    Some((
        Color::from_rgba8(r, g, b, f32::from(a) / 255.0),
        (packed >> 32) as f32 / 10.0,
    ))
}

/// The border of something that has the keys: the strong ring while it's
/// on, else `usual`.
pub fn focused(usual: Border) -> Border {
    match ring() {
        Some((color, width)) => Border {
            color,
            width,
            radius: usual.radius,
        },
        None => usual,
    }
}

/// The border of something that has the keys, rounded by `radius`, when
/// it has no ring of its own: the strong ring, or none.
pub fn bare(radius: impl Into<border::Radius>) -> Option<Border> {
    ring().map(|(color, width)| Border {
        color,
        width,
        radius: radius.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_goes_there_and_back_and_off() {
        set(Some((Color::from_rgb8(0xff, 0xd4, 0x00), 3.0)));
        let (colour, width) = ring().expect("on");
        assert_eq!(colour.into_rgba8(), [0xff, 0xd4, 0x00, 0xff]);
        assert!((width - 3.0).abs() < 0.01);
        let usual = Border::default().rounded(6);
        assert!((focused(usual).width - 3.0).abs() < 0.01);
        set(None);
        assert_eq!(ring(), None);
        assert_eq!(focused(usual), usual);
        assert_eq!(bare(4.0), None);
    }
}
