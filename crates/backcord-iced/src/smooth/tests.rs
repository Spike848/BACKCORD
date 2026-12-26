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
    let resize = naga::front::wgsl::parse_str(gpu::RESIZE).expect("the resize pass is valid WGSL");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&resize)
    .expect("the resize pass validates");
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
    let layers: Vec<rife::Layer> = rife::layers().collect();
    assert_eq!(layers.len(), 44);
    // Written one after another, they fill the GPU's buffer to its end,
    // whose size is worked out without reading any of them.
    let packed: usize = layers.iter().map(|layer| gpu::pack(layer).len() * 4).sum();
    assert_eq!(packed as u64, gpu::weight_bytes());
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
            let stamp = stamped.map(|_| Stamp {
                filmed: start + ms(stamp + 1000.0),
                restart: false,
            });
            pacer.came(id, (640, 360), stamp, at + ms(1000.0));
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
/// never fewer, however many sources or whatever a picture costs.
#[test]
fn pictures_are_made_sixty_a_second_on_any_screen() {
    for rate in [60, 75, 120, 144, 160, 165, 240] {
        assert_eq!(picture_rate(rate), 60, "{rate} Hz");
    }
    assert_eq!(picture_rate(50), 50, "a slower screen's own");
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
        shown_on(key, id, (640, 360), stamp, start + ms(now), 144);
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

/// A camera turned (a new shape, shown at once) keeps the delay its
/// network needed: its next frames start at it, not at nothing, so the
/// next stall doesn't hold the video. Cleared, a camera turned started
/// at 30 ms and its next stall held the video 1.7 s.
#[test]
fn a_turned_camera_keeps_the_delay_its_network_needed() {
    let start = Instant::now();
    let mut pacer = Pacer::default();
    let at = |ms: u64| start + Duration::from_millis(ms);
    pacer.came(id(), (640, 360), stamp(start, 0), start);
    for n in 1..30_u64 {
        // The tenth comes 300 ms late.
        let came = if n == 10 { 33 * n + 300 } else { 33 * n };
        pacer.came(id(), (640, 360), stamp(start, 33 * n), at(came));
    }
    let needed = pacer.delay().expect("smoothed");
    assert!(needed >= Duration::from_millis(300), "{needed:?}");
    // Turned: shown at once, then smoothed again at the delay it needed.
    assert_eq!(
        pacer.came(id(), (360, 640), stamp(start, 33 * 30), at(33 * 30)),
        Some(Skip::First)
    );
    pacer.came(id(), (360, 640), stamp(start, 33 * 31), at(33 * 31));
    let after = pacer.delay().expect("smoothed again");
    assert!(
        after >= Duration::from_millis(300),
        "started over at {after:?}"
    );
}

#[test]
fn twenty_a_second_shows_two_pictures_between_frames_at_sixty() {
    let start = Instant::now();
    let ids: Vec<Id> = (0..6).map(|_| id()).collect();
    let mut pacer = Pacer::default();
    assert_eq!(
        pacer.came(ids[0], (640, 360), stamp(start, 0), start),
        Some(Skip::First)
    );
    for (n, id) in ids.iter().enumerate().skip(1) {
        let came = start + Duration::from_millis(50 * n as u64);
        assert_eq!(
            pacer.came(*id, (640, 360), stamp(start, 50 * n as u64), came),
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
    let mut at = |ms: f64| pacer.show(from + Duration::from_secs_f64(ms / 1000.0));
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
/// frame lost is smoothed over. Frames as fast as the screen are smoothed
/// too, onto the 60 a second.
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
        let skip = pacer.came(id, size, stamp, start + Duration::from_millis(at));
        (skip, pacer.show(start + Duration::from_millis(at)), id)
    };
    for _ in 0..5 {
        next(&mut pacer, 50, false, (640, 360));
    }
    let (skip, ..) = next(&mut pacer, 100, false, (640, 360));
    assert_eq!(skip, None, "one frame lost: smoothed over");
    // Several lost, 160 ms after the last: smoothed across too, the newest
    // held while none came.
    let (skip, ..) = next(&mut pacer, 160, false, (640, 360));
    assert_eq!(skip, None, "several lost: smoothed across");
    assert!(pacer.delay().is_some());
    let (skip, ..) = next(&mut pacer, 50, false, (640, 360));
    assert_eq!(skip, None, "steady again");
    let (skip, shown, restarted) = next(&mut pacer, 50, true, (640, 360));
    assert_eq!(
        (skip, shown),
        (Some(Skip::Restart), Some(Show::Real(restarted)))
    );
    let (skip, ..) = next(&mut pacer, 50, false, (1280, 720));
    assert_eq!(skip, None, "a new size of the same shape: smoothed across");
    let (skip, ..) = next(&mut pacer, 50, false, (720, 1280));
    assert_eq!(skip, Some(Skip::First), "a new shape starts over");
    // Out of order, or a long pause.
    let (skip, ..) = next(&mut pacer, 0, false, (720, 1280));
    assert_eq!(skip, Some(Skip::Late));
    let (skip, ..) = next(&mut pacer, 700, false, (720, 1280));
    assert_eq!(skip, Some(Skip::Late));
    for _ in 0..5 {
        let (skip, ..) = next(&mut pacer, 17, false, (720, 1280));
        assert_eq!(skip, None, "60 a second: smoothed");
    }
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
    let mut network = gpu::Network::new(device, passes, size, rife::scale_for(size));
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
    // Timed on a thread of its own, the window not waiting.
    pipeline.smoother().settle();
    assert!(
        pipeline.smoother().cost(pixels).is_some(),
        "timed at its size"
    );
    let drawn = draw_smoothed(gpu, &mut pipeline, &b, pixels, Show::Real(b.id()));
    assert!(most_apart(&drawn, &second) <= 1, "then the frame");
    pipeline.trim();
    // Its window minimized, no frame ends any more: asked to rest, it lets
    // go of the frames, and of the weights a minute later.
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    assert!(pipeline.rest_at(after(3)) && !pipeline.keeps("test"));
    assert!(pipeline.smoother().ready(), "the weights wait");
    assert!(!pipeline.rest_at(after(64)));
    assert!(!pipeline.smoother().ready());
}

/// A source keeps on the GPU the frames still to show and no more: not as
/// many as the longest delay needs, fifteen textures of its size each. A
/// delay that grew gives its textures back once it's short again.
#[test]
fn a_source_keeps_only_the_frames_still_to_show() {
    let Some((device, queue, _)) = device() else {
        return;
    };
    let mut smoother = gpu::Smoother::default();
    let size = (64, 36);
    let pixels = vec![0_u8; 64 * 36 * 4];
    let ids: Vec<Id> = (0..90).map(|_| id()).collect();
    // The frame `newest` came, `behind` frames ahead of the one shown.
    let mut came = |newest: usize, behind: usize| {
        let show = Show::Between {
            first: ids[newest - behind],
            second: ids[newest - behind + 1],
            time: 0.5,
        };
        assert!(smoother.hold(&device, &queue, "test", size, (ids[newest], &pixels), show));
        smoother.frames("test")
    };
    for newest in 2..40 {
        let kept = came(newest, 2);
        assert!(kept <= 4, "{kept} frames kept, 3 still to show");
    }
    // The network held frames back: all those still to show are there.
    for newest in 40..50 {
        let behind = newest - 38;
        assert!(came(newest, behind) > behind);
    }
    came(50, 2);
    std::thread::sleep(Duration::from_millis(2100));
    came(51, 2);
    std::thread::sleep(Duration::from_millis(2100));
    let kept = came(52, 2);
    assert!(
        kept <= 4,
        "{kept} frames kept once the delay is short again"
    );
}

/// A sender that films smaller or larger, keeping its shape, is smoothed
/// across the change: the frame before is made over at the new size, and
/// the picture between them made, neither frame shown at once.
#[test]
fn a_new_size_of_the_same_shape_is_smoothed_across() {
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
    assert!(super::same_shape((1280, 720), (416, 234)));
    assert!(super::same_shape((1280, 720), (1180, 662)));
    assert!(!super::same_shape((1280, 720), (720, 1280)));
    let (small, large) = ((128_usize, 72_usize), (256_usize, 144_usize));
    // The sender filmed at half the size, then at the full.
    let grown = scene(large, (0.0, 0.0), (50.0, 50.0));
    let mut first = Vec::with_capacity(small.0 * small.1 * 4);
    for y in 0..small.1 {
        for x in 0..small.0 {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| {
                    u32::from(grown[((2 * y + dy) * large.0 + 2 * x + dx) * 4 + c])
                };
                first.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
            }
        }
    }
    let second = scene(large, (6.0, 4.0), (66.0, 44.0));
    let a = Handle::from_rgba(128, 72, first);
    let b = Handle::from_rgba(256, 144, second.clone());
    draw_smoothed(gpu, &mut pipeline, &a, (128, 72), Show::Real(a.id()));
    let between = Show::Between {
        first: a.id(),
        second: b.id(),
        time: 0.5,
    };
    let halfway = draw_smoothed(gpu, &mut pipeline, &b, (256, 144), between);
    assert!(
        most_apart(&halfway, &second) > 8,
        "a picture, not the newer frame"
    );
    let before = draw_smoothed(gpu, &mut pipeline, &b, (256, 144), Show::Real(a.id()));
    assert!(most_apart(&before, &second) > 8, "the frame before kept");
    let mean = before
        .iter()
        .zip(&grown)
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum::<f64>()
        / before.len() as f64;
    assert!(
        mean < 12.0,
        "the frame before, grown: {mean} apart on average"
    );
    pipeline.trim();
}

/// What a picture costs at each size and scale, and the memory it takes,
/// and the scale the window would choose within the budget:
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
    for size in SIZES {
        let own = rife::scale_for(size);
        let mut scale = own;
        while scale <= rife::MOST_SCALE {
            let cost = passes.cost(&device, &queue, size, scale);
            eprintln!(
                "{size:?} at 1/{scale}{}: a picture {cost:?} (budget {:?}), {} MB",
                if scale == own { " (its own)" } else { "" },
                gpu::BUDGET,
                gpu::bytes_for(size, scale) >> 20,
            );
            scale *= 2;
        }
    }
}

/// The sizes smoothed in the tests: a laptop's screen, a phone's camera
/// upright, 1440p and 4K, odd sizes as a tile cuts them, and the usual.
const SIZES: [(u32, u32); 8] = [
    (1366, 768),
    (720, 1280),
    (2560, 1440),
    (3840, 2160),
    (1179, 661),
    (234, 416),
    (1280, 720),
    (1920, 1080),
];

/// At every size the network's padded frame is a multiple of what each
/// block needs at each scale, no smaller than the frame and less than one
/// step larger; the picture is cut back to the frame.
#[test]
fn any_size_is_padded_for_the_network() {
    for size in SIZES.into_iter().chain([(1, 1), (33, 17), (4095, 2161)]) {
        let mut scale = rife::scale_for(size);
        while scale <= rife::MOST_SCALE {
            let (w, h) = rife::padded(size, scale);
            let step = 32 * scale;
            assert!(w % step == 0 && h % step == 0, "{size:?} at {scale}");
            assert!(w >= size.0 && h >= size.1 && w - size.0 < step && h - size.1 < step);
            scale *= 2;
        }
    }
}

/// Over its budget at a size, the network works coarser, never off: the
/// finest scale within it, the coarsest where none is; with more sources
/// each one's budget is less. A cost like the RTX 4080's (about 3.5 ms at
/// 720p, most of it the full frame's passes).
#[test]
fn over_its_budget_it_works_coarser_never_off() {
    let cost = |size: (u32, u32), scale: u32| {
        let pixels = f64::from(size.0) * f64::from(size.1);
        ms(1.0 + pixels / 1.2e6 + 2.0 * pixels / 0.9e6 / f64::from(scale * scale))
    };
    for size in SIZES {
        for budget in [
            gpu::BUDGET,
            gpu::budget_on(4, 60),
            gpu::budget_on(1, 160),
            ms(0.5),
            Duration::ZERO,
        ] {
            let mut timed = Vec::new();
            let scale = gpu::choose_scale(
                size,
                budget,
                |_| true,
                |scale| {
                    timed.push(scale);
                    cost(size, scale)
                },
            );
            assert!(scale >= rife::scale_for(size) && scale <= rife::MOST_SCALE);
            assert!(
                cost(size, scale) <= budget || scale == rife::MOST_SCALE,
                "{size:?} within {budget:?}: 1/{scale}"
            );
            // The finest within it.
            if scale > rife::scale_for(size) {
                assert!(cost(size, scale / 2) > budget || timed.is_empty());
            }
            eprintln!("{size:?} within {budget:?}: 1/{scale}, tried {timed:?}");
        }
    }
    // Too large for the GPU's memory at its own scale: coarser too.
    let scale = gpu::choose_scale((3840, 2160), gpu::BUDGET, |scale| scale >= 8, |_| ms(1.0));
    assert_eq!(scale, 8);
    // Four sources share three quarters of a second.
    assert!(gpu::budget_on(1, 60) == gpu::BUDGET && gpu::budget_on(4, 60) < gpu::BUDGET);
    assert!(gpu::budget_on(4, 60).as_secs_f64() * 4.0 * 60.0 <= 0.75 + 1e-9);
    // A fast screen leaves the window half of each of its frames: a 5.8 ms
    // picture at 160 Hz (6.25 ms a frame) made it miss the screen's.
    for rate in [144, 160, 165, 240] {
        let budget = gpu::budget_on(1, rate);
        assert!(
            budget.as_secs_f64() <= 0.5 / f64::from(rate) + 1e-9,
            "{rate} Hz: {budget:?}"
        );
    }
}

/// A source drawn on a screen of `rate` Hz, each frame of it given by
/// `frames` (when it's filmed and when it comes, in ms, its size and
/// whether its decoder started over), and drawn up to 2 ms off the
/// screen's frames, for `seconds`: the ticks drawn in each second after
/// the first, and what its tile said at each draw after the first second.
fn ticks_and_said(
    key: &str,
    rate: u32,
    frames: &[(f64, f64, (u32, u32), bool)],
    stamped: bool,
    seconds: f64,
) -> (Vec<u32>, Vec<(u32, u32)>, Vec<Show>) {
    let start = Instant::now();
    let mut dice = Dice(17);
    let ids: Vec<Id> = frames.iter().map(|_| id()).collect();
    let period = 1000.0 / f64::from(rate);
    let mut next = 0;
    let mut newest: Option<usize> = None;
    let mut ticks = vec![0_u32; seconds as usize];
    let mut said = Vec::new();
    let mut shows = Vec::new();
    let mut last_tick = None;
    let mut k = 0.0;
    while k * period < 1000.0 * seconds {
        let now = k * period + 2.0 * dice.roll();
        k += 1.0;
        while next < frames.len() && frames[next].1 <= now {
            newest = Some(next);
            next += 1;
        }
        let Some(n) = newest else {
            continue;
        };
        let (filmed, came, size, restart) = frames[n];
        // As they came, no stamp: a restart is a camera's decoder's alone.
        let stamp = stamped.then(|| Stamp {
            filmed: start + ms(filmed),
            restart,
        });
        let _ = came;
        let at = start + ms(now);
        let show = shown_on(key, ids[n], size, stamp, at, rate);
        let tick = PACERS.with_borrow(|pacers| pacers[key].ticked.map(|(time, _)| time));
        if tick != last_tick {
            last_tick = tick;
            let second = (now / 1000.0) as usize;
            if second < ticks.len() {
                ticks[second] += 1;
            }
            if now > 1000.0 {
                shows.push(show);
            }
        }
        if now > 1500.0 {
            said.push(rates(key, at).expect("smoothed"));
        }
    }
    keep_smoothed(&HashSet::new());
    (ticks[1..].to_vec(), said, shows)
}

/// Frames filmed at `fps` of `size` for `seconds`, coming 20 ms later and up to
/// `late` ms more.
fn steady(
    fps: f64,
    size: (u32, u32),
    late: f64,
    seconds: f64,
) -> Vec<(f64, f64, (u32, u32), bool)> {
    let mut dice = Dice(23);
    (0..(fps * seconds) as usize)
        .map(|n| {
            let filmed = 1000.0 * n as f64 / fps;
            (filmed, filmed + 20.0 + late * dice.roll(), size, false)
        })
        .collect()
}

/// What the tile said and the ticks drawn, each second 60 (within half a
/// picture), and the tile 60 at each draw.
fn assert_sixty(what: &str, (ticks, said, _): &(Vec<u32>, Vec<(u32, u32)>, Vec<Show>)) {
    for (second, ticks) in ticks.iter().enumerate() {
        assert!(
            (f64::from(*ticks) - 60.0).abs() <= 0.5,
            "{what}: {ticks} pictures in second {}",
            second + 1
        );
    }
    let off: Vec<&(u32, u32)> = said.iter().filter(|(f, m)| f + m != 60).collect();
    assert!(off.is_empty(), "{what}: the tile said {off:?}");
}

/// Whatever the source's rate (5 to 60 a second, 55 and 60 made over at
/// 60 too) and size (a laptop's screen, a phone upright, 1440p, 4K), on
/// screens of 60, 144 and 165 Hz: 60 pictures a second, the tile saying
/// 60, pictures made between frames.
#[test]
fn every_source_shows_sixty_a_second() {
    for fps in [5.0, 15.0, 24.0, 25.0, 30.0, 50.0, 55.0, 60.0] {
        for (size, rate) in [
            ((1366, 768), 144),
            ((720, 1280), 60),
            ((2560, 1440), 165),
            ((3840, 2160), 144),
        ] {
            for stamped in [true, false] {
                let what = format!("{fps} a second, {size:?}, {rate} Hz, stamped {stamped}");
                let key = format!("sixty {what}");
                let got = ticks_and_said(&key, rate, &steady(fps, size, 8.0, 6.0), stamped, 6.0);
                assert_sixty(&what, &got);
                let made = got
                    .2
                    .iter()
                    .filter(|show| matches!(show, Show::Between { .. }))
                    .count();
                // Frames that don't fall on a tick are made over: at 60 a
                // second too, most of the pictures.
                assert!(
                    made as f64 >= got.2.len() as f64 * if fps >= 50.0 { 0.5 } else { 0.6 },
                    "{what}: {made} of {} pictures made",
                    got.2.len()
                );
            }
        }
    }
}

/// Frames that come unevenly (up to 45 ms late), in bursts (two at once,
/// then none for two gaps), with one lost here and there, a pause of a
/// second, a scene's new size, a decoder starting over: still 60 pictures
/// a second and the tile says 60, a frame held where none can be made.
#[test]
fn late_bursty_lost_and_new_frames_keep_sixty_a_second() {
    let size = (1280, 720);
    let jittery = steady(30.0, size, 45.0, 8.0);
    let bursty: Vec<_> = steady(30.0, size, 0.0, 8.0)
        .into_iter()
        .enumerate()
        .map(|(n, (filmed, came, size, restart))| {
            // Each odd frame comes with the next.
            let came = if n % 2 == 1 {
                came + 1000.0 / 30.0
            } else {
                came
            };
            (filmed, came, size, restart)
        })
        .collect();
    let lost: Vec<_> = steady(24.0, size, 5.0, 8.0)
        .into_iter()
        .enumerate()
        .filter(|(n, _)| n % 7 != 3 && !(40..44).contains(n))
        .map(|(_, frame)| frame)
        .collect();
    let paused: Vec<_> = steady(30.0, size, 5.0, 8.0)
        .into_iter()
        .filter(|(filmed, ..)| !(3000.0..4000.0).contains(filmed))
        .collect();
    let resized: Vec<_> = steady(30.0, size, 5.0, 8.0)
        .into_iter()
        .map(|(filmed, came, _, _)| {
            let size = if ((filmed / 1500.0) as u32).is_multiple_of(2) {
                (1280, 720)
            } else {
                (1180, 662)
            };
            (filmed, came, size, false)
        })
        .collect();
    let restarted: Vec<_> = steady(30.0, size, 5.0, 8.0)
        .into_iter()
        .enumerate()
        .map(|(n, (filmed, came, size, _))| (filmed, came, size, n % 45 == 44))
        .collect();
    let slow: Vec<_> = steady(3.0, (720, 1280), 30.0, 8.0);
    for (what, frames) in [
        ("jittery", jittery),
        ("bursty", bursty),
        ("lost", lost),
        ("paused", paused),
        ("resized", resized),
        ("restarted", restarted),
        ("three a second", slow),
    ] {
        for stamped in [true, false] {
            for rate in [60, 144, 160] {
                let key = format!("kept {what} {stamped} {rate}");
                let got = ticks_and_said(&key, rate, &frames, stamped, 8.0);
                assert_sixty(&format!("{what}, stamped {stamped}, {rate} Hz"), &got);
            }
        }
    }
}

/// Bursty frames stamped as they came keep an even pace: two at once, then
/// none for two gaps, and the time shown still steps 1/60 s, never back.
#[test]
fn bursty_frames_move_evenly() {
    let start = Instant::now();
    let mut pacer = Pacer::default();
    let mut cadence = Cadence::default();
    let ids: Vec<Id> = (0..240).map(|_| id()).collect();
    // Each odd frame comes 3 ms before the next.
    let came = |n: usize| 20.0 + 1000.0 / 30.0 * (n + n % 2) as f64 - 3.0 * (n % 2) as f64;
    let mut next = 0;
    let mut times = Vec::new();
    let mut last_tick = None;
    for k in 0..(144 * 7) {
        let now = f64::from(k) * 1000.0 / 144.0;
        while next < ids.len() && came(next) <= now {
            // As they came: no stamp.
            pacer.came(ids[next], (640, 360), None, start + ms(came(next)));
            next += 1;
        }
        let tick = cadence.tick(start + ms(now), ms(1000.0 / 144.0), ms(1000.0 / 60.0));
        if last_tick == Some(tick) || now < 2000.0 {
            last_tick = Some(tick);
            continue;
        }
        last_tick = Some(tick);
        let film = |id: Id| {
            ids.iter().position(|kept| *kept == id).expect("a frame") as f64 * 1000.0 / 30.0
        };
        let time = match pacer.show(tick) {
            Some(Show::Real(id)) => film(id),
            Some(Show::Between {
                first,
                second,
                time,
            }) => film(first) + f64::from(time) * (film(second) - film(first)),
            None => continue,
        };
        times.push(time);
    }
    let (mean, spread, least) = steps(&times);
    eprintln!("bursty: steps of {mean:.3} ms, spread {spread:.3} ms, least {least:.3}");
    assert!(least >= 0.0, "never back");
    assert!((mean - 1000.0 / 60.0).abs() < 0.5, "{mean} ms a step");
    assert!(spread < 4.0, "spread {spread} ms");
}

/// On the GPU, through the window's pipeline: at each size, odd ones and
/// 4K too, the picture halfway is made, not a frame and not refused; with
/// a budget nothing meets, it's made all the same at the coarsest scale;
/// and after an error the GPU reports, the passes are built again and
/// pictures made again.
#[test]
fn the_gpu_smooths_every_size_and_comes_back_after_an_error() {
    use iced::widget::shader::Pipeline as _;
    let Some((device, queue, name)) = device() else {
        return;
    };
    let gpu = (&device, &queue);
    let mut pipeline =
        crate::upscale::gpu::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    if !pipeline.smoother().wait(&device, &queue) {
        return;
    }
    let made = |pipeline: &mut crate::upscale::gpu::Pipeline, size: (u32, u32)| {
        let s = (size.0 as usize, size.1 as usize);
        let first = scene(s, (0.0, 0.0), (50.0, 50.0));
        let second = scene(s, (6.0, 4.0), (66.0, 44.0));
        let (a, b) = (
            Handle::from_rgba(size.0, size.1, first.clone()),
            Handle::from_rgba(size.0, size.1, second.clone()),
        );
        draw_smoothed(gpu, pipeline, &a, size, Show::Real(a.id()));
        let between = Show::Between {
            first: a.id(),
            second: b.id(),
            time: 0.5,
        };
        let halfway = draw_smoothed(gpu, pipeline, &b, size, between);
        assert!(
            most_apart(&halfway, &first) > 8,
            "{size:?}: not the first frame"
        );
        assert!(
            most_apart(&halfway, &second) > 8,
            "{size:?}: not the second frame"
        );
        pipeline.trim();
    };
    for size in SIZES {
        made(&mut pipeline, size);
        let smoother = pipeline.smoother();
        smoother.settle();
        eprintln!(
            "{name}: {size:?} smoothed at 1/{:?}, a picture {:?}",
            smoother.scale(size),
            smoother.cost(size)
        );
        assert!(smoother.scale(size).is_some(), "{size:?}: a scale chosen");
    }
    // A budget nothing meets: the coarsest scale, pictures all the same.
    pipeline.smoother().budget = Some(Duration::ZERO);
    let size = (1000, 562);
    made(&mut pipeline, size);
    pipeline.smoother().settle();
    assert_eq!(pipeline.smoother().scale(size), Some(rife::MOST_SCALE));
    pipeline.smoother().budget = None;
    // An error: built again, and on.
    pipeline.smoother().fail(None);
    assert!(gpu::smooths(), "still smoothed");
    assert!(pipeline.smoother().ask(&device, &queue), "not given up");
    assert!(!pipeline.smoother().ready(), "built again shortly");
    assert!(pipeline.smoother().wait(&device, &queue), "built again");
    made(&mut pipeline, (640, 360));
}

/// How a source looks on a screen of `rate` Hz drawn with some of its
/// frames missed: its frames given by `frames` (filmed and come, in ms),
/// stamped as filmed or as they came. Per tick of the pictures' clock, the
/// time in the film it shows, from the second second.
fn film_per_tick(
    rate: u32,
    frames: &[(f64, f64)],
    stamped: bool,
    missed: f64,
    seconds: f64,
) -> Vec<f64> {
    let start = Instant::now();
    let mut dice = Dice(41);
    let ids: Vec<Id> = frames.iter().map(|_| id()).collect();
    let film = |show: Show| {
        let of = |want: Id| frames[ids.iter().position(|id| *id == want).expect("a frame")].0;
        match show {
            Show::Real(id) => of(id),
            Show::Between {
                first,
                second,
                time,
            } => of(first) + f64::from(time) * (of(second) - of(first)),
        }
    };
    let period = 1000.0 / f64::from(rate);
    let (mut next, mut k) = (0, 0.0);
    let mut newest = None;
    let mut last_tick = None;
    let mut times = Vec::new();
    let key = format!("film {rate} {stamped} {missed} {}", frames.len());
    while k * period < 1000.0 * seconds {
        let now = k * period + 2.0 * dice.roll();
        k += 1.0;
        // A frame the window misses: drawn at the next.
        if dice.roll() < missed {
            continue;
        }
        while next < frames.len() && frames[next].1 <= now {
            newest = Some(next);
            next += 1;
        }
        let Some(n) = newest else { continue };
        let stamp = stamped.then(|| Stamp {
            filmed: start + ms(frames[n].0) + ms(1000.0),
            restart: false,
        });
        let at = start + ms(now) + ms(1000.0);
        let show = shown_on(&key, ids[n], (640, 360), stamp, at, rate);
        let tick = PACERS.with_borrow(|pacers| pacers[&key].ticked.map(|(time, _)| time));
        if tick != last_tick {
            last_tick = tick;
            if now > 1000.0 {
                times.push(film(show));
            }
        }
    }
    keep_smoothed(&HashSet::new());
    times
}

/// Glitches in the film times shown at each tick: steps back, ticks
/// that show what the one before did, and jumps of more than two ticks.
fn glitches(times: &[f64]) -> (usize, usize, usize, f64) {
    let steps: Vec<f64> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let back = steps.iter().filter(|step| **step < -0.5).count();
    let held = steps.iter().filter(|step| step.abs() <= 0.5).count();
    let jumped = steps
        .iter()
        .filter(|step| **step > 2.5 * 1000.0 / 60.0)
        .count();
    let mean = steps.iter().sum::<f64>() / steps.len().max(1) as f64;
    let spread =
        (steps.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / steps.len().max(1) as f64).sqrt();
    (back, held, jumped, spread)
}

/// Frames of a source over a network: filmed at `gaps` ms apart (each
/// from the list in turn by the dice), coming 20 ms later and up to
/// `late` ms more, the network stalling `stall` ms every few seconds.
fn network(gaps: &[f64], late: f64, stall: f64, seconds: f64, seed: u64) -> Vec<(f64, f64)> {
    let mut dice = Dice(seed);
    let mut frames = Vec::new();
    let mut filmed = 0.0;
    let mut stalled_until = 0.0_f64;
    let mut last_came = 0.0_f64;
    while filmed < seconds * 1000.0 {
        let mut came = filmed + 20.0 + late * dice.roll() * dice.roll();
        if stall > 0.0 && dice.roll() < 1.0 / 180.0 {
            stalled_until = came + stall;
        }
        came = came.max(stalled_until).max(last_came);
        last_came = came;
        frames.push((filmed, came));
        filmed += gaps[(dice.roll() * gaps.len() as f64) as usize % gaps.len()];
    }
    frames
}

/// A source: what it is, its frames (filmed and come, in ms), and whether
/// they're stamped by its clock.
type Case = (&'static str, Vec<(f64, f64)>, bool);

/// Sources over a network that stalls now and then, or streamed at "60"
/// and sending 35 to 45, on screens of 60, 144 and 160 Hz with a few draws
/// missed: what shows never steps back; stamped by their clock, as cameras
/// and streams are, on 144 and 160 Hz, it steps 1/60 s at every tick, held
/// only while the first stall outlasts the delay. With --nocapture, how
/// each looks.
#[test]
fn bad_networks_and_uneven_sources_move_evenly() {
    let sixty = 1000.0 / 60.0;
    let cases: Vec<Case> = vec![
        (
            "stream 60, steady",
            network(&[sixty], 4.0, 0.0, 30.0, 1),
            false,
        ),
        (
            "stream 60, jittery",
            network(&[sixty], 25.0, 0.0, 30.0, 2),
            false,
        ),
        (
            "stream 60, stalls",
            network(&[sixty], 12.0, 90.0, 30.0, 3),
            false,
        ),
        (
            "stream '60' really ~45",
            network(&[sixty, sixty, 2.0 * sixty], 12.0, 0.0, 30.0, 4),
            false,
        ),
        (
            "stream '60' really ~35",
            network(
                &[sixty, 2.0 * sixty, 2.0 * sixty, 3.0 * sixty],
                12.0,
                60.0,
                30.0,
                5,
            ),
            false,
        ),
        (
            "camera 30, rtp",
            network(&[1000.0 / 30.0], 25.0, 0.0, 30.0, 6),
            true,
        ),
        (
            "camera 30, rtp, stalls",
            network(&[1000.0 / 30.0], 15.0, 120.0, 30.0, 7),
            true,
        ),
    ];
    for rate in [60, 144, 160] {
        for (what, frames, stamped) in &cases {
            for (missed, stamped) in [(0.0, *stamped), (0.03, *stamped), (0.03, true)] {
                let times = film_per_tick(rate, frames, stamped, missed, 30.0);
                let (back, held, jumped, spread) = glitches(&times);
                println!(
                    "{rate:>3} Hz missed {missed:.2} stamped {stamped:<5} {what:<26} ticks/s {:.1} back {back:>3} held {held:>3} jumped {jumped:>3} spread {spread:.2} ms",
                    times.len() as f64 / 29.0
                );
                assert_eq!(back, 0, "{rate} Hz, {what}: stepped back");
                if stamped && rate > 60 {
                    assert!(
                        jumped == 0 && held <= 6 && spread < 1.5,
                        "{rate} Hz, {what}: held {held}, jumped {jumped}, spread {spread} ms"
                    );
                }
            }
        }
    }
}
