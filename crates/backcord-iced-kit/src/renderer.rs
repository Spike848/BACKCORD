//! Which renderer draws: tiny-skia on the CPU or wgpu on the GPU, both in
//! the one build, chosen once as BACKCORD starts (`choose`), before any
//! picture is made, as each takes its pixels in its own format. The CPU's
//! unless chosen otherwise, as the tests draw.

use std::sync::atomic::{AtomicBool, Ordering};

static GPU: AtomicBool = AtomicBool::new(false);

/// Draws with the GPU, or on the CPU: only that renderer may start when
/// the window opens, so a GPU that can't start is the window's error,
/// not a window drawn on the CPU from pictures made for the GPU.
pub fn choose(gpu: bool) {
    GPU.store(gpu, Ordering::Relaxed);
    iced_wgpu::set_enabled(gpu);
    iced_tiny_skia::set_enabled(!gpu);
    iced_runtime::sheet::set_composed(gpu);
    // What the GPU reports, in BACKCORD's log rather than a panic.
    iced_wgpu::set_error_report(|error| tracing::error!(target: "backcord::gpu", "{error}"));
}

/// Whether the GPU draws: pictures are then straight RGBA, as wgpu uploads
/// them; on the CPU, premultiplied BGRA, as tiny-skia copies them.
pub fn gpu() -> bool {
    GPU.load(Ordering::Relaxed)
}

/// How round corners are drawn, in hundredths of how they're asked for:
/// 0 square, 100 as asked, up to 200. Circles and pills stay round.
static CORNERS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// A corner's `radius` as Appearance's corner roundness draws it, for what
/// the client cuts itself (a video's corners): scaled, up to `most`.
pub fn corner(radius: f32, most: f32) -> f32 {
    let scale = CORNERS.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0;
    (radius * scale).min(most).max(0.0)
}

pub fn set_corners(percent: u32) {
    CORNERS.store(percent.min(200), std::sync::atomic::Ordering::Relaxed);
    iced_wgpu::set_corner_scale(percent);
    iced_tiny_skia::set_corner_scale(percent);
}

thread_local! {
    /// How much of its alpha what's drawn now keeps ([`faded`]).
    static FADE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// Draws what `draw` does at `alpha` of its own: quads, words and
/// pictures (the renderers' `fade.rs`). A fade inside another takes its
/// part of that one's.
pub fn faded<T>(alpha: f32, draw: impl FnOnce() -> T) -> T {
    let set = |alpha: f32| {
        FADE.set(alpha);
        iced_wgpu::set_fade(alpha);
        iced_tiny_skia::set_fade(alpha);
    };
    let outer = FADE.get();
    set(outer * alpha.clamp(0.0, 1.0));
    let drawn = draw();
    set(outer);
    drawn
}

/// What was drawn, to draw it again once it's gone (the renderers'
/// `ghost.rs`).
#[derive(Clone, Debug)]
pub enum Recording {
    Gpu(iced_wgpu::ghost::Recording),
    Cpu(iced_tiny_skia::ghost::Recording),
}

/// Records what `draw` draws, as it draws it. One inside another is in
/// that one too, unless it's `apart`.
pub fn record(apart: bool, draw: impl FnOnce()) -> Recording {
    RECORDING.set(RECORDING.get() + 1);
    let recorded = if gpu() {
        Recording::Gpu(iced_wgpu::ghost::record(apart, draw))
    } else {
        Recording::Cpu(iced_tiny_skia::ghost::record(apart, draw))
    };
    RECORDING.set(RECORDING.get() - 1);
    recorded
}

thread_local! {
    /// How many recordings are being made, one in another ([`record`]).
    static RECORDING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Whether what's drawn now is drawn as it is and only now: neither faded
/// ([`faded`]) nor recorded to fade later ([`record`]). Words whose spans
/// have colours of their own don't fade on the GPU (its `fade.rs`).
pub fn plain() -> bool {
    FADE.get() >= 1.0 && RECORDING.get() == 0
}

/// Draws what `draw` does, a popup's card: recorded ([`record`]), it goes
/// smaller about `about` as it closes ([`replay_shut`]), and what's round it
/// only fades.
pub fn card(about: iced::Point, draw: impl FnOnce()) {
    if RECORDING.get() == 0 {
        draw();
    } else if gpu() {
        iced_wgpu::ghost::card(about, draw);
    } else {
        iced_tiny_skia::ghost::card(about, draw);
    }
}

/// Draws `recording` again, at `alpha` of what it had.
pub fn replay(recording: &Recording, renderer: &mut iced::Renderer, alpha: f32) {
    replay_shut(recording, renderer, alpha, 1.0);
}

/// As [`replay`], the cards in it ([`card`]) at `size` of theirs.
pub fn replay_shut(recording: &Recording, renderer: &mut iced::Renderer, alpha: f32, size: f32) {
    match recording {
        Recording::Gpu(recording) => {
            iced_wgpu::ghost::replay(recording, renderer, alpha, size);
        }
        Recording::Cpu(recording) => {
            iced_tiny_skia::ghost::replay(recording, renderer, alpha, size);
        }
    }
}

static ROUNDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// How round circles and pills are now, for what the client draws itself
/// (status dots): 0 square, 100 round.
pub fn rounds() -> u32 {
    ROUNDS.load(std::sync::atomic::Ordering::Relaxed)
}

/// A radius that keeps a circle round whatever the roundness sliders say
/// (the renderers' `corners::ALWAYS_ROUND`): an avatar under a decoration,
/// which is drawn for a round one.
pub const ALWAYS_ROUND: f32 = 1.0e5;

/// How round circles and pills are (avatars, dots, server icons), in
/// hundredths: 0 square, 100 round.
pub fn set_rounds(percent: u32) {
    ROUNDS.store(percent.min(100), std::sync::atomic::Ordering::Relaxed);
    iced_wgpu::set_round_scale(percent);
    iced_tiny_skia::set_round_scale(percent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_inside_another_takes_its_part_and_ends_with_it() {
        let now = || FADE.get();
        let (inner, after) = faded(0.5, || (faded(0.5, now), now()));
        assert_eq!((inner, after, now()), (0.25, 0.5, 1.0));
    }

    #[test]
    fn a_fade_and_a_recording_arent_plain_drawing_and_what_follows_is() {
        assert!(plain());
        assert!(!faded(0.5, plain));
        let inside = std::cell::Cell::new(true);
        let _ = record(false, || inside.set(plain()));
        assert!(!inside.get());
        assert!(plain());
    }
}
