//! AI Smoothness: its network on the CPU against the picture it should
//! make, the same on the GPU, its shaders, and when it makes pictures.

use super::reference::{self, Tensor};
use super::*;

/// A soft, photo-like scene of `(width, height)`, its pattern moved by
/// `moved` pixels and a red disk at `disk`, as RGBA.
pub fn scene((width, height): (usize, usize), moved: (f32, f32), disk: (f32, f32)) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 - moved.0, y as f32 - moved.1);
            let r = 0.5 + 0.25 * (u * 0.11).sin() * (v * 0.07).cos() + 0.2 * ((u + v) * 0.05).sin();
            let g = 0.5 + 0.3 * (u * 0.045 + 1.0).sin() * (v * 0.09).sin();
            let b = 0.5 + 0.3 * ((u - 2.0 * v) * 0.03).cos();
            let d = (x as f32 - disk.0).hypot(y as f32 - disk.1);
            let a = (22.0 - d).clamp(0.0, 1.0);
            for c in [
                r * (1.0 - a) + 0.95 * a,
                g * (1.0 - a) + 0.2 * a,
                b * (1.0 - a) + 0.1 * a,
            ] {
                pixels.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            pixels.push(255);
        }
    }
    pixels
}

/// The peak signal to noise ratio of `a` against `b`, RGB planes, in dB,
/// over the middle (a border of `margin` left out).
fn psnr(a: &Tensor, b: &Tensor, margin: usize) -> f64 {
    let mut sum = 0.0;
    let mut count = 0.0;
    for c in 0..3 {
        for y in margin..a.height - margin {
            for x in margin..a.width - margin {
                let d = f64::from(a.at(c, y, x) - b.at(c, y, x));
                sum += d * d;
                count += 1.0;
            }
        }
    }
    10.0 * (1.0 / (sum / count)).log10()
}

#[test]
fn the_shader_validates() {
    let module = naga::front::wgsl::parse_str(rife::SHADER).expect("valid WGSL");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .expect("it validates");
    let entries: Vec<&str> = module
        .entry_points
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(
        entries,
        ["conv_s1", "conv_s2", "deconv", "prep", "blend", "choose"]
    );
}

#[test]
fn the_network_has_rife_v4_6s_weights() {
    let layers = rife::model();
    assert_eq!(layers.len(), 44);
    let count: usize = layers
        .iter()
        .map(|layer| layer.weights.len() + layer.bias.len())
        .sum();
    assert_eq!(count, 5_302_416, "about 5.3 million, every one read");
    assert!(
        layers
            .iter()
            .all(|layer| layer.weights.iter().all(|w| w.is_finite()))
    );
    assert_eq!(
        (layers[0].outputs, layers[0].inputs, layers[0].stride),
        (96, 7, 2)
    );
    assert!(layers[10].transposed() && layers[43].transposed());
}

/// Between a scene and the same moved 6 by 4 pixels, its disk 16 by -6,
/// the network's picture halfway is the scene moved halfway, far closer
/// than the two frames blended.
#[test]
fn the_network_makes_the_scene_halfway() {
    let size = (128, 96);
    let first = Tensor::from_rgba(&scene(size, (0.0, 0.0), (50.0, 50.0)), size.0, size.1);
    let second = Tensor::from_rgba(&scene(size, (6.0, 4.0), (66.0, 44.0)), size.0, size.1);
    let truth = Tensor::from_rgba(&scene(size, (3.0, 2.0), (58.0, 47.0)), size.0, size.1);
    let made = reference::interpolate(&first, &second, 0.5, 1);
    let mut blend = first;
    for (b, s) in blend.data.iter_mut().zip(&second.data) {
        *b = (*b + s) / 2.0;
    }
    let (network, blended) = (psnr(&made.picture, &truth, 8), psnr(&blend, &truth, 8));
    eprintln!("halfway: the network {network:.2} dB, blended {blended:.2} dB");
    assert!(
        network > blended + 6.0,
        "network {network:.2} dB, blended {blended:.2} dB"
    );
    // The flow to the first frame is about half the move back.
    let (fx, fy) = (made.flow.at(0, 20, 100), made.flow.at(1, 20, 100));
    assert!(
        (fx + 3.0).abs() < 1.0 && (fy + 2.0).abs() < 1.0,
        "flow {fx} {fy}"
    );
    // Where both frames show the same, the mask takes from both.
    let mask = made.mask.at(0, 20, 100);
    assert!(mask.is_finite() && mask.abs() < 4.0, "mask {mask}");
}

// ---------------------------------------------------------------------------
// When pictures show

use std::time::{Duration, Instant};

use backcord_core::picture::Stamp;
use iced::advanced::image::{Handle, Id};

/// A new frame's id.
fn id() -> Id {
    Handle::from_rgba(1, 1, vec![0; 4]).id()
}

fn stamp(start: Instant, ms: u64) -> Option<Stamp> {
    Some(Stamp {
        filmed: start + Duration::from_millis(ms),
        restart: false,
    })
}

/// What shows at each of the screen's frames (`rate` a second) from
/// `from` for `frames` of them.
fn shown_over(pacer: &Pacer, from: Instant, rate: u32, frames: u32) -> Vec<Show> {
    (0..frames)
        .map(|k| {
            let at = from + Duration::from_secs(1) * k / rate;
            pacer.show(at).0.expect("something shows")
        })
        .collect()
}

/// A camera filmed at 20 a second on a 60 Hz screen: each gap shows its
/// first frame, then the pictures a third and two thirds of the way, 16.7
/// ms apart, then the next frame, which comes as the gap's time ends.
#[test]
fn twenty_a_second_shows_two_pictures_between_frames_at_sixty() {
    let start = Instant::now();
    let ids: Vec<Id> = (0..4).map(|_| id()).collect();
    let mut pacer = Pacer::default();
    assert_eq!(
        pacer.came(ids[0], (640, 360), stamp(start, 0), start, 60),
        Some(Skip::First)
    );
    for (n, id) in ids.iter().enumerate().skip(1) {
        let came = start + Duration::from_millis(50 * n as u64);
        assert_eq!(
            pacer.came(*id, (640, 360), stamp(start, 50 * n as u64), came, 60),
            None
        );
        assert_eq!(
            pacer.delay(),
            Some(Duration::from_millis(50)),
            "one frame later"
        );
        let shown = shown_over(&pacer, came, 60, 3);
        let (first, second) = (ids[n - 1], *id);
        assert_eq!(shown[0], Show::Real(first));
        assert_eq!(
            shown[1],
            Show::Between {
                first,
                second,
                time: 1.0 / 3.0
            }
        );
        assert_eq!(
            shown[2],
            Show::Between {
                first,
                second,
                time: 2.0 / 3.0
            }
        );
        // Each due as the one before ends: 50 ms / 3 apart.
        let (_, next) = pacer.show(came);
        assert_eq!(next, Some(came + Duration::from_millis(50) / 3));
        let (last, after) = pacer.show(came + Duration::from_millis(50));
        assert_eq!((last, after), (Some(Show::Real(second)), None));
    }
}

/// At 30 a second, one picture halfway; at 60, none (the frames come as
/// fast as the screen shows them); and never more than three made, nor
/// past the screen's rate.
#[test]
fn the_pictures_between_follow_the_frames_and_the_screens_rates() {
    let start = Instant::now();
    let steps = |gap_ms: u64, rate: u32| {
        let mut pacer = Pacer::default();
        let (a, b) = (id(), id());
        pacer.came(a, (64, 64), stamp(start, 0), start, rate);
        let skip = pacer.came(b, (64, 64), stamp(start, gap_ms), start, rate);
        (skip, pacer.pair.map(|pair| pair.steps))
    };
    assert_eq!(steps(33, 60), (None, Some(2)), "30 to 60: one picture");
    assert_eq!(steps(50, 60), (None, Some(3)), "20 to 60: two");
    assert_eq!(steps(17, 60), (Some(Skip::Fast), None), "60 to 60: none");
    assert_eq!(
        steps(33, 144),
        (None, Some(MOST_STEPS)),
        "at most three made"
    );
    assert_eq!(
        steps(50, 30),
        (None, Some(2)),
        "no more than the screen shows"
    );
}

/// A frame late (one went missing), or a decoder starting over at a
/// keyframe, or a frame at another size, shows as it comes, nothing made
/// before it; the next steady gap is smoothed again.
#[test]
fn a_late_frame_or_a_restart_shows_as_it_comes() {
    let start = Instant::now();
    let mut pacer = Pacer::default();
    let mut at = 0;
    let mut next = |pacer: &mut Pacer, gap: u64, restart: bool, size: (u32, u32)| {
        at += gap;
        let id = id();
        let stamp = Some(Stamp {
            filmed: start + Duration::from_millis(at),
            restart,
        });
        let skip = pacer.came(id, size, stamp, start + Duration::from_millis(at), 60);
        (skip, pacer.show(start + Duration::from_millis(at)).0, id)
    };
    for _ in 0..5 {
        next(&mut pacer, 50, false, (640, 360));
    }
    // A frame lost: 100 ms after the last.
    let (skip, shown, late) = next(&mut pacer, 100, false, (640, 360));
    assert_eq!(skip, Some(Skip::Late));
    assert_eq!(shown, Some(Show::Real(late)), "shown at once");
    assert_eq!(pacer.delay(), None);
    let (skip, ..) = next(&mut pacer, 50, false, (640, 360));
    assert_eq!(skip, None, "steady again");
    let (skip, shown, restarted) = next(&mut pacer, 50, true, (640, 360));
    assert_eq!(
        (skip, shown),
        (Some(Skip::Restart), Some(Show::Real(restarted)))
    );
    let (skip, ..) = next(&mut pacer, 50, false, (1280, 720));
    assert_eq!(skip, Some(Skip::First), "a new size starts over");
    // Out of order, or a long pause.
    let (skip, ..) = next(&mut pacer, 0, false, (1280, 720));
    assert_eq!(skip, Some(Skip::Late));
    let (skip, ..) = next(&mut pacer, 400, false, (1280, 720));
    assert_eq!(skip, Some(Skip::Late));
}

// ---------------------------------------------------------------------------
// On a GPU, where the machine has one wgpu can open

use iced::wgpu;

fn now<T>(future: impl std::future::Future<Output = T>) -> Option<T> {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(future).poll(&mut context) {
        std::task::Poll::Ready(value) => Some(value),
        std::task::Poll::Pending => None,
    }
}

/// A device as the app's (Direct3D 12 with WGPU_BACKEND=dx12), and its
/// name.
fn device() -> Option<(wgpu::Device, wgpu::Queue, String)> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or_default(),
        ..Default::default()
    });
    let adapter = now(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))?
    .ok()?;
    let name = adapter.get_info().name;
    let (device, queue) = now(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits {
            max_bind_groups: 2,
            max_non_sampler_bindings: 2048,
            ..wgpu::Limits::default()
        },
        ..Default::default()
    }))?
    .ok()?;
    Some((device, queue, name))
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pixels: &[u8],
    size: (u32, u32),
) -> wgpu::Texture {
    let texture = gpu::frame_texture(device, size);
    queue.write_texture(
        texture.as_image_copy(),
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * 4),
            rows_per_image: Some(size.1),
        },
        texture.size(),
    );
    texture
}

/// A texture's RGBA pixels, waited for.
fn read(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<u8> {
    let (width, height) = (texture.width(), texture.height());
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the GPU finishes");
    let mapped = buffer.slice(..).get_mapped_range();
    mapped
        .chunks_exact(row as usize)
        .flat_map(|line| line[..width as usize * 4].to_vec())
        .collect()
}

/// The picture the GPU makes at `time` between `first` and `second`
/// (RGBA of `size`), and the network, to read its measures.
fn on_gpu(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    passes: &gpu::Passes,
    (first, second): (&[u8], &[u8]),
    size: (u32, u32),
    time: f32,
) -> (Vec<u8>, gpu::Network) {
    let (a, b) = (
        upload(device, queue, first, size),
        upload(device, queue, second, size),
    );
    let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
    let mut network = gpu::Network::new(device, passes, size);
    network.bind(device, passes, (&view(&a), &view(&b)));
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    network.record(queue, passes, &mut encoder, time);
    queue.submit([encoder.finish()]);
    let picture = read(device, queue, &network.picture);
    (picture, network)
}

/// The GPU's picture between a scene and the same moved is the CPU's
/// reference network's, within a level or two of rounding.
#[test]
fn the_gpus_network_matches_the_cpus() {
    let Some((device, queue, _)) = device() else {
        return;
    };
    let Some(passes) = gpu::Passes::new(&device, &queue) else {
        return;
    };
    let size = (128_usize, 96_usize);
    let first = scene(size, (0.0, 0.0), (50.0, 50.0));
    let second = scene(size, (6.0, 4.0), (66.0, 44.0));
    for time in [0.5, 1.0 / 3.0] {
        let (picture, network) = on_gpu(
            (&device, &queue),
            &passes,
            (&first, &second),
            (size.0 as u32, size.1 as u32),
            time,
        );
        let made = reference::interpolate(
            &Tensor::from_rgba(&first, size.0, size.1),
            &Tensor::from_rgba(&second, size.0, size.1),
            time,
            1,
        );
        let (mut most, mut sum) = (0.0_f32, 0.0_f32);
        for y in 0..size.1 {
            for x in 0..size.0 {
                for c in 0..3 {
                    let gpu = f32::from(picture[(y * size.0 + x) * 4 + c]);
                    let cpu = made.picture.at(c, y, x).clamp(0.0, 1.0) * 255.0;
                    most = most.max((gpu - cpu).abs());
                    sum += (gpu - cpu).abs();
                }
            }
        }
        let mean = sum / (size.0 * size.1 * 3) as f32;
        eprintln!("time {time}: the GPU within {most} levels of the CPU, {mean} on average");
        assert!(most <= 2.0 && mean < 0.6, "most {most}, mean {mean}");
        let (error, reach, real) = network.measures(&device, &queue);
        assert!(!real, "a move it follows: error {error}, reach {reach}");
    }
}

/// Between two different scenes (a cut), the picture is the nearer real
/// frame, not one made between them.
#[test]
fn a_cut_shows_the_real_frame() {
    let Some((device, queue, _)) = device() else {
        return;
    };
    let Some(passes) = gpu::Passes::new(&device, &queue) else {
        return;
    };
    let size = (128_usize, 96_usize);
    let first = scene(size, (0.0, 0.0), (50.0, 50.0));
    // Another scene: its colours turned and its pattern far off.
    let second: Vec<u8> = scene(size, (300.0, -170.0), (20.0, 80.0))
        .chunks_exact(4)
        .flat_map(|p| [p[2], 255 - p[0], p[1], 255])
        .collect();
    for (time, real) in [(0.25, &first), (0.75, &second)] {
        let (picture, network) = on_gpu(
            (&device, &queue),
            &passes,
            (&first, &second),
            (size.0 as u32, size.1 as u32),
            time,
        );
        let (error, reach, shown) = network.measures(&device, &queue);
        assert!(shown, "a cut: error {error}, reach {reach}");
        assert_eq!(&picture, real, "the nearer real frame at {time}");
    }
}

/// Draws the source `test`'s newest frame `handle` (`size`, drawn one
/// to one, not upscaled) showing `show` through the window's pipeline,
/// and reads what was drawn.
fn draw_smoothed(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    pipeline: &mut crate::upscale::gpu::Pipeline,
    handle: &Handle,
    size: (u32, u32),
    show: Show,
) -> Vec<u8> {
    use iced::widget::shader::{self, Primitive as _};
    use iced::{Point, Rectangle, Size};
    let picture = Rectangle::new(Point::ORIGIN, Size::new(size.0 as f32, size.1 as f32));
    let viewport = shader::Viewport::with_physical_size(Size::new(size.0, size.1), 1.0);
    let frame = crate::upscale::gpu::Upscaled::new(
        "test",
        handle,
        size,
        picture,
        (picture, 0.0),
        1.0,
        false,
    )
    .expect("pixels")
    .upscaled(false)
    .smoothed(Some(show));
    frame.prepare(pipeline, device, queue, &picture, &viewport);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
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
        frame.draw(pipeline, &mut pass);
    }
    queue.submit([encoder.finish()]);
    read(device, queue, &target)
}

/// The largest difference between two pictures' bytes.
fn most_apart(a: &[u8], b: &[u8]) -> u8 {
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

/// Through the window's own pipeline, not upscaled: a smoothed source's
/// frames show as they came, the picture halfway is the network's, and
/// the size's cost is timed once.
#[test]
fn the_window_draws_a_smoothed_sources_frames_and_pictures() {
    use iced::widget::shader::Pipeline as _;
    let Some((device, queue, _)) = device() else {
        return;
    };
    let gpu = (&device, &queue);
    let mut pipeline =
        crate::upscale::gpu::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    if !pipeline.smoother().wait(&device, &queue) {
        return;
    }
    let size = (128_usize, 96_usize);
    let pixels = (size.0 as u32, size.1 as u32);
    let first = scene(size, (0.0, 0.0), (50.0, 50.0));
    let second = scene(size, (6.0, 4.0), (66.0, 44.0));
    let (a, b) = (
        Handle::from_rgba(pixels.0, pixels.1, first.clone()),
        Handle::from_rgba(pixels.0, pixels.1, second.clone()),
    );
    let drawn = draw_smoothed(gpu, &mut pipeline, &a, pixels, Show::Real(a.id()));
    assert!(most_apart(&drawn, &first) <= 1, "a frame shows as it came");
    // The next frame came: the one before shows until its time.
    let drawn = draw_smoothed(gpu, &mut pipeline, &b, pixels, Show::Real(a.id()));
    assert!(most_apart(&drawn, &first) <= 1);
    let between = Show::Between {
        first: a.id(),
        second: b.id(),
        time: 0.5,
    };
    let halfway = draw_smoothed(gpu, &mut pipeline, &b, pixels, between);
    let passes = gpu::Passes::new(&device, &queue).expect("built once already");
    let (made, _) = on_gpu(gpu, &passes, (&first, &second), pixels, 0.5);
    assert!(
        most_apart(&halfway, &made) <= 1,
        "the network's picture halfway"
    );
    assert!(most_apart(&halfway, &first) > 8, "not a frame");
    assert!(
        pipeline.smoother().cost(pixels).is_some(),
        "timed at its size"
    );
    let drawn = draw_smoothed(gpu, &mut pipeline, &b, pixels, Show::Real(b.id()));
    assert!(most_apart(&drawn, &second) <= 1, "then the frame");
    pipeline.trim();
}

/// What a picture costs at 720p and 1080p, and the memory it takes:
/// `cargo test --profile measure -p backcord-iced --lib smooth_cost --
/// --ignored --nocapture`, WGPU_BACKEND=dx12 as the app draws on Windows.
#[test]
#[ignore = "a measurement"]
fn smooth_cost() {
    let Some((device, queue, name)) = device() else {
        return;
    };
    let started = std::time::Instant::now();
    let Some(passes) = gpu::Passes::new(&device, &queue) else {
        return;
    };
    eprintln!("{name}: passes built in {:?}", started.elapsed());
    for size in [(1280, 720), (1920, 1080), (640, 360)] {
        let cost = passes.cost(&device, &queue, size);
        eprintln!(
            "{size:?}: a picture {cost:?} (budget {:?}), {} MB (most {} MB), flow at 1/{} of the model's scales",
            gpu::BUDGET,
            gpu::bytes_for(size) >> 20,
            gpu::MOST_BYTES >> 20,
            rife::scale_for(size),
        );
    }
}
