//! Upscale: its passes, its shader, and what it does to an edge.

use super::*;
use iced::{Point, Rectangle, Size, wgpu, widget::shader};

#[test]
fn the_shader_validates() {
    let module = naga::front::wgsl::parse_str(gpu::SHADER).expect("valid WGSL");
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    validator.validate(&module).expect("it validates");
    let entries: Vec<&str> = module
        .entry_points
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    for wanted in ["vs", "deblock", "easu", "present"] {
        assert!(entries.contains(&wanted), "{wanted} in {entries:?}");
    }
}

#[test]
fn the_passes_follow_the_sizes_and_the_renderer() {
    // 1080p in a 1440p full screen; 720p in 4K.
    assert_eq!(
        chain((1920, 1080), (2560, 1440), true),
        [Pass::Deblock, Pass::Easu, Pass::Rcas]
    );
    assert_eq!(
        chain((1280, 720), (3840, 2160), false),
        [Pass::Unsharp, Pass::Lanczos]
    );
    // Its own size, or smaller (a tile, the corner): sharpened alone.
    for (gpu, alone) in [(true, Pass::Rcas), (false, Pass::Unsharp)] {
        assert_eq!(chain((1280, 720), (1280, 720), gpu), [alone]);
        assert_eq!(chain((1920, 1080), (480, 270), gpu), [alone]);
    }
    // Grown on one side only, as a cropped stream: grown.
    assert_eq!(chain((1920, 1080), (1600, 1200), true)[1], Pass::Easu);
}

/// How strongly to sharpen at the slider's default, not the process's, which
/// other tests' windows set.
const DEFAULT: f32 = DEFAULT_SHARPNESS as f32 / 100.0;

/// A soft edge, as a video's: dark on the left, light on the right, over
/// four columns.
fn soft_edge(width: usize, height: usize) -> Vec<u8> {
    let ramp = [40_u8, 80, 160, 200];
    (0..height)
        .flat_map(|_| {
            (0..width).flat_map(move |x| {
                let middle = width / 2 - 2;
                let value = match x {
                    x if x < middle => 40,
                    x if x >= middle + 4 => 200,
                    x => ramp[x - middle],
                };
                [value, value, value, 255]
            })
        })
        .collect()
}

/// `pixels`' first channel along row `y`.
fn row(pixels: &[u8], width: usize, y: usize) -> Vec<f32> {
    (0..width)
        .map(|x| f32::from(pixels[(y * width + x) * 4]))
        .collect()
}

/// A row grown `times` by plain bilinear filtering, as a stretch draws it.
fn bilinear(line: &[f32], times: usize) -> Vec<f32> {
    let last = line.len() - 1;
    (0..line.len() * times)
        .map(|out| {
            let at = ((out as f32 + 0.5) / times as f32 - 0.5).clamp(0.0, last as f32);
            let (left, part) = (at.floor() as usize, at.fract());
            line[left] * (1.0 - part) + line[(left + 1).min(last)] * part
        })
        .collect()
}

fn steepest(line: &[f32]) -> f32 {
    line.windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max)
}

/// How far a row goes past the source's range, in levels.
fn ringing(line: &[f32]) -> f32 {
    line.iter()
        .map(|value| (40.0 - value).max(value - 200.0).max(0.0))
        .fold(0.0, f32::max)
}

/// Grown twice, an edge comes out steeper than a bilinear stretch makes
/// it, and doesn't ring past the source's range.
fn assert_sharper(grown: &[u8], width: usize, source: &[u8]) {
    let line = row(grown, width * 2, 8);
    let stretched = bilinear(&row(source, width, 4), 2);
    assert!(
        steepest(&line) > steepest(&stretched) * 1.25,
        "{} against bilinear's {}: {line:?}",
        steepest(&line),
        steepest(&stretched)
    );
    assert!(ringing(&line) <= 6.0, "rings: {line:?}");
}

#[test]
fn the_cpu_grows_an_edge_sharper_than_bilinear_without_ringing() {
    let (width, height) = (32, 8);
    let source = soft_edge(width, height);
    // As `cpu` makes it: sharpened at its size, then grown.
    let mut sharp = vec![0; source.len()];
    sharpen(&source, (32, 8), DEFAULT, &mut sharp, false);
    let out = lanczos(&sharp, (32, 8), (64, 16), true);
    assert_sharper(&out, width, &source);
    // Flat ground stays as it is.
    assert!(out[..4 * 8].chunks(4).all(|pixel| pixel[0] == 40));
}

#[test]
fn the_cpu_sharpens_a_frame_drawn_at_its_size_and_swaps_to_bgra() {
    let (width, height) = (32, 8);
    let source = soft_edge(width, height);
    let mut out = vec![0; source.len()];
    sharpen(&source, (32, 8), 1.0, &mut out, true);
    let (before, after) = (row(&source, width, 4), row(&out, width, 4));
    assert!(steepest(&after) > steepest(&before), "{after:?}");
    assert!(ringing(&after) <= 0.0, "no halo: {after:?}");
    // Red in, red in the third byte out: the window's BGRA.
    let red = [200_u8, 0, 0, 255].repeat(9);
    let mut bgra = vec![0; red.len()];
    sharpen(&red, (3, 3), 1.0, &mut bgra, true);
    assert_eq!(&bgra[16..20], &[0, 0, 200, 255]);
}

// ---------------------------------------------------------------------------
// On a GPU, where the machine has one wgpu can open

/// A future that's ready at once, as wgpu's native ones are.
fn now<T>(future: impl std::future::Future<Output = T>) -> Option<T> {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(future).poll(&mut context) {
        std::task::Poll::Ready(value) => Some(value),
        std::task::Poll::Pending => None,
    }
}

fn device() -> Option<(wgpu::Device, wgpu::Queue, String)> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = now(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))?
    .ok()?;
    let name = adapter.get_info().name;
    let (device, queue) = now(adapter.request_device(&wgpu::DeviceDescriptor::default()))?.ok()?;
    Some((device, queue, name))
}

/// Draws `frames` (RGBA of `from`, a new frame each) as Upscale does
/// over `to` pixels, and reads the last back: its pixels, and the time
/// each took, waited for.
fn draw_on_gpu(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    frames: &[Vec<u8>],
    from: (u32, u32),
    to: (u32, u32),
) -> (Vec<u8>, Vec<[std::time::Duration; 3]>) {
    use shader::{Pipeline as _, Primitive as _};
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut pipeline = gpu::Pipeline::new(device, queue, format);
    let picture = Rectangle::new(Point::ORIGIN, Size::new(to.0 as f32, to.1 as f32));
    let viewport = shader::Viewport::with_physical_size(Size::new(to.0, to.1), 1.0);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: to.0,
            height: to.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut times = Vec::new();
    let wait = || {
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the GPU finishes");
    };
    let mut upload = None;
    for pixels in frames {
        let handle = raster::Handle::from_rgba(from.0, from.1, pixels.clone());
        let mut frame = gpu::Upscaled::new("test", &handle, from, picture, (picture, 0.0), 1.0)
            .expect("pixels");
        frame.sharpness = DEFAULT;
        // The upload alone: the frame's passes made already, as they are
        // for a frame drawn again.
        let uploaded =
            upload
                .as_ref()
                .map_or(std::time::Duration::ZERO, |texture: &wgpu::Texture| {
                    let started = std::time::Instant::now();
                    queue.write_texture(
                        texture.as_image_copy(),
                        pixels,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(from.0 * 4),
                            rows_per_image: Some(from.1),
                        },
                        texture.size(),
                    );
                    queue.submit([]);
                    wait();
                    started.elapsed()
                });
        upload.get_or_insert_with(|| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: from.0,
                    height: from.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        });
        let started = std::time::Instant::now();
        frame.prepare(&mut pipeline, device, queue, &picture, &viewport);
        wait();
        let prepared = started.elapsed();
        let started = std::time::Instant::now();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_viewport(0.0, 0.0, to.0 as f32, to.1 as f32, 0.0, 1.0);
            assert!(frame.draw(&pipeline, &mut pass));
        }
        queue.submit([encoder.finish()]);
        wait();
        times.push([uploaded, prepared, started.elapsed()]);
    }
    let row = (to.0 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * to.1),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(to.1),
            },
        },
        wgpu::Extent3d {
            width: to.0,
            height: to.1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the GPU finishes");
    let mapped = buffer.slice(..).get_mapped_range();
    let pixels = mapped
        .chunks(row as usize)
        .flat_map(|line| &line[..to.0 as usize * 4])
        .copied()
        .collect();
    (pixels, times)
}

#[test]
fn the_gpu_grows_an_edge_sharper_than_bilinear_without_ringing() {
    let Some((device, queue, name)) = device() else {
        eprintln!("no GPU wgpu can open: skipped");
        return;
    };
    let (width, height) = (32, 8);
    let source = soft_edge(width, height);
    let (grown, _) = draw_on_gpu(
        (&device, &queue),
        std::slice::from_ref(&source),
        (32, 8),
        (64, 16),
    );
    eprintln!("on {name}: {:?}", row(&grown, 64, 8));
    assert_sharper(&grown, width, &source);
    assert!(grown.chunks(4).all(|pixel| pixel[3] == 255), "opaque");
}

/// What Upscale costs a frame, on the CPU and (where there is one) the
/// GPU: `cargo test --profile measure -p backcord-iced --lib upscale_cost
/// -- --ignored --nocapture`. On the GPU, each step is waited for, so a
/// step's time includes a round trip to the GPU; the upload alone (a frame
/// whose passes are already made) gives the passes' share.
#[test]
#[ignore = "a measurement"]
fn upscale_cost() {
    let gpu = device();
    let middle = |mut times: Vec<std::time::Duration>| {
        times.sort();
        times[times.len() / 2]
    };
    for (from, to) in [((1920, 1080), (2560, 1440)), ((1280, 720), (3840, 2160))] {
        let frames: Vec<Vec<u8>> = (0..12_u8)
            .map(|seed| {
                (0..from.0 * from.1)
                    .flat_map(|at| {
                        let value = ((at % from.0) / 7 + at / from.0 + u32::from(seed)) as u8;
                        [value, value.wrapping_mul(3), 255 - value, 255]
                    })
                    .collect()
            })
            .collect();
        let cpu_to = (to.0.min(CPU_MOST.0), to.1.min(CPU_MOST.1));
        let (mut grow, mut sharpened) = (Vec::new(), Vec::new());
        for pixels in &frames {
            let started = std::time::Instant::now();
            let mut sharp = vec![0; pixels.len()];
            sharpen(pixels, from, DEFAULT, &mut sharp, false);
            sharpened.push(started.elapsed());
            let started = std::time::Instant::now();
            let _ = lanczos(&sharp, from, cpu_to, true);
            grow.push(started.elapsed());
        }
        eprintln!(
            "{from:?} to {cpu_to:?} on the CPU: sharpened {:?}, Lanczos {:?} a frame",
            middle(sharpened),
            middle(grow)
        );
        if let Some((device, queue, name)) = &gpu {
            let (_, steps) = draw_on_gpu((device, queue), &frames, from, to);
            let step = |which: usize| middle(steps[2..].iter().map(|times| times[which]).collect());
            eprintln!(
                "{from:?} to {to:?} on {name}: upload {:?}, upload + deblock + EASU {:?}, RCAS drawn {:?}, all waited for",
                step(0),
                step(1),
                step(2),
            );
        }
    }
}
