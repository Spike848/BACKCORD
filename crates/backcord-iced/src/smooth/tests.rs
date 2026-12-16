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

/// A small random number generator, the same numbers each run.
struct Dice(u64);

impl Dice {
    /// A number from 0 to 1.
    fn roll(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn ms(value: f64) -> Duration {
    Duration::from_secs_f64(value / 1000.0)
}

/// How a source filmed at `fps` shows on a screen of `rate`: its frames
/// coming `transit` ms after they're filmed and up to `late` ms more,
/// stamped when they're filmed up to `stamped` ms off (or as they came),
/// drawn at each of the screen's frames up to `drawn` ms late. The time
/// in the film each of the screen's frames shows, from its second second.
fn shown_times(
    fps: f64,
    rate: u32,
    (transit, late, stamped, drawn): (f64, f64, Option<f64>, f64),
    seconds: f64,
) -> Vec<f64> {
    let start = Instant::now();
    let mut dice = Dice(7);
    let frames: Vec<(Id, f64, f64, f64)> = (0..(seconds * fps) as usize)
        .map(|n| {
            let filmed = 1000.0 * n as f64 / fps;
            let came = filmed + transit + late * dice.roll();
            let stamp = stamped.map_or(came, |off| filmed + off * (dice.roll() - 0.5));
            (id(), filmed, came, stamp)
        })
        .collect();
    let mut pacer = Pacer::default();
    let mut cadence = Cadence::default();
    let period = 1000.0 / f64::from(rate);
    let mut next = 0;
    let mut times = Vec::new();
    let mut k = 0.0;
    let mut ticked: Option<(Instant, Show)> = None;
    while k * period < 1000.0 * seconds {
        let now = k * period + drawn * dice.roll();
        k += 1.0;
        // The newest frame come by now, as the window takes it in.
        let mut newest = None;
        while next < frames.len() && frames[next].2 <= now {
            newest = Some(frames[next]);
            next += 1;
        }
        let at = start + ms(now);
        if let Some((id, _, _, stamp)) = newest {
            let stamp = Some(Stamp {
                filmed: start + ms(stamp + 1000.0),
                restart: false,
            });
            pacer.came(id, (640, 360), stamp, at + ms(1000.0), MOST_RATE.min(rate));
        }
        let picture = ms(1000.0 / f64::from(MOST_RATE.min(rate)));
        let tick = cadence.tick(at + ms(1000.0), ms(period), picture);
        // As the window does: what a tick shows is kept for its draws.
        let show = match ticked {
            Some((at, show)) if at == tick => Some(show),
            _ => pacer.show(tick),
        };
        let Some(show) = show else {
            continue;
        };
        ticked = Some((tick, show));
        let film = |id: Id| {
            frames
                .iter()
                .find(|frame| frame.0 == id)
                .expect("a frame")
                .1
        };
        let time = match show {
            Show::Real(id) => film(id),
            Show::Between {
                first,
                second,
                time,
            } => film(first) + f64::from(time) * (film(second) - film(first)),
        };
        if now >= 1000.0 {
            times.push(time);
        }
    }
    times
}

/// The mean and the standard deviation of the steps between `times`.
fn steps(times: &[f64]) -> (f64, f64, f64) {
    let steps: Vec<f64> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let mean = steps.iter().sum::<f64>() / steps.len() as f64;
    let spread =
        (steps.iter().map(|step| (step - mean).powi(2)).sum::<f64>() / steps.len() as f64).sqrt();
    let least = steps.iter().copied().fold(f64::MAX, f64::min);
    (mean, spread, least)
}

/// A camera at 30 a second whose frames come up to 15 ms apart from
/// when they should, drawn up to 2 ms off the screen's frames: what shows
/// moves on by the same time at each picture, 1/60 of a second on any
/// screen, never back, with or without stamps from its source's clock.
#[test]
fn frames_come_unevenly_and_the_pictures_move_evenly() {
    for rate in [60, 75, 144, 165] {
        for (stamped, which) in [(Some(2.0), "stamped"), (None, "as they came")] {
            let times = shown_times(30.0, rate, (25.0, 15.0, stamped, 2.0), 6.0);
            let times: Vec<f64> = times
                .iter()
                .zip(times.iter().skip(1))
                .filter(|(a, b)| a != b)
                .map(|(_, b)| *b)
                .collect();
            let (mean, spread, least) = steps(&times);
            let frame = 1000.0 / 60.0;
            eprintln!(
                "{rate} Hz, {which}: steps of {mean:.3} ms, spread {spread:.3} ms, least {least:.3} ms"
            );
            assert!(least >= 0.0, "{rate} Hz, {which}: never back");
            assert!(
                (mean - frame).abs() < frame * 0.02,
                "{rate} Hz, {which}: {mean} ms a step"
            );
            assert!(spread < 1.0, "{rate} Hz, {which}: spread {spread} ms");
        }
    }
}

/// At 24, 25 and 15 a second too.
#[test]
fn any_rate_of_frames_moves_evenly() {
    for fps in [15.0, 24.0, 25.0] {
        let times = shown_times(fps, 144, (25.0, 10.0, Some(1.0), 1.5), 6.0);
        let mut changed = times.clone();
        changed.dedup();
        let (mean, spread, least) = steps(&changed);
        eprintln!("{fps} a second: steps of {mean:.3} ms, spread {spread:.3} ms");
        assert!(least >= 0.0);
        assert!((mean - 1000.0 / 60.0).abs() < 0.2, "{fps}: {mean} ms");
        assert!(spread < 1.0, "{fps}: spread {spread} ms");
    }
}

/// Each draw is taken for the screen's frame nearest it, however early or
/// late it is; making a picture every other frame, by twos.
#[test]
fn draws_keep_to_the_screens_frames() {
    let start = Instant::now();
    let period = ms(1000.0 / 144.0);
    let mut dice = Dice(3);
    for every in [1, 2] {
        let mut cadence = Cadence::default();
        let mut last: Option<Instant> = None;
        for k in 0..400_u32 {
            let now = start + period * k + ms(2.5 * dice.roll());
            let time = cadence.tick(now, period, period * every);
            if let Some(last) = last.filter(|_| k > 20) {
                let step = time.duration_since(last).as_secs_f64() * 1000.0;
                let expected = if k % every == 0 { every } else { 0 };
                assert!(
                    (step - expected as f64 * 1000.0 / 144.0).abs() < 0.3,
                    "every {every}, frame {k}: a step of {step} ms"
                );
            }
            last = Some(time);
        }
    }
}

/// Exactly 60 pictures a second, frames and pictures made together, on
/// any screen of 60 Hz or more, each 1/60 of a second on from the last;
/// fewer (30, 20...) only while the GPU would take more than three
/// quarters of each second.
#[test]
fn pictures_are_made_sixty_a_second_on_any_screen() {
    for rate in [60, 75, 120, 144, 160, 165, 240] {
        assert_eq!(picture_rate(rate, ms(3.5), 1), 60, "{rate} Hz");
    }
    assert_eq!(picture_rate(50, ms(3.5), 1), 50, "a slower screen's own");
    assert_eq!(
        picture_rate(144, ms(6.0), 2),
        60,
        "two at 6 ms: 720 ms a second"
    );
    assert_eq!(picture_rate(60, ms(14.0), 1), 30, "too dear for 60");
    assert_eq!(picture_rate(144, ms(7.0), 2), 30);
    let start = Instant::now();
    let mut dice = Dice(5);
    for rate in [60_u32, 75, 120, 144, 160, 165, 240] {
        let period = ms(1000.0 / f64::from(rate));
        let picture = ms(1000.0 / 60.0);
        let mut cadence = Cadence::default();
        let mut times = Vec::new();
        for k in 0..rate * 4 {
            let time = cadence.tick(start + period * k + ms(1.5 * dice.roll()), period, picture);
            if times.last() != Some(&time) {
                times.push(time);
            }
        }
        let shown = times.len() as f64 / 4.0;
        assert!(
            (shown - 60.0).abs() <= 0.25,
            "{rate} Hz: {shown} pictures a second"
        );
        for pair in times.windows(2).skip(4) {
            let step = pair[1].duration_since(pair[0]).as_secs_f64() * 1000.0;
            assert!(
                (step - 1000.0 / 60.0).abs() < 0.3,
                "{rate} Hz: a step of {step} ms"
            );
        }
    }
}

/// A camera at 30 a second smoothed on a 144 Hz screen: its tile says 60
/// a second, the frames that came and the pictures between them together,
/// second after second.
#[test]
fn a_smoothed_tile_says_sixty_a_second() {
    RATE.store(144, Ordering::Relaxed);
    let start = Instant::now();
    let key = "a_smoothed_tile_says_sixty";
    let mut dice = Dice(11);
    let period = 1000.0 / 144.0;
    let mut frame = None;
    let mut said = Vec::new();
    for k in 0..(144 * 6) {
        let now = k as f64 * period + dice.roll();
        let n = (now / (1000.0 / 30.0)).floor() as u64;
        if frame.is_none_or(|(at, _)| at != n) {
            frame = Some((n, id()));
        }
        let (n, id) = frame.expect("a frame");
        let stamp = Some(Stamp {
            filmed: start + ms(n as f64 * 1000.0 / 30.0),
            restart: false,
        });
        shown(key, id, (640, 360), stamp, start + ms(now));
        if now > 2000.0 {
            let (frames, made) = rates(key, start + ms(now)).expect("smoothed");
            said.push(frames + made);
        }
    }
    keep_smoothed(&HashSet::new());
    assert!(
        said.iter().all(|total| *total == 60),
        "said {:?}",
        said.iter()
            .filter(|total| **total != 60)
            .collect::<Vec<_>>()
    );
}

#[test]
fn twenty_a_second_shows_two_pictures_between_frames_at_sixty() {
    let start = Instant::now();
    let ids: Vec<Id> = (0..6).map(|_| id()).collect();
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
    }
    let delay = pacer.delay().expect("smoothed");
    assert!(
        delay >= Duration::from_millis(50),
        "a frame later: {delay:?}"
    );
    // The gap from frame 3 to 4.
    let from = start + Duration::from_millis(150) + delay;
    let at = |ms: f64| pacer.show(from + Duration::from_secs_f64(ms / 1000.0));
    assert_eq!(at(0.0), Some(Show::Real(ids[3])));
    for (ms, time) in [(50.0 / 3.0, 1.0 / 3.0), (100.0 / 3.0, 2.0 / 3.0)] {
        let Some(Show::Between {
            first,
            second,
            time: shown,
        }) = at(ms)
        else {
            panic!("a picture between at {ms} ms");
        };
        assert_eq!((first, second), (ids[3], ids[4]));
        assert!((shown - time).abs() < 1e-3, "{shown} at {ms} ms");
    }
    assert_eq!(at(50.0), Some(Show::Real(ids[4])));
    assert!(
        pacer.ahead(from),
        "the newest frame's time is still to come"
    );
    assert!(
        !pacer.ahead(from + Duration::from_secs(1)),
        "then it waits for the next"
    );
}

/// A frame late (the source paused, or frames lost), or a decoder starting
/// over at a keyframe, or a frame at another size, shows as it comes,
/// nothing made before it; the next steady gap is smoothed again. One
/// frame lost is smoothed over. Frames as fast as the screen show as they
/// come.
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
        (skip, pacer.show(start + Duration::from_millis(at)), id)
    };
    for _ in 0..5 {
        next(&mut pacer, 50, false, (640, 360));
    }
    let (skip, ..) = next(&mut pacer, 100, false, (640, 360));
    assert_eq!(skip, None, "one frame lost: smoothed over");
    // Several lost: 160 ms after the last.
    let (skip, shown, late) = next(&mut pacer, 160, false, (640, 360));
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
    let (skip, shown, fast) = next(&mut pacer, 17, false, (1280, 720));
    assert_eq!((skip, shown), (Some(Skip::Fast), Some(Show::Real(fast))));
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
