//! Upscale and AI Upscale: their passes, their shaders, what they do to an
//! edge, and the network on the GPU against the same on the CPU.

use super::*;
use iced::{Point, Rectangle, Size, wgpu, widget::shader};

#[test]
fn the_shaders_validate() {
    for (shader, wanted) in [
        (gpu::SHADER, &["vs", "deblock", "easu", "present"][..]),
        (
            ai::SHADER,
            &["conv_in", "conv_relu", "conv_skip", "conv_out"][..],
        ),
    ] {
        let module = naga::front::wgsl::parse_str(shader).expect("valid WGSL");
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
        for wanted in wanted {
            assert!(entries.contains(wanted), "{wanted} in {entries:?}");
        }
    }
}

#[test]
fn the_network_has_artcnn_c4f16s_weights() {
    let model = ai::model();
    let shapes: Vec<(usize, usize)> = model
        .iter()
        .map(|conv| (conv.outputs, conv.inputs))
        .collect();
    assert_eq!(
        shapes,
        [
            (16, 1),
            (16, 16),
            (16, 16),
            (16, 16),
            (16, 16),
            (16, 16),
            (4, 16)
        ]
    );
    let count: usize = model
        .iter()
        .map(|conv| conv.outputs * conv.inputs * 9 + conv.bias.len())
        .sum();
    assert_eq!(count, 12_340, "about 12 thousand, every one read");
    // As `cnn.wgsl` reads them: the first output's first weight, and the
    // last convolution's bias after its matrices.
    let first = ai::layer_bytes(&model[0]);
    let float = |bytes: &[u8], at: usize| {
        f32::from_le_bytes([
            bytes[at * 4],
            bytes[at * 4 + 1],
            bytes[at * 4 + 2],
            bytes[at * 4 + 3],
        ])
    };
    assert_eq!(float(&first, 0), model[0].weight(0, 0, 0, 0));
    // Tap 4 (the middle), output group 1, its row 2: output 6.
    assert_eq!(
        float(&first, 4 * 4 * 16 + 16 + 2),
        model[0].weight(6, 0, 1, 1)
    );
    let last = ai::layer_bytes(&model[6]);
    assert_eq!(float(&last, 144 * 16 + 3), model[6].bias[3]);
    // Input 9 (group 2, column 1) to output 3 at tap 7.
    assert_eq!(
        float(&last, (7 * 4 + 2) * 16 + 4 + 3),
        model[6].weight(3, 9, 2, 1)
    );
}

#[test]
fn the_passes_follow_the_sizes_and_the_renderer() {
    // 1080p in a 1440p full screen; 720p in 4K.
    assert_eq!(
        chain((1920, 1080), (2560, 1440), true, false),
        [Pass::Deblock, Pass::Easu, Pass::Rcas]
    );
    assert_eq!(
        chain((1280, 720), (3840, 2160), false, false),
        [Pass::Unsharp, Pass::Lanczos]
    );
    // Its own size, or smaller (a tile, the corner): sharpened alone.
    for (gpu, alone) in [(true, Pass::Rcas), (false, Pass::Unsharp)] {
        assert_eq!(chain((1280, 720), (1280, 720), gpu, false), [alone]);
        assert_eq!(chain((1920, 1080), (480, 270), gpu, false), [alone]);
    }
    // Grown on one side only, as a cropped stream: grown.
    assert_eq!(
        chain((1920, 1080), (1600, 1200), true, false)[1],
        Pass::Easu
    );
}

#[test]
fn ai_upscale_runs_the_network_only_on_the_gpu_and_only_to_grow() {
    // Twice the size: the network's picture is the size drawn.
    assert_eq!(
        chain((1280, 720), (2560, 1440), true, true),
        [Pass::Deblock, Pass::Cnn, Pass::Rcas]
    );
    // Any other: EASU from the network's picture to the size drawn.
    assert_eq!(
        chain((1280, 720), (3840, 2160), true, true),
        [Pass::Deblock, Pass::Cnn, Pass::Easu, Pass::Rcas]
    );
    assert_eq!(
        chain((1920, 1080), (2560, 1440), true, true),
        [Pass::Deblock, Pass::Cnn, Pass::Easu, Pass::Rcas]
    );
    // Not drawn larger: passed through to RCAS, as Upscale.
    assert_eq!(chain((1280, 720), (1280, 720), true, true), [Pass::Rcas]);
    assert_eq!(chain((1920, 1080), (640, 360), true, true), [Pass::Rcas]);
    // The CPU has no network: Upscale's passes.
    assert_eq!(
        chain((1280, 720), (2560, 1440), false, true),
        [Pass::Unsharp, Pass::Lanczos]
    );
}

#[test]
fn ai_upscale_needs_compute_passes_and_room_for_its_buffers() {
    let limits = iced::wgpu::Limits::default();
    assert!(ai::runs_on(&limits));
    assert!(ai::runs_on(&iced::wgpu::Limits::downlevel_defaults()));
    assert!(!ai::runs_on(
        &iced::wgpu::Limits::downlevel_webgl2_defaults()
    ));
    assert!(ai::fits((1280, 720), &limits));
    assert!(ai::fits((1920, 1080), &limits));
    // 4K's channels would take 265 MB a texture.
    assert!(!ai::fits((3840, 2160), &limits));
    assert!(!ai::fits((0, 720), &limits));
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
    // WGPU_BACKEND=dx12 tries Direct3D 12, as the Windows app draws with.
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
    let (device, queue) = now(adapter.request_device(&wgpu::DeviceDescriptor::default()))?.ok()?;
    Some((device, queue, name))
}

/// Direct3D 12's compiler (FXC) spent about 50 seconds on each of the
/// network's passes while wgpu zeroed their workgroup memory first, on the
/// window's thread: the window hung each time Upscale was turned on. As
/// Direct3D gets it, the HLSL zeroes none.
#[test]
fn direct3d_gets_the_networks_passes_without_zeroing_their_memory() {
    let module = naga::front::wgsl::parse_str(ai::SHADER).expect("valid WGSL");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .expect("it validates");
    let hlsl = |zeroed: bool| {
        let options = naga::back::hlsl::Options {
            zero_initialize_workgroup_memory: zeroed,
            ..Default::default()
        };
        let mut out = String::new();
        naga::back::hlsl::Writer::new(
            &mut out,
            &options,
            &naga::back::hlsl::PipelineOptions { entry_point: None },
        )
        .write(&module, &info, None)
        .expect("HLSL");
        out
    };
    let zeroing = "all(__local_invocation_id == uint3(0u, 0u, 0u))";
    assert!(hlsl(true).contains(zeroing), "as wgpu has it unless told");
    assert!(!hlsl(ai::compilation().zero_initialize_workgroup_memory).contains(zeroing));
}

/// One frame of `from` pixels drawn over `to` prepared, with AI Upscale
/// where `ai`.
fn prepare_one(
    pipeline: &mut gpu::Pipeline,
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    (from, to): ((u32, u32), (u32, u32)),
    ai: bool,
) {
    use shader::Primitive as _;
    let picture = Rectangle::new(Point::ORIGIN, Size::new(to.0 as f32, to.1 as f32));
    let viewport = shader::Viewport::with_physical_size(Size::new(to.0, to.1), 1.0);
    let pixels = test_card((from.0 as usize, from.1 as usize));
    let handle = raster::Handle::from_rgba(from.0, from.1, pixels);
    let frame = gpu::Upscaled::new("test", &handle, from, picture, (picture, 0.0), 1.0, ai)
        .expect("pixels");
    frame.prepare(pipeline, device, queue, &picture, &viewport);
}

/// The window leaves an upscaled video as it is while this says it's the
/// same picture: only for the same frame, drawn the same way in the same
/// place.
#[test]
fn a_frame_drawn_again_is_the_same_picture() {
    use shader::{Pipeline as _, Primitive as _};
    let Some((device, queue, _)) = device() else {
        return;
    };
    let mut pipeline = gpu::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let from = (320, 180);
    let handle = |shade: u8| raster::Handle::from_rgba(from.0, from.1, vec![shade; 320 * 180 * 4]);
    let viewport = shader::Viewport::with_physical_size(Size::new(1280, 720), 1.0);
    let mut drawn = |handle: &raster::Handle, at: Rectangle, opacity: f32| {
        let frame = gpu::Upscaled::new("test", handle, from, at, (at, 0.0), opacity, false)
            .expect("pixels");
        assert_eq!(frame.drawn(&pipeline), None, "not prepared");
        frame.prepare(&mut pipeline, &device, &queue, &at, &viewport);
        frame.drawn(&pipeline).expect("prepared")
    };
    let at = |x: f32, width: f32| {
        Rectangle::new(Point::new(x, 0.0), Size::new(width, width * 9.0 / 16.0))
    };
    let (one, other) = (handle(40), handle(200));
    let first = drawn(&one, at(0.0, 640.0), 1.0);
    assert_eq!(drawn(&one, at(0.0, 640.0), 1.0), first);
    let mut before = vec![first];
    for (frame, place, opacity) in [
        (&other, at(0.0, 640.0), 1.0),
        (&other, at(8.0, 640.0), 1.0),
        (&other, at(8.0, 640.0), 0.5),
        (&other, at(8.0, 320.0), 0.5),
        // As it was first, though its textures may be other ones since.
        (&one, at(0.0, 640.0), 1.0),
    ] {
        let now = drawn(frame, place, opacity);
        assert!(!before.contains(&now), "{place:?} at {opacity}");
        assert_eq!(drawn(frame, place, opacity), now);
        before.push(now);
    }
}

/// A video's options turned off: its textures go at once, not two
/// seconds after it was last drawn; only its own, and only when asked.
#[test]
fn turned_off_a_sources_textures_go_at_once() {
    use shader::Pipeline as _;
    let Some((device, queue, _)) = device() else {
        return;
    };
    let gpu = (&device, &queue);
    let mut pipeline = gpu::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    prepare_one(&mut pipeline, gpu, ((320, 180), (640, 360)), false);
    assert!(pipeline.keeps("test"));
    pipeline.let_go_of("other", true, true);
    pipeline.let_go_of("test", false, true);
    assert!(pipeline.keeps("test"), "still drawn, smoothed or not");
    pipeline.let_go_of("test", true, false);
    assert!(!pipeline.keeps("test"));
}

/// A minimized window draws no frame at whose end its videos' textures
/// would go: asked to rest, the pipeline lets go of them, but for those
/// another window drew just now.
#[test]
fn a_minimized_windows_textures_go_with_no_frame() {
    use shader::Pipeline as _;
    let Some((device, queue, _)) = device() else {
        return;
    };
    let gpu = (&device, &queue);
    let mut pipeline = gpu::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    prepare_one(&mut pipeline, gpu, ((320, 180), (640, 360)), false);
    assert!(pipeline.rest(), "drawn just now, it waits");
    assert!(pipeline.keeps("test"));
    let later = std::time::Instant::now() + std::time::Duration::from_secs(3);
    assert!(!pipeline.rest_at(later), "nothing left to wait for");
    assert!(!pipeline.keeps("test"));
}

/// Plain Upscale never builds AI Upscale's passes, and the first frame
/// asking for AI Upscale doesn't wait for them: it's drawn through
/// Upscale's passes while they're built on a thread of their own.
#[test]
fn ai_upscales_passes_are_built_beside_the_window() {
    use shader::Pipeline as _;
    let Some((device, queue, _)) = device() else {
        return;
    };
    let gpu = (&device, &queue);
    let mut pipeline = gpu::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let sizes = ((320, 180), (640, 360));
    prepare_one(&mut pipeline, gpu, sizes, false);
    assert!(!pipeline.ai_asked(), "plain Upscale builds no network");
    prepare_one(&mut pipeline, gpu, sizes, true);
    assert!(pipeline.ai_asked());
    if !pipeline.build_ai(&device, &queue) {
        return;
    }
    prepare_one(&mut pipeline, gpu, sizes, true);
    assert!(
        pipeline.ai_cost(sizes.0).is_some(),
        "the network runs once built"
    );
}

/// A size AI Upscale hasn't timed is drawn through Upscale's passes while
/// it's timed on a thread of its own, the window not waiting, then through
/// the network.
#[test]
fn a_new_size_is_timed_beside_the_window() {
    use shader::Pipeline as _;
    let Some((device, queue, _)) = device() else {
        return;
    };
    let gpu = (&device, &queue);
    let mut pipeline = gpu::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    if !pipeline.build_ai(&device, &queue) {
        return;
    }
    pipeline.waits = false;
    let sizes = ((320, 180), (640, 360));
    prepare_one(&mut pipeline, gpu, sizes, true);
    assert_eq!(pipeline.ai_cost(sizes.0), None, "not waited for");
    let started = std::time::Instant::now();
    while pipeline.ai_cost(sizes.0).is_none() {
        assert!(started.elapsed().as_secs() < 30, "timed");
        std::thread::sleep(std::time::Duration::from_millis(10));
        prepare_one(&mut pipeline, gpu, sizes, true);
    }
}

/// An error the GPU reports in AI Upscale's passes is caught, not a
/// panic, and the video goes on through Upscale's passes.
#[test]
fn an_error_on_the_gpu_leaves_ai_upscale_to_upscale() {
    use shader::Pipeline as _;
    let Some((device, queue, _)) = device() else {
        return;
    };
    let gpu = (&device, &queue);
    let mut pipeline = gpu::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    if !pipeline.build_ai(&device, &queue) {
        return;
    }
    let sizes = ((320, 180), (640, 360));
    prepare_one(&mut pipeline, gpu, sizes, true);
    assert!(pipeline.ai_ready());
    pipeline.spoil();
    prepare_one(&mut pipeline, gpu, sizes, true);
    assert!(!pipeline.ai_ready(), "AI Upscale gives way");
    assert!(!gpu::failed(), "Upscale goes on");
    prepare_one(&mut pipeline, gpu, sizes, true);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the GPU finishes");
}

/// What [`draw_on_gpu`] gives: the last frame's pixels, each frame's
/// times (the upload alone, `prepare`, the draw), and what AI Upscale's
/// network was timed at.
type Drawn = (
    Vec<u8>,
    Vec<[std::time::Duration; 3]>,
    Option<std::time::Duration>,
);

/// Draws `frames` (RGBA of `from`, a new frame each) as Upscale (or AI
/// Upscale) does over `to` pixels at `sharpness`, and reads the last back.
/// Each step is waited for.
fn draw_on_gpu(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    frames: &[Vec<u8>],
    (from, to): ((u32, u32), (u32, u32)),
    ai: bool,
    sharpness: f32,
) -> Drawn {
    use shader::{Pipeline as _, Primitive as _};
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut pipeline = gpu::Pipeline::new(device, queue, format);
    if ai {
        pipeline.build_ai(device, queue);
    }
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
        let mut frame = gpu::Upscaled::new("test", &handle, from, picture, (picture, 0.0), 1.0, ai)
            .expect("pixels");
        frame.sharpness = sharpness;
        frame.strength = 1.0;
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
    (pixels, times, pipeline.ai_cost(from))
}

#[test]
fn the_gpu_grows_an_edge_sharper_than_bilinear_without_ringing() {
    let Some((device, queue, name)) = device() else {
        eprintln!("no GPU wgpu can open: skipped");
        return;
    };
    let (width, height) = (32, 8);
    let source = soft_edge(width, height);
    let (grown, ..) = draw_on_gpu(
        (&device, &queue),
        std::slice::from_ref(&source),
        ((32, 8), (64, 16)),
        false,
        DEFAULT,
    );
    eprintln!("on {name}: {:?}", row(&grown, 64, 8));
    assert_sharper(&grown, width, &source);
    assert!(grown.chunks(4).all(|pixel| pixel[3] == 255), "opaque");
}

// ---------------------------------------------------------------------------
// Where the picture lands: upscaled or not, the same place

/// A soft round spot of light, a Gaussian of `sigma` pixels, centred at
/// `centre` (pixel `i` spans `i` to `i + 1`) on a grey ground, as RGBA.
fn spot((width, height): (usize, usize), centre: (f32, f32), sigma: f32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let (dx, dy) = (x as f32 + 0.5 - centre.0, y as f32 + 0.5 - centre.1);
            let light = (-(dx * dx + dy * dy) / (2.0 * sigma * sigma)).exp();
            let value = (40.0 + 200.0 * light).round() as u8;
            pixels.extend([value, value, value, 255]);
        }
    }
    pixels
}

/// The middle of the light over the grey ground in `pixels` (RGBA of
/// `width`), in the same units as [`spot`]'s centre.
fn centroid(pixels: &[u8], width: usize) -> (f32, f32) {
    let (mut sum, mut x_sum, mut y_sum) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (index, pixel) in pixels.chunks_exact(4).enumerate() {
        let light = (f64::from(pixel[1]) - 48.0).max(0.0);
        let (x, y) = ((index % width) as f64 + 0.5, (index / width) as f64 + 0.5);
        sum += light;
        x_sum += light * x;
        y_sum += light * y;
    }
    ((x_sum / sum) as f32, (y_sum / sum) as f32)
}

/// `pixels` (RGBA of `from`) grown bilinearly to `to`, pixel centres on
/// pixel centres, as the window draws a frame it doesn't upscale.
fn bilinear_to(pixels: &[u8], from: (usize, usize), to: (usize, usize)) -> Vec<u8> {
    let sample = |x: f32, y: f32| {
        let x = (x - 0.5).clamp(0.0, from.0 as f32 - 1.0);
        let y = (y - 0.5).clamp(0.0, from.1 as f32 - 1.0);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(from.0 - 1), (y0 + 1).min(from.1 - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| f32::from(pixels[(y * from.0 + x) * 4 + 1]);
        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
        let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
        (top * (1.0 - fy) + bottom * fy).round() as u8
    };
    let mut out = Vec::with_capacity(to.0 * to.1 * 4);
    for y in 0..to.1 {
        for x in 0..to.0 {
            let value = sample(
                (x as f32 + 0.5) * from.0 as f32 / to.0 as f32,
                (y as f32 + 0.5) * from.1 as f32 / to.1 as f32,
            );
            out.extend([value, value, value, 255]);
        }
    }
    out
}

/// Turning Upscale or AI Upscale on moved the picture up or down. A spot
/// of light, grown twice and by a fraction through Upscale's passes and AI
/// Upscale's network, lands where bilinear growing puts it, within a tenth
/// of a pixel of the picture drawn, across and down (half a pixel would be
/// seen).
#[test]
fn upscaling_moves_nothing_on_the_picture() {
    let Some((device, queue, name)) = device() else {
        eprintln!("no GPU wgpu can open: skipped");
        return;
    };
    let from = (96_usize, 64_usize);
    for centre in [(37.3_f32, 21.7_f32), (60.5, 40.25)] {
        let source = spot(from, centre, 2.0);
        for to in [(192_u32, 128_u32), (144, 96), (250, 167)] {
            let to_size = (to.0 as usize, to.1 as usize);
            let bilinear = centroid(&bilinear_to(&source, from, to_size), to_size.0);
            let scale = (to.0 as f32 / from.0 as f32, to.1 as f32 / from.1 as f32);
            let exact = (centre.0 * scale.0, centre.1 * scale.1);
            for ai in [false, true] {
                let (grown, _, cost) = draw_on_gpu(
                    (&device, &queue),
                    std::slice::from_ref(&source),
                    ((from.0 as u32, from.1 as u32), to),
                    ai,
                    DEFAULT,
                );
                let made = centroid(&grown, to_size.0);
                eprintln!(
                    "on {name}, {from:?} to {to:?}, {}: at {made:?}, bilinear {bilinear:?}, exact {exact:?}",
                    if ai { "AI Upscale" } else { "Upscale" }
                );
                assert!(!ai || cost.is_some(), "the network ran");
                for (made, bilinear) in [(made.0, bilinear.0), (made.1, bilinear.1)] {
                    assert!(
                        (made - bilinear).abs() < 0.1,
                        "{from:?} to {to:?}, ai {ai}: {made} against {bilinear}"
                    );
                }
            }
        }
    }
}

/// The picture is drawn where the window draws it as an image, to the
/// pixel, with Upscale on or off: in a scrolled list or a gliding tile,
/// whose layer moves it, and at any display scale. Before, the upscaled
/// one was drawn where the list hadn't scrolled.
#[test]
fn the_upscaled_picture_takes_the_images_place() {
    use iced::{Transformation, Vector};
    // A tile and its picture as the video widget lays them out.
    let tile = Rectangle::new(Point::new(12.0, 340.5), Size::new(633.6, 356.8));
    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let drawn = (1280.0_f32 * scale * 0.4).round();
        let height = (720.0_f32 * scale * 0.4).round();
        let x = (tile.x * scale + (tile.width * scale - drawn) / 2.0).round() / scale;
        let y = (tile.y * scale + (tile.height * scale - height) / 2.0).round() / scale;
        let picture = Rectangle::new(Point::new(x, y), Size::new(drawn / scale, height / scale));
        for moved in [
            Transformation::IDENTITY,
            Transformation::translate(0.0, -123.37),
            Transformation::translate(7.25, 3.5),
        ] {
            let clip = picture;
            let bounds = clip * moved;
            let placed = gpu::place(picture, clip, bounds, scale, true);
            // The image pipeline: the picture moved by its layer, at the
            // display's scale, its corners on whole pixels.
            let image = picture * moved;
            let corner = |x: f32, y: f32| ((x * scale).round(), (y * scale).round());
            let (left, top) = corner(image.x, image.y);
            let (right, bottom) = corner(image.x + image.width, image.y + image.height);
            assert_eq!(
                (placed.x, placed.y, placed.width, placed.height),
                (left, top, right - left, bottom - top),
                "scale {scale}, moved {:?}",
                moved.translation()
            );
            let shift: Vector = moved.translation();
            assert_eq!(
                placed.y,
                ((picture.y + shift.y) * scale).round(),
                "the picture scrolls with its tile"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// AI Upscale's network, on the CPU as a reference

/// BT.709's luma, as `cnn.wgsl`'s.
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// AI Upscale's network on the CPU, as `cnn.wgsl` runs it (past the edges
/// each convolution reads its nearest pixel): `luma` of `size`, 0 to 1,
/// doubled.
fn reference_network(luma: &[f32], (width, height): (usize, usize)) -> Vec<f32> {
    let model = ai::model();
    let at = |x: isize, y: isize| {
        y.clamp(0, height as isize - 1) as usize * width + x.clamp(0, width as isize - 1) as usize
    };
    let conv = |input: &[Vec<f32>], layer: &ai::Conv| -> Vec<Vec<f32>> {
        (0..layer.outputs)
            .map(|output| {
                (0..width * height)
                    .map(|pixel| {
                        let (x, y) = ((pixel % width) as isize, (pixel / width) as isize);
                        let mut sum = layer.bias[output];
                        for (channel, values) in input.iter().enumerate() {
                            for row in 0..3 {
                                for column in 0..3 {
                                    sum += layer.weight(output, channel, row, column)
                                        * values[at(x + column as isize - 1, y + row as isize - 1)];
                                }
                            }
                        }
                        sum
                    })
                    .collect()
            })
            .collect()
    };
    let first = conv(&[luma.to_vec()], &model[0]);
    let mut channels = first.clone();
    for layer in &model[1..5] {
        channels = conv(&channels, layer);
        for value in channels.iter_mut().flatten() {
            *value = value.max(0.0);
        }
    }
    let mut channels = conv(&channels, &model[5]);
    for (channel, skip) in channels.iter_mut().zip(&first) {
        for (value, skip) in channel.iter_mut().zip(skip) {
            *value += skip;
        }
    }
    let out = conv(&channels, &model[6]);
    // Depth to space: output k is the pixel k % 2 across, k / 2 down.
    let mut doubled = vec![0.0; 4 * width * height];
    for pixel in 0..width * height {
        let (x, y) = (pixel % width, pixel / width);
        for (k, values) in out.iter().enumerate() {
            doubled[(2 * y + k / 2) * 2 * width + 2 * x + k % 2] = values[pixel].clamp(0.0, 1.0);
        }
    }
    doubled
}

/// `fsr.wgsl`'s deblocking on the CPU: RGBA bytes of `size` to RGB, 0 to
/// 1, rounded to bytes as its texture keeps them.
fn reference_deblock(pixels: &[u8], (width, height): (usize, usize)) -> Vec<[f32; 3]> {
    let load = |x: isize, y: isize| {
        let at = (y.clamp(0, height as isize - 1) as usize * width
            + x.clamp(0, width as isize - 1) as usize)
            * 4;
        [0, 1, 2].map(|channel| f32::from(pixels[at + channel]) / 255.0)
    };
    (0..width * height)
        .map(|pixel| {
            let (x, y) = ((pixel % width) as isize, (pixel / width) as isize);
            let centre = load(x, y);
            let mut sum = centre;
            let mut weight = 1.0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let near = load(x + dx, y + dy);
                    let distance: f32 = (0..3).map(|c| (near[c] - centre[c]).powi(2)).sum();
                    let w = if dx != 0 && dy != 0 { 0.3 } else { 0.5 }
                        * (-distance * (110.0 / 3.0)).exp();
                    for c in 0..3 {
                        sum[c] += near[c] * w;
                    }
                    weight += w;
                }
            }
            sum.map(|value| (value / weight * 255.0).round() / 255.0)
        })
        .collect()
}

/// RGB of `size` grown twice bilinearly, clamped at the edges, as a
/// texture's sampler does.
fn bilinear_twice(rgb: &[[f32; 3]], (width, height): (usize, usize)) -> Vec<[f32; 3]> {
    let at = |x: isize, y: isize| {
        rgb[y.clamp(0, height as isize - 1) as usize * width
            + x.clamp(0, width as isize - 1) as usize]
    };
    (0..4 * width * height)
        .map(|pixel| {
            let (x, y) = (pixel % (2 * width), pixel / (2 * width));
            let (sx, sy) = ((x as f32 + 0.5) / 2.0 - 0.5, (y as f32 + 0.5) / 2.0 - 0.5);
            let (fx, fy) = (sx.floor(), sy.floor());
            let (px, py) = (sx - fx, sy - fy);
            let (fx, fy) = (fx as isize, fy as isize);
            let [a, b, c, d] = [
                at(fx, fy),
                at(fx + 1, fy),
                at(fx, fy + 1),
                at(fx + 1, fy + 1),
            ];
            [0, 1, 2].map(|ch| {
                (a[ch] * (1.0 - px) + b[ch] * px) * (1.0 - py)
                    + (c[ch] * (1.0 - px) + d[ch] * px) * py
            })
        })
        .collect()
}

/// AI Upscale's picture of RGBA `pixels` of `size` at twice the size, on
/// the CPU, as the GPU draws it at strength 1 and no sharpening: RGBA bytes.
fn reference_ai(pixels: &[u8], size: (usize, usize)) -> Vec<u8> {
    let clean = reference_deblock(pixels, size);
    let luma: Vec<f32> = clean
        .iter()
        .map(|rgb| {
            rgb.iter()
                .zip(LUMA)
                .map(|(value, weight)| value * weight)
                .sum()
        })
        .collect();
    let network = reference_network(&luma, size);
    bilinear_twice(&clean, size)
        .iter()
        .zip(network)
        .flat_map(|(rgb, luma)| {
            let base: f32 = rgb
                .iter()
                .zip(LUMA)
                .map(|(value, weight)| value * weight)
                .sum();
            let [r, g, b] =
                rgb.map(|value| ((value + luma - base).clamp(0.0, 1.0) * 255.0).round() as u8);
            [r, g, b, 255]
        })
        .collect()
}

/// A colourful test card of `size`: a gradient, a checkerboard's edges and
/// waves.
fn test_card((width, height): (usize, usize)) -> Vec<u8> {
    (0..width * height)
        .flat_map(|pixel| {
            let (x, y) = (pixel % width, pixel / width);
            let red = (x * 255 / width) as u8;
            let green = if (x / 5 + y / 4) % 2 == 0 { 200 } else { 50 };
            let blue = ((x as f32 * 0.6 + y as f32 * 0.3).sin() * 100.0 + 128.0) as u8;
            [red, green, blue, 255]
        })
        .collect()
}

#[test]
fn the_gpus_network_matches_the_cpus() {
    let Some((device, queue, name)) = device() else {
        eprintln!("no GPU wgpu can open: skipped");
        return;
    };
    // Not a whole number of workgroups (16 by 8) either way.
    let size = (37, 21);
    let source = test_card(size);
    let (drawn, ..) = draw_on_gpu(
        (&device, &queue),
        std::slice::from_ref(&source),
        ((37, 21), (74, 42)),
        true,
        0.0,
    );
    let wanted = reference_ai(&source, size);
    let differences: Vec<u8> = drawn
        .iter()
        .zip(&wanted)
        .enumerate()
        .filter(|(at, _)| at % 4 != 3)
        .map(|(_, (gpu, cpu))| gpu.abs_diff(*cpu))
        .collect();
    let most = differences.iter().copied().max().unwrap_or(0);
    let mean = differences.iter().map(|&d| f64::from(d)).sum::<f64>() / differences.len() as f64;
    eprintln!(
        "on {name}: the GPU's network within {most} levels of the CPU's, {mean:.3} on average"
    );
    assert!(most <= 4, "within 4 levels: {most}");
    assert!(mean < 0.5, "{mean} on average");
    // It's the network's, not a bilinear stretch's.
    let plain = reference_deblock(&source, size);
    let stretched: Vec<u8> = bilinear_twice(&plain, size)
        .iter()
        .flat_map(|rgb| {
            let [r, g, b] = rgb.map(|value| (value * 255.0).round() as u8);
            [r, g, b, 255]
        })
        .collect();
    let apart = drawn
        .iter()
        .zip(&stretched)
        .filter(|(gpu, plain)| gpu.abs_diff(**plain) > 8)
        .count();
    assert!(apart > 100, "{apart} bytes apart from bilinear's");
}

/// A sharp drawing's luma of `size`, 0 to 1, each pixel the average of 4
/// by 4 samples: a gradient, a disc, a slanted line, bars and blocks.
fn drawing((width, height): (usize, usize)) -> Vec<f32> {
    let at = |x: f32, y: f32| -> f32 {
        let (u, v) = (x / width as f32, y / height as f32);
        let mut value = 0.2 + 0.3 * u;
        if (u - 0.32).hypot(v - 0.32) < 0.18 {
            value = 0.85;
        }
        if ((v - 0.9 * u - 0.05).abs()) < 0.012 {
            value = 0.1;
        }
        if u > 0.6 && v < 0.45 && (x / 3.0).floor() as i32 % 2 == 0 {
            value = 0.9;
        }
        if v > 0.62
            && u > 0.1
            && u < 0.9
            && ((x / 9.0).floor() as i32 + (y / 7.0).floor() as i32) % 3 == 0
        {
            value = 0.15;
        }
        value
    };
    (0..width * height)
        .map(|pixel| {
            let (x, y) = ((pixel % width) as f32, (pixel / width) as f32);
            let mut sum = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    sum += at(x + (sx as f32 + 0.5) / 4.0, y + (sy as f32 + 0.5) / 4.0);
                }
            }
            sum / 16.0
        })
        .collect()
}

/// `luma` of `size` halved, each pixel the average of 2 by 2.
fn halved(luma: &[f32], (width, height): (usize, usize)) -> Vec<f32> {
    (0..width / 2 * (height / 2))
        .map(|pixel| {
            let (x, y) = (pixel % (width / 2) * 2, pixel / (width / 2) * 2);
            (luma[y * width + x]
                + luma[y * width + x + 1]
                + luma[(y + 1) * width + x]
                + luma[(y + 1) * width + x + 1])
                / 4.0
        })
        .collect()
}

/// `luma` of `size` grown twice by bicubic (Keys, a = -0.5).
fn bicubic_twice(luma: &[f32], (width, height): (usize, usize)) -> Vec<f32> {
    let kernel = |x: f32| {
        let (x, a) = (x.abs(), -0.5);
        if x < 1.0 {
            (a + 2.0) * x.powi(3) - (a + 3.0) * x * x + 1.0
        } else if x < 2.0 {
            a * x.powi(3) - 5.0 * a * x * x + 8.0 * a * x - 4.0 * a
        } else {
            0.0
        }
    };
    let at = |x: isize, y: isize| {
        luma[y.clamp(0, height as isize - 1) as usize * width
            + x.clamp(0, width as isize - 1) as usize]
    };
    (0..4 * width * height)
        .map(|pixel| {
            let (x, y) = (pixel % (2 * width), pixel / (2 * width));
            let (sx, sy) = ((x as f32 + 0.5) / 2.0 - 0.5, (y as f32 + 0.5) / 2.0 - 0.5);
            let (fx, fy) = (sx.floor() as isize, sy.floor() as isize);
            let mut sum = 0.0;
            for j in -1..=2 {
                for i in -1..=2 {
                    sum += at(fx + i, fy + j)
                        * kernel(sx - (fx + i) as f32)
                        * kernel(sy - (fy + j) as f32);
                }
            }
            sum.clamp(0.0, 1.0)
        })
        .collect()
}

/// The peak signal to noise ratio of `made` against `truth`, both of
/// `size`, in dB, leaving out 4 pixels at each edge.
fn psnr(made: &[f32], truth: &[f32], (width, height): (usize, usize)) -> f64 {
    let mut sum = 0.0;
    let mut count = 0.0;
    for y in 4..height - 4 {
        for x in 4..width - 4 {
            let error = f64::from(made[y * width + x] - truth[y * width + x]);
            sum += error * error;
            count += 1.0;
        }
    }
    10.0 * (1.0 / (sum / count)).log10()
}

#[test]
fn the_network_rebuilds_a_halved_drawing_closer_than_bicubic() {
    let size = (128, 96);
    let truth = drawing(size);
    let half = (size.0 / 2, size.1 / 2);
    let small = halved(&truth, size);
    let network = psnr(&reference_network(&small, half), &truth, size);
    let bicubic = psnr(&bicubic_twice(&small, half), &truth, size);
    eprintln!("halved and grown back: the network {network:.2} dB, bicubic {bicubic:.2} dB");
    assert!(
        network > bicubic + 0.5,
        "{network} against bicubic's {bicubic}"
    );
    // On the GPU too, as AI Upscale draws it (deblocked first).
    let Some((device, queue, name)) = device() else {
        return;
    };
    let pixels: Vec<u8> = small
        .iter()
        .flat_map(|value| {
            let byte = (value * 255.0).round() as u8;
            [byte, byte, byte, 255]
        })
        .collect();
    let (drawn, ..) = draw_on_gpu(
        (&device, &queue),
        &[pixels],
        (
            (half.0 as u32, half.1 as u32),
            (size.0 as u32, size.1 as u32),
        ),
        true,
        0.0,
    );
    let drawn: Vec<f32> = drawn
        .chunks(4)
        .map(|pixel| f32::from(pixel[1]) / 255.0)
        .collect();
    let on_gpu = psnr(&drawn, &truth, size);
    eprintln!("on {name}: {on_gpu:.2} dB");
    assert!(on_gpu > bicubic, "{on_gpu} against bicubic's {bicubic}");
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
            let (_, steps, _) = draw_on_gpu((device, queue), &frames, (from, to), false, DEFAULT);
            let step = |which: usize| middle(steps[2..].iter().map(|times| times[which]).collect());
            eprintln!(
                "{from:?} to {to:?} on {name}: upload {:?}, upload + deblock + EASU {:?}, RCAS drawn {:?}, all waited for",
                step(0),
                step(1),
                step(2),
            );
        }
    }
    // AI Upscale: 720p to 1440p and 1080p to 2160p, the network alone as
    // `gpu::Pipeline` times it for its budget, and the whole frame.
    let Some((device, queue, name)) = &gpu else {
        return;
    };
    for (from, to) in [((1280, 720), (2560, 1440)), ((1920, 1080), (3840, 2160))] {
        let frames: Vec<Vec<u8>> = (0..12_u8)
            .map(|seed| {
                test_card((from.0 as usize, from.1 as usize))
                    .into_iter()
                    .map(|byte| byte.wrapping_add(seed))
                    .collect()
            })
            .collect();
        let (_, steps, cost) = draw_on_gpu((device, queue), &frames, (from, to), true, DEFAULT);
        let step = |which: usize| middle(steps[2..].iter().map(|times| times[which]).collect());
        eprintln!(
            "AI Upscale {from:?} to {to:?} on {name}: the network {cost:?} (budget {:?}), upload {:?}, upload + deblock + network + EASU {:?}, RCAS drawn {:?}, all waited for",
            ai::BUDGET,
            step(0),
            step(1),
            step(2),
        );
    }
}
