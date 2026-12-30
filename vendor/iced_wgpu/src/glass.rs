//! BACKCORD port: a small copy of a window as it's drawn, for the frosted
//! glass over it, taken with a frame rather than instead of one. Stock's
//! screenshot draws the window apart, waits for the GPU and copies every
//! pixel on the window's thread: 25 ms at 3440 by 1380, four frames of a
//! 160 Hz screen. Here the frame is drawn once more into a texture as it's
//! presented, and a thread waits for its pixels and makes them small.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::core::{Color, Size};
use crate::graphics::Viewport;

/// The longest side a copy keeps, about: whole steps of the window's.
const LONGEST: usize = 640;

/// How often the thread looks for the pixels, and for how long at most.
const LOOK: Duration = Duration::from_millis(2);
const WITHIN: Duration = Duration::from_secs(1);

/// A window's copy, opaque RGBA, and the size it was taken at in units.
#[derive(Clone, Debug)]
pub struct Taken {
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<Vec<u8>>,
    pub window: Size,
}

/// What's told once the frame is drawn, and once its copy is made.
struct Asked {
    window: Size,
    drawn: Box<dyn FnOnce() + Send>,
    made: Box<dyn FnOnce(Option<Taken>) + Send>,
}

static ASKED: Mutex<Option<Asked>> = Mutex::new(None);

/// A frame's pixels on their way.
struct Coming {
    asked: Asked,
    buffer: wgpu::Buffer,
    size: Size<u32>,
    row: u32,
    swapped: bool,
}

thread_local! {
    static COMING: RefCell<Option<Coming>> = const { RefCell::new(None) };
}

/// Takes a copy of the window of this size, in units, with its next frame.
/// `drawn` is called once that's on its way, `made` from another thread
/// with the copy, or without one when it couldn't be read.
pub fn ask(
    window: Size,
    drawn: impl FnOnce() + Send + 'static,
    made: impl FnOnce(Option<Taken>) + Send + 'static,
) {
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Asked {
        window,
        drawn: Box::new(drawn),
        made: Box::new(made),
    });
}

/// The copy asked for, if no frame took it yet, isn't wanted any more.
pub fn forget() {
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// Whether two sizes in units are one window's, rounded to its pixels.
fn same_window(a: Size, b: Size) -> bool {
    (a.width - b.width).abs() < 2.0 && (a.height - b.height).abs() < 2.0
}

/// Whether a copy of the window of `viewport` waits for its next frame.
pub(crate) fn wanted(viewport: &Viewport) -> bool {
    ASKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|asked| same_window(asked.window, viewport.logical_size()))
}

/// As a frame of `viewport` is drawn: where to draw it again, if its copy
/// was asked for.
pub(crate) fn target(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    viewport: &Viewport,
) -> Option<wgpu::Texture> {
    let size = viewport.physical_size();
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    let wanted = asked
        .as_ref()
        .is_some_and(|asked| same_window(asked.window, viewport.logical_size()));
    if !wanted || size.width == 0 || size.height == 0 {
        return None;
    }
    let swapped = match format.remove_srgb_suffix() {
        wgpu::TextureFormat::Bgra8Unorm => true,
        wgpu::TextureFormat::Rgba8Unorm => false,
        // No other is read: the glass goes without.
        _ => {
            *asked = None;
            return None;
        }
    };
    let asked = asked.take()?;
    let row = (size.width * 4)
        .next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("backcord glass"),
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("backcord glass pixels"),
        size: u64::from(row) * u64::from(size.height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    COMING.set(Some(Coming {
        asked,
        buffer,
        size,
        row,
        swapped,
    }));
    Some(texture)
}

fn extent(size: Size<u32>) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: size.width,
        height: size.height,
        depth_or_array_layers: 1,
    }
}

/// The frame was drawn into `texture` too: its pixels are copied out.
pub(crate) fn copy(encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture) {
    COMING.with_borrow(|coming| {
        let Some(coming) = coming else { return };
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &coming.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(coming.row),
                    rows_per_image: None,
                },
            },
            extent(coming.size),
        );
    });
}

/// The frame's commands are the GPU's now: a thread waits for its pixels.
pub(crate) fn submitted(device: &wgpu::Device) {
    let Some(coming) = COMING.take() else { return };
    let Coming {
        asked,
        buffer,
        size,
        row,
        swapped,
    } = coming;
    (asked.drawn)();
    const WAITING: u8 = 0;
    const READ: u8 = 1;
    const FAILED: u8 = 2;
    let state = Arc::new(AtomicU8::new(WAITING));
    let told = state.clone();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let now = if result.is_ok() { READ } else { FAILED };
            told.store(now, Ordering::Release);
        });
    let device = device.clone();
    let made = asked.made;
    let window = asked.window;
    let spawned = std::thread::Builder::new()
        .name("backcord-glass".to_owned())
        .spawn(move || {
            let read = move || {
                let start = Instant::now();
                // Looks rather than waits: the window's thread hands over no
                // frame while another waits for the GPU.
                while state.load(Ordering::Acquire) == WAITING {
                    if start.elapsed() > WITHIN {
                        return None;
                    }
                    std::thread::sleep(LOOK);
                    let _ = device.poll(wgpu::PollType::Poll);
                }
                if state.load(Ordering::Acquire) != READ {
                    return None;
                }
                let pixels = buffer.slice(..).get_mapped_range();
                let (width, height, pixels) = smaller(
                    &pixels,
                    (size.width as usize, size.height as usize),
                    row as usize,
                    swapped,
                )?;
                Some(Taken {
                    width,
                    height,
                    pixels: Arc::new(pixels),
                    window,
                })
            };
            // A device lost meanwhile panics when it's asked.
            let read = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(read),
            );
            made(read.ok().flatten());
        });
    if let Err(error) = spawned {
        log::warn!("no thread for the glass: {error}");
    }
}

/// A picture's opaque copy about [`LONGEST`] long, each pixel the mean of
/// those it covers: its size and RGBA. `row` bytes hold each row of the
/// picture, `swapped` when its blue comes first.
pub fn smaller(
    pixels: &[u8],
    (width, height): (usize, usize),
    row: usize,
    swapped: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    if width == 0
        || height == 0
        || row < width * 4
        || pixels.len() < row * (height - 1) + width * 4
    {
        return None;
    }
    let step = (width.max(height) / LONGEST).max(1);
    let (across, down) = ((width / step).max(1), (height / step).max(1));
    let (wide, tall) = (step.min(width), step.min(height));
    let count = (wide * tall) as u32;
    let mut small = Vec::with_capacity(across * down * 4);
    for y in 0..down {
        for x in 0..across {
            let mut sum = [0u32; 3];
            for line in 0..tall {
                let at = (y * step + line) * row + x * step * 4;
                for pixel in pixels[at..at + wide * 4].chunks_exact(4) {
                    for (total, channel) in sum.iter_mut().zip(pixel) {
                        *total += u32::from(*channel);
                    }
                }
            }
            if swapped {
                sum.swap(0, 2);
            }
            small.extend(sum.map(|total| (total / count) as u8));
            // What's under the window doesn't show through its copy.
            small.push(255);
        }
    }
    Some((across as u32, down as u32, small))
}

/// What a copy's frame is drawn over: the window's own colour, opaque.
pub(crate) fn ground(color: Option<Color>) -> Option<Color> {
    color.map(|color| Color { a: 1.0, ..color })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_small_opaque_and_the_mean_of_what_it_covers() {
        // Twice as wide as a copy may be, two rows, blue first, each row
        // with bytes to spare.
        let (width, height, row) = (LONGEST * 2, 2, LONGEST * 8 + 16);
        let mut pixels = vec![9; row * height];
        for y in 0..height {
            for x in 0..width {
                let blue = if x % 2 == 0 { 0 } else { 200 };
                let at = y * row + x * 4;
                pixels[at..at + 4].copy_from_slice(&[blue, 40, 10, 0]);
            }
        }
        let (across, down, small) =
            smaller(&pixels, (width, height), row, true).unwrap();
        assert_eq!((across, down), (LONGEST as u32, 1));
        assert!(small.chunks_exact(4).all(|pixel| pixel == [10, 40, 100, 255]));
        assert!(smaller(&pixels, (width, height + 1), row, true).is_none());
        assert!(smaller(&[], (0, 0), 0, false).is_none());
    }

    #[test]
    fn only_the_window_asked_for_is_taken() {
        let window = Size::new(1147.0, 460.0);
        assert!(same_window(window, Size::new(1146.67, 460.0)));
        assert!(!same_window(window, Size::new(400.0, 460.0)));
    }
}
