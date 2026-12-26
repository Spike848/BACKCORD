//! AI Smoothness's network on the GPU: [`super::rife`]'s layers as
//! `rife.wgsl`'s compute passes over a pair of frames, making the picture
//! at a time between them, the frames' own size, in a texture of its own.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use iced::{advanced::image::Id, wgpu};

use super::{
    Show,
    rife::{self, Layer},
};

/// The most one picture may cost the GPU at a size: past it, the network
/// works coarser over that size ([`choose_scale`]), never stopping.
pub const BUDGET: Duration = Duration::from_millis(6);

/// How much of each second the GPU may spend making pictures, every
/// smoothed source's together: with several, each one's budget is less
/// than [`BUDGET`] ([`budget`]).
const SHARE: f64 = 0.75;

/// The most the network's buffers and textures may take at a size, its
/// weights included: past it, it works coarser too.
pub const MOST_BYTES: u64 = 256 << 20;

/// How far apart the two frames warped to the time may be on average, 0 to
/// 1 a channel, before the picture is taken for a wrong one (a cut, or what
/// the flow can't follow), and the nearer real frame shown instead. A quick
/// move uncovers more of the picture, where the two disagree, and is still
/// made: a held frame in the middle of a move shows as a stutter.
pub const MOST_ERROR: f32 = 0.1;

/// How far the flow may move a pixel on average, as a share of the frame's
/// width, before the same.
pub const MOST_FLOW: f32 = 0.125;

/// How many rows, 8 apart, each invocation of `conv_s1` and `conv_s2`
/// makes, as `rife.wgsl` has them.
const CONV_S1_ROWS: u32 = 4;
const CONV_S2_ROWS: u32 = 2;

/// Where each pass's parameters are, apart, in the uniform buffer.
const PARAMS_STRIDE: u64 = 256;
/// The parameters' size, as `rife.wgsl`'s `Params`.
const PARAMS_BYTES: u64 = 80;

/// The weights, as f32s: about 21 MB.
pub(crate) fn weight_bytes() -> u64 {
    rife::shapes()
        .into_iter()
        .map(|(outputs, inputs, kernel, _)| packed_len(outputs, inputs, kernel) as u64 * 16)
        .sum()
}

/// Whether a device of `limits` runs the passes.
pub fn runs_on(limits: &wgpu::Limits) -> bool {
    limits.max_storage_buffers_per_shader_stage >= 6
        && limits.max_storage_textures_per_shader_stage >= 1
        && limits.max_dynamic_uniform_buffers_per_pipeline_layout >= 1
        && limits.max_compute_invocations_per_workgroup >= 64
        && limits.max_compute_workgroup_size_x >= 8
        && limits.max_compute_workgroup_size_y >= 8
        && u64::from(limits.max_storage_buffer_binding_size) >= weight_bytes()
}

/// How the passes are compiled: their workgroup memory isn't zeroed first
/// (`blend` sets its own), which Direct3D 12's compiler is slow over.
fn compilation() -> wgpu::PipelineCompilationOptions<'static> {
    wgpu::PipelineCompilationOptions {
        zero_initialize_workgroup_memory: false,
        ..Default::default()
    }
}

/// A layer's vectors as the shader reads them, its bias after.
fn packed_len(outputs: usize, inputs: usize, kernel: usize) -> usize {
    let groups_in = inputs.div_ceil(4);
    if kernel == 4 {
        groups_in * 16 * 6 * 4 + 6
    } else {
        outputs / 8 * groups_in * 9 * 8 + outputs / 4
    }
}

/// `layer` as the shader reads it: a 3 by 3 convolution by group of 8
/// outputs, group of 4 inputs and tap, two matrices whose columns are the
/// inputs; the transposed convolution by group of 4 inputs and tap of 16,
/// six; then its bias. Inputs past the layer's (the first block's eighth)
/// weigh nothing.
pub fn pack(layer: &Layer) -> Vec<f32> {
    let groups_in = layer.inputs.div_ceil(4);
    let length = packed_len(layer.outputs, layer.inputs, layer.kernel) * 4;
    let mut out = Vec::with_capacity(length);
    let weight = |output: usize, input: usize, y: usize, x: usize| {
        if input < layer.inputs {
            layer.weight(output, input, y, x)
        } else {
            0.0
        }
    };
    if layer.transposed() {
        for group in 0..groups_in {
            for tap in 0..16 {
                for outputs in 0..6 {
                    for column in 0..4 {
                        for row in 0..4 {
                            out.push(weight(
                                outputs * 4 + row,
                                group * 4 + column,
                                tap / 4,
                                tap % 4,
                            ));
                        }
                    }
                }
            }
        }
    } else {
        for eight in 0..layer.outputs / 8 {
            for group in 0..groups_in {
                for tap in 0..9 {
                    for half in 0..2 {
                        for column in 0..4 {
                            for row in 0..4 {
                                out.push(weight(
                                    eight * 8 + half * 4 + row,
                                    group * 4 + column,
                                    tap / 3,
                                    tap % 3,
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    out.extend_from_slice(&layer.bias);
    // The bias's last vector filled out.
    out.resize(length, 0.0);
    out
}

/// The passes' pipelines: small, and slow to compile, so they stay once
/// made.
#[derive(Clone)]
struct Pipelines {
    layout: wgpu::BindGroupLayout,
    conv_s1: wgpu::ComputePipeline,
    conv_s2: wgpu::ComputePipeline,
    deconv: wgpu::ComputePipeline,
    prep: wgpu::ComputePipeline,
    blend: wgpu::ComputePipeline,
    choose: wgpu::ComputePipeline,
}

/// The passes' pipelines and the weights on the GPU.
pub struct Passes {
    pipelines: Pipelines,
    weights: wgpu::Buffer,
    /// Each layer's weights' and bias's first vector in `weights`.
    offsets: Vec<(u32, u32)>,
}

impl Passes {
    /// None on a device that can't run them, or where the GPU reports an
    /// error making them, which the log tells. Built on a thread of their
    /// own, as AI Upscale's are.
    #[cfg(test)]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        Self::with(device, queue, None)
    }

    /// As [`Self::new`], with the `pipelines` kept while the weights were let
    /// go of, if any were.
    fn with(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: Option<Pipelines>,
    ) -> Option<Self> {
        if !runs_on(&device.limits()) {
            tracing::warn!("AI Smoothness: the GPU can't run its passes");
            return None;
        }
        let started = Instant::now();
        let (passes, error) = crate::upscale::gpu::caught(device, || {
            let pipelines = pipelines.unwrap_or_else(|| Pipelines::new(device));
            Self::make(device, queue, pipelines)
        });
        if let Some(error) = error {
            tracing::warn!(%error, "AI Smoothness: the GPU couldn't build its passes");
            return None;
        }
        tracing::info!(took = ?started.elapsed(), "AI Smoothness: its passes are built");
        Some(passes)
    }

    fn make(device: &wgpu::Device, queue: &wgpu::Queue, pipelines: Pipelines) -> Self {
        let weights = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ai smoothness weights"),
            size: weight_bytes(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // A layer at a time, so the whole network is never held here too.
        let mut offsets = Vec::new();
        let mut start = 0;
        for layer in rife::layers() {
            let floats = pack(&layer);
            let bytes: Vec<u8> = floats
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect();
            queue.write_buffer(&weights, start as u64 * 16, &bytes);
            let end = start + floats.len() / 4;
            offsets.push((start as u32, (end - layer.outputs.div_ceil(4)) as u32));
            start = end;
        }
        Self {
            pipelines,
            weights,
            offsets,
        }
    }

    /// How long one picture at `size` takes the GPU, by [`marginal`],
    /// between two blank frames.
    pub fn cost(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: (u32, u32),
        scale: u32,
    ) -> Duration {
        self.cost_upto(device, queue, size, scale, usize::MAX)
    }

    /// As [`Self::cost`], the first `upto` dispatches only.
    pub(crate) fn cost_upto(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: (u32, u32),
        scale: u32,
        upto: usize,
    ) -> Duration {
        let frame =
            || frame_texture(device, size).create_view(&wgpu::TextureViewDescriptor::default());
        let (first, second) = (frame(), frame());
        let mut network = Network::new(device, self, size, scale);
        network.upto = upto;
        network.bind(device, self, (&first, &second));
        marginal(device, queue, |encoder| {
            network.record(queue, self, encoder, 0.5);
        })
    }
}

impl Pipelines {
    fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ai smoothness"),
            source: wgpu::ShaderSource::Wgsl(rife::SHADER.into()),
        });
        let compute = wgpu::ShaderStages::COMPUTE;
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: compute,
            ty,
            count: None,
        };
        let storage = |read_only| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ai smoothness layout"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(PARAMS_BYTES),
                    },
                ),
                entry(1, storage(true)),
                entry(2, storage(true)),
                entry(3, storage(false)),
                entry(4, texture),
                entry(5, texture),
                entry(6, storage(false)),
                entry(7, storage(false)),
                entry(
                    8,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
                entry(9, storage(false)),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ai smoothness pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: compilation(),
                cache: None,
            })
        };
        Self {
            conv_s1: pipeline("conv_s1"),
            conv_s2: pipeline("conv_s2"),
            deconv: pipeline("deconv"),
            prep: pipeline("prep"),
            blend: pipeline("blend"),
            choose: pipeline("choose"),
            layout,
        }
    }
}

/// How many runs [`marginal`] submits together.
const BATCH: u32 = 5;

/// What one run of `record` costs the GPU: the time for [`BATCH`] runs
/// in one submission less that for one, over the runs between, each the
/// least of four (what else the GPU did only adds), after one to warm up. Timed in the window, waiting for a
/// submission also waits for the window's own work queued before it (a
/// frame of its own, the screen's next frame): measured whole, a 3.5 ms
/// picture came out at 19 to 20 ms in the window at 160 Hz and AI
/// Smoothness was turned off for that size. What's common to both cancels
/// out. Duration::MAX when one isn't done within a second.
pub(crate) fn marginal(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut record: impl FnMut(&mut wgpu::CommandEncoder),
) -> Duration {
    let mut run = |times: u32| {
        let started = Instant::now();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("timing"),
        });
        for _ in 0..times {
            record(&mut encoder);
        }
        let index = queue.submit([encoder.finish()]);
        match device.poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(1)),
        }) {
            Ok(_) => Some(started.elapsed()),
            Err(_) => None,
        }
    };
    if run(1).is_none() {
        return Duration::MAX;
    }
    let (mut one, mut many) = (Duration::MAX, Duration::MAX);
    for _ in 0..4 {
        let (Some(single), Some(batch)) = (run(1), run(BATCH)) else {
            return Duration::MAX;
        };
        one = one.min(single);
        many = many.min(batch);
    }
    many.saturating_sub(one) / (BATCH - 1)
}

/// A texture for a frame of `size`, to upload into and the passes to read.
pub fn frame_texture(device: &wgpu::Device, size: (u32, u32)) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ai smoothness frame"),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    })
}

/// Makes a frame over at another size, bilinear.
pub const RESIZE: &str = "
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;
@group(0) @binding(2) var resized: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn resize(@builtin(global_invocation_id) at: vec3<u32>) {
    let size = textureDimensions(resized);
    if at.x >= size.x || at.y >= size.y {
        return;
    }
    let uv = (vec2<f32>(at.xy) + 0.5) / vec2<f32>(size);
    textureStore(resized, vec2<i32>(at.xy), textureSampleLevel(source, bilinear, uv, 0.0));
}
";

/// The pass that makes a source's frames over at a new size of the same
/// shape ([`super::same_shape`]), made the first time a sender changes its
/// size.
struct Resizer {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
    sampler: wgpu::Sampler,
}

impl Resizer {
    fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ai smoothness resize"),
            source: wgpu::ShaderSource::Wgsl(RESIZE.into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ai smoothness resize layout"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    2,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ai smoothness resize pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ai smoothness resize"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("resize"),
            compilation_options: compilation(),
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ai smoothness resize"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            layout,
            pipeline,
            sampler,
        }
    }

    /// Makes each of `frames` over at `size`, in a texture of its own.
    fn resize(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frames: &mut VecDeque<(Id, wgpu::Texture, wgpu::TextureView)>,
        size: (u32, u32),
    ) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ai smoothness resize"),
        });
        for (_, texture, view) in frames.iter_mut() {
            let resized = frame_texture(device, size);
            let to = resized.create_view(&wgpu::TextureViewDescriptor::default());
            let bound = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ai smoothness resize"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&to),
                    },
                ],
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("ai smoothness resize"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bound, &[]);
                pass.dispatch_workgroups(size.0.div_ceil(8), size.1.div_ceil(8), 1);
            }
            *texture = resized;
            *view = to;
        }
        queue.submit([encoder.finish()]);
    }
}

/// Which pass a dispatch runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    ConvS1,
    ConvS2,
    Deconv,
    Prep,
    Blend,
    Choose,
}

/// One dispatch: its pass, its parameters' place, whether it reads the
/// first activation buffer and writes the second (else the other way),
/// and its workgroups.
#[derive(Clone, Copy, Debug)]
struct Dispatch {
    pass: Pass,
    params: u32,
    a_to_b: bool,
    groups: (u32, u32, u32),
}

/// One pass's parameters, as `rife.wgsl`'s `Params`.
#[derive(Clone, Copy, Default)]
struct Params {
    in_size: (u32, u32),
    out_size: (u32, u32),
    in_groups: u32,
    out_groups: u32,
    weights: u32,
    bias: u32,
    down: f32,
    first: bool,
    residual: bool,
    block: u32,
}

/// The network over frames of one size: its buffers, its passes'
/// parameters, and the picture it makes.
pub struct Network {
    /// How much smaller than the model has it its blocks work.
    pub scale: u32,
    /// Every pass's parameters, as written, and the time they were written
    /// for.
    params_bytes: Vec<u8>,
    params: wgpu::Buffer,
    written: Option<f32>,
    dispatches: Vec<Dispatch>,
    a: wgpu::Buffer,
    b: wgpu::Buffer,
    bout_flow: wgpu::Buffer,
    bout_mask: wgpu::Buffer,
    stats: wgpu::Buffer,
    /// The picture, the frames' size.
    pub picture: wgpu::Texture,
    picture_view: wgpu::TextureView,
    /// Reading `a` and writing `b`, and the other way, over the frames
    /// bound last.
    bound: Option<[wgpu::BindGroup; 2]>,
    /// How many of the dispatches run: all but while one's timed alone.
    upto: usize,
}

/// A dispatch as planned: its pass, its parameters, whether it reads the
/// first activation buffer, and its workgroups.
type Planned = (Pass, Params, bool, (u32, u32, u32));

/// The sizes of the network's buffers over frames of `size` at `scale`,
/// in vec4s: the two activation buffers, the padded frame, and the blocks'
/// outputs together; and the dispatches.
fn plan(
    size: (u32, u32),
    scale: u32,
    offsets: &[(u32, u32)],
) -> ((u64, u64, u64, u64), Vec<Planned>) {
    let padded = rife::padded(size, scale);
    let (mut a, mut b, mut out) = (0_u64, 0_u64, 0_u64);
    let mut dispatches = Vec::new();
    let area = |(w, h): (u32, u32)| u64::from(w) * u64::from(h);
    let over = |n: u32, by: u32| n.div_ceil(by);
    for block in 0..4 {
        let down = rife::SCALES[block] * scale;
        let small = (padded.0 / down, padded.1 / down);
        let width = rife::WIDTHS[block] as u32;
        let inputs = rife::INPUTS[block].div_ceil(4) as u32;
        let layer = |index: usize| offsets[block * rife::BLOCK_LAYERS + index];
        b = b.max(area(small) * u64::from(inputs.max(3)));
        dispatches.push((
            Pass::Prep,
            Params {
                out_size: small,
                down: down as f32,
                first: block == 0,
                block: block as u32,
                ..Params::default()
            },
            true,
            (over(small.0, 8), over(small.1, 8), 1),
        ));
        let half = (small.0 / 2, small.1 / 2);
        let quarter = (small.0 / 4, small.1 / 4);
        a = a
            .max(area(half) * u64::from(width / 8))
            .max(area(quarter) * u64::from(width / 4));
        b = b.max(area(quarter) * u64::from(width / 4));
        let conv =
            |from, to, groups_in, groups_out, (weights, bias): (u32, u32), residual| Params {
                in_size: from,
                out_size: to,
                in_groups: groups_in,
                out_groups: groups_out,
                weights,
                bias,
                residual,
                ..Params::default()
            };
        let groups = |to: (u32, u32), groups_out: u32, rows: u32| {
            (over(to.0, 8), over(to.1, 8 * rows), groups_out / 2)
        };
        dispatches.push((
            Pass::ConvS2,
            conv(small, half, inputs, width / 8, layer(0), false),
            false,
            groups(half, width / 8, CONV_S2_ROWS),
        ));
        dispatches.push((
            Pass::ConvS2,
            conv(half, quarter, width / 8, width / 4, layer(1), false),
            true,
            groups(quarter, width / 4, CONV_S2_ROWS),
        ));
        for index in 0..8 {
            dispatches.push((
                Pass::ConvS1,
                conv(
                    quarter,
                    quarter,
                    width / 4,
                    width / 4,
                    layer(2 + index),
                    true,
                ),
                index % 2 == 1,
                groups(quarter, width / 4, CONV_S1_ROWS),
            ));
        }
        let (weights, bias) = layer(10);
        dispatches.push((
            Pass::Deconv,
            Params {
                in_size: quarter,
                in_groups: width / 4,
                weights,
                bias,
                block: block as u32,
                ..Params::default()
            },
            false,
            (over(quarter.0 * 2, 8), over(quarter.1 * 2, 8), 1),
        ));
        out += area(small);
    }
    for pass in [Pass::Blend, Pass::Choose] {
        dispatches.push((
            pass,
            Params::default(),
            true,
            (over(size.0, 8), over(size.1, 8), 1),
        ));
    }
    ((a, b, area(padded), out), dispatches)
}

/// What the network takes of the GPU's memory over frames of `size` at
/// `scale`, its weights, its picture and three frames included.
pub fn bytes_for(size: (u32, u32), scale: u32) -> u64 {
    let offsets = vec![(0, 0); 44];
    let ((a, b, padded, out), _) = plan(size, scale, &offsets);
    let frame = u64::from(size.0) * u64::from(size.1) * 4;
    let _ = padded;
    (a + b) * 16 + out * 20 + 4 * frame + weight_bytes()
}

impl Network {
    pub fn new(device: &wgpu::Device, passes: &Passes, size: (u32, u32), scale: u32) -> Self {
        let padded = rife::padded(size, scale);
        let ((a, b, _, out), planned) = plan(size, scale, &passes.offsets);
        let buffer = |label, vectors: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (vectors * 16).max(16),
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
        };
        let mut params_bytes = vec![0_u8; planned.len() * PARAMS_STRIDE as usize];
        let mut dispatches = Vec::new();
        for (index, (pass, params, a_to_b, groups)) in planned.into_iter().enumerate() {
            let words: [u32; 20] = [
                params.in_size.0,
                params.in_size.1,
                params.out_size.0,
                params.out_size.1,
                params.in_groups,
                params.out_groups,
                params.weights,
                params.bias,
                size.0,
                size.1,
                padded.0,
                padded.1,
                params.down.to_bits(),
                0.5_f32.to_bits(),
                u32::from(params.first),
                u32::from(params.residual),
                MOST_ERROR.to_bits(),
                (MOST_FLOW * size.0 as f32).to_bits(),
                params.block,
                scale,
            ];
            let at = index * PARAMS_STRIDE as usize;
            for (word, value) in words.iter().enumerate() {
                params_bytes[at + word * 4..at + word * 4 + 4]
                    .copy_from_slice(&value.to_le_bytes());
            }
            dispatches.push(Dispatch {
                pass,
                params: index as u32,
                a_to_b,
                groups,
            });
        }
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ai smoothness params"),
            size: params_bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let picture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ai smoothness picture"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Self {
            scale,
            params_bytes,
            params,
            written: None,
            dispatches,
            a: buffer("ai smoothness a", a),
            b: buffer("ai smoothness b", b),
            bout_flow: buffer("ai smoothness block flow", out),
            bout_mask: buffer("ai smoothness block mask", out.div_ceil(4)),
            stats: buffer("ai smoothness stats", 1),
            picture_view: picture.create_view(&wgpu::TextureViewDescriptor::default()),
            picture,
            bound: None,
            upto: usize::MAX,
        }
    }

    /// Binds the two frames the next pictures are made between.
    pub fn bind(
        &mut self,
        device: &wgpu::Device,
        passes: &Passes,
        (first, second): (&wgpu::TextureView, &wgpu::TextureView),
    ) {
        let group = |read: &wgpu::Buffer, write: &wgpu::Buffer| {
            fn buffer(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
                wgpu::BindGroupEntry {
                    binding,
                    resource: buffer.as_entire_binding(),
                }
            }
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ai smoothness"),
                layout: &passes.pipelines.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.params,
                            offset: 0,
                            size: wgpu::BufferSize::new(PARAMS_BYTES),
                        }),
                    },
                    buffer(1, &passes.weights),
                    buffer(2, read),
                    buffer(3, write),
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(first),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(second),
                    },
                    buffer(6, &self.bout_flow),
                    buffer(7, &self.bout_mask),
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: wgpu::BindingResource::TextureView(&self.picture_view),
                    },
                    buffer(9, &self.stats),
                ],
            })
        };
        self.bound = Some([group(&self.a, &self.b), group(&self.b, &self.a)]);
    }

    /// The passes making the picture at `time` between the frames bound,
    /// into [`Self::picture`].
    pub fn record(
        &mut self,
        queue: &wgpu::Queue,
        passes: &Passes,
        encoder: &mut wgpu::CommandEncoder,
        time: f32,
    ) {
        let Some([a_to_b, b_to_a]) = &self.bound else {
            return;
        };
        if self.written != Some(time) {
            for at in (0..self.params_bytes.len()).step_by(PARAMS_STRIDE as usize) {
                self.params_bytes[at + 52..at + 56].copy_from_slice(&time.to_le_bytes());
            }
            queue.write_buffer(&self.params, 0, &self.params_bytes);
            self.written = Some(time);
        }
        encoder.clear_buffer(&self.stats, 0, None);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("ai smoothness"),
            timestamp_writes: None,
        });
        for dispatch in self.dispatches.iter().take(self.upto) {
            pass.set_pipeline(match dispatch.pass {
                Pass::ConvS1 => &passes.pipelines.conv_s1,
                Pass::ConvS2 => &passes.pipelines.conv_s2,
                Pass::Deconv => &passes.pipelines.deconv,
                Pass::Prep => &passes.pipelines.prep,
                Pass::Blend => &passes.pipelines.blend,
                Pass::Choose => &passes.pipelines.choose,
            });
            pass.set_bind_group(
                0,
                if dispatch.a_to_b { a_to_b } else { b_to_a },
                &[dispatch.params * PARAMS_STRIDE as u32],
            );
            pass.dispatch_workgroups(dispatch.groups.0, dispatch.groups.1, dispatch.groups.2);
        }
    }

    /// Tests: the last picture's measures, waited for: how far apart the
    /// warped frames were on average (0 to 1), how far the flow moved a
    /// pixel on average, and whether the real frame was shown instead.
    #[cfg(test)]
    pub fn measures(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> (f32, f32, bool) {
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(&self.stats, 0, &read, 0, 16);
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the GPU finishes");
        let words: Vec<u32> = read
            .slice(..)
            .get_mapped_range()
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .collect();
        let count = words[2].max(1) as f32;
        (
            words[0] as f32 / 256.0 / count,
            words[1] as f32 / count,
            words[3] == 1,
        )
    }
}

// ---------------------------------------------------------------------------
// The window's smoothed sources

/// Set only where the GPU can't run the passes at all (too few of the
/// bindings they need), or no thread can be made to build them: no source
/// is smoothed. An error the GPU reports builds them again instead.
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// How long a size made at a coarser scale than its own, over the budget,
/// stays so before its own is timed again: the GPU may have been busy with
/// something else. Twice as long after each time it's still over.
const RETRY: Duration = Duration::from_secs(30);

/// After the GPU reports an error, how long before the passes are built
/// again, doubling with each error up to [`MOST_REBUILD`]; an error
/// [`CALM`] after the last wait ended counts as the first again.
const REBUILD: Duration = Duration::from_secs(2);
const MOST_REBUILD: Duration = Duration::from_secs(64);
const CALM: Duration = Duration::from_secs(600);

/// The errors counted with one more, after `errors` and `calm` since the
/// last wait ended (none before the first, or during it), and how long the
/// passes wait now.
fn after_error(errors: u32, calm: Option<Duration>) -> (u32, Duration) {
    let errors = if calm.is_some_and(|calm| calm > CALM) {
        0
    } else {
        errors
    };
    let wait = REBUILD.saturating_mul(1 << errors.min(6));
    (errors.saturating_add(1), wait.min(MOST_REBUILD))
}

/// Whether smoothed sources are paced and their pictures made: wherever
/// the GPU runs the passes. No size, cost or error turns it off; until a
/// picture can be made the nearer frame shows in its place, at the same 60
/// a second.
pub fn smooths() -> bool {
    !UNAVAILABLE.load(Ordering::Relaxed)
}

/// What each smoothed source may spend on a picture with `sources` smoothed
/// together, on this screen: [`budget_on`].
pub fn budget(sources: usize) -> Duration {
    budget_on(sources, super::screen_rate())
}

/// How much of one of the screen's frames a picture may take: the window
/// draws its own frame on the same GPU queue, after it.
const FRAME_SHARE: f64 = 0.5;

/// What each smoothed source may spend on a picture with `sources` smoothed
/// together on a screen of `rate` frames a second: [`BUDGET`], or less
/// where 60 of each source's would take more than [`SHARE`] of each second,
/// or more than [`FRAME_SHARE`] of a screen's frame. A picture of 5.8 ms on
/// a 160 Hz screen (6.25 ms a frame) left the window's own frame, drawn
/// after it, too little: that frame missed the screen's and the video
/// jerked, in full screen most, where cameras come largest.
pub fn budget_on(sources: usize, rate: u32) -> Duration {
    let share =
        Duration::from_secs_f64(SHARE / f64::from(super::MOST_RATE) / sources.max(1) as f64);
    let frame = Duration::from_secs_f64(FRAME_SHARE / f64::from(rate.max(1)));
    BUDGET.min(share).min(frame)
}

/// The scale the network works at over frames of `size`: its own
/// ([`rife::scale_for`]), or twice, four times... as coarse, the first whose
/// picture `fits` the GPU's memory and costs within `budget`, by `cost`;
/// [`rife::MOST_SCALE`] if none does. Never none: over the budget the flow is
/// found coarser, and pictures go on being made.
pub fn choose_scale(
    size: (u32, u32),
    budget: Duration,
    mut fits: impl FnMut(u32) -> bool,
    mut cost: impl FnMut(u32) -> Duration,
) -> u32 {
    let mut scale = rife::scale_for(size);
    while scale < rife::MOST_SCALE {
        if fits(scale) && cost(scale) <= budget {
            return scale;
        }
        scale *= 2;
    }
    rife::MOST_SCALE
}

/// The most frames each source keeps on the GPU: those its pacer holds
/// (the two a picture is made between, and those come before their
/// time), and one more. A source keeps as many as its delay spans
/// ([`Source::spare`]).
const KEPT_FRAMES: usize = super::HELD + 1;

/// How long a source's frames stay once it's no longer drawn.
const KEPT: Duration = Duration::from_secs(2);

/// The passes, built on a thread of their own the first time a source is
/// smoothed: Direct3D 12's compiler takes a while over them, and the
/// window mustn't wait. Until they're built, the nearer frame shows in
/// each picture's place. After an error the GPU reports, built again.
enum Build {
    Unasked,
    Building(Mutex<mpsc::Receiver<Option<Passes>>>),
    Ready(Arc<Passes>),
    /// Built, their weights let go of ([`Idle`]): made again on the thread,
    /// with these pipelines, as a source is next smoothed.
    Resting(Pipelines),
    /// Built again once it's time.
    Waiting(Instant),
    Unavailable,
}

/// How long after the last smoothed source went the weights go too: about
/// 21 MB of the card's, and on NVIDIA's driver as much of the process's.
const RESTS: Duration = Duration::from_secs(60);

/// Since when nothing is smoothed.
#[derive(Default)]
struct Idle(Option<Instant>);

impl Idle {
    /// Whether nothing was for [`RESTS`], looked at at `now`.
    fn rests(&mut self, busy: bool, now: Instant) -> bool {
        if busy {
            self.0 = None;
            return false;
        }
        let since = *self.0.get_or_insert(now);
        now.saturating_duration_since(since) >= RESTS
    }
}

/// A smoothed source on the GPU: its newest frames, and the network over
/// their size.
struct Source {
    size: (u32, u32),
    frames: VecDeque<(Id, wgpu::Texture, wgpu::TextureView)>,
    network: Option<Network>,
    /// The frames the network has bound.
    bound: Option<(Id, Id)>,
    used: Instant,
    /// The fewest frames already shown past that it held at once since the
    /// time beside: none is asked for again (the video never goes back), so
    /// these weren't needed at all.
    spare: (usize, Instant),
}

impl Source {
    /// How many of its frames come before the oldest that `show` asks for:
    /// never shown again. None while what's asked for isn't held.
    fn passed(&self, show: Show) -> usize {
        let asked = match show {
            Show::Real(id) => [id, id],
            Show::Between { first, second, .. } => [first, second],
        };
        self.frames
            .iter()
            .position(|(id, ..)| asked.contains(id))
            .unwrap_or(0)
    }

    /// Lets go of the frames shown past that nothing took the place of for
    /// [`KEPT`]: a network whose frames come unevenly finds the textures it
    /// needs still there, and one that settled gives them back.
    fn settle(&mut self, show: Show, now: Instant) {
        let (fewest, since) = self.spare;
        let fewest = fewest.min(self.passed(show));
        self.spare = (fewest, since);
        if now.saturating_duration_since(since) >= KEPT {
            self.frames.drain(..fewest);
            self.spare = (usize::MAX, now);
        }
    }

    fn new(size: (u32, u32)) -> Self {
        Self {
            size,
            frames: VecDeque::new(),
            network: None,
            bound: None,
            used: Instant::now(),
            spare: (usize::MAX, Instant::now()),
        }
    }
}

/// The scale chosen for a size: for which budget, and when.
#[derive(Clone, Copy, Debug)]
struct Chosen {
    scale: u32,
    budget: Duration,
    at: Instant,
    /// How many times in a row it was timed over its budget at its own scale.
    tries: u32,
}

/// A size timed on a thread of its own, the window not waiting: the scale
/// chosen, and what each scale it timed cost.
struct Timing {
    size: (u32, u32),
    budget: Duration,
    done: Mutex<mpsc::Receiver<Timed>>,
}

/// A size timed: the scale chosen, and what each scale timed cost.
type Timed = (u32, Vec<(u32, Duration)>);

/// What a picture cost at each size and scale timed, and the scale chosen
/// for each size.
#[derive(Default)]
struct Scales {
    costs: HashMap<((u32, u32), u32), Duration>,
    chosen: HashMap<(u32, u32), Chosen>,
    /// The size being timed, one at a time.
    timing: Option<Timing>,
}

impl Scales {
    /// The scale for frames of `size` within `budget`, never waited for: the
    /// one chosen, else, while the size is timed on a thread of its own
    /// ([`Self::time`]), a guess ([`Self::guess`]). Chosen again where the budget is now
    /// less, or [`RETRY`] after a coarser scale than its own was chosen,
    /// twice as long after each time it's still over. The log says each
    /// choice.
    fn scale(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        passes: &Arc<Passes>,
        size: (u32, u32),
        budget: Duration,
    ) -> u32 {
        self.collect(false);
        let own = rife::scale_for(size);
        let mut retrying = false;
        if let Some(chosen) = self.chosen.get(&size).copied() {
            let again = RETRY.saturating_mul(1 << chosen.tries.min(5));
            let retry = chosen.scale > own && chosen.at.elapsed() >= again;
            if (chosen.budget <= budget && !retry) || self.timing.is_some() {
                return chosen.scale;
            }
            if retry {
                // Its finer scales timed again.
                self.costs
                    .retain(|(timed, scale), _| *timed != size || *scale >= chosen.scale);
            }
            retrying = retry;
        }
        if self.timing.is_none() {
            self.time(device, queue, passes, size, budget, retrying);
        }
        match self.chosen.get(&size) {
            Some(chosen) => chosen.scale,
            None => self.guess(size, budget),
        }
    }

    /// A scale for frames of ~~size~~ until they're timed: their own, unless a
    /// size no larger was timed over ~~budget~~ there, as it costs no less;
    /// then twice as coarse, which costs about a quarter as much.
    fn guess(&self, size: (u32, u32), budget: Duration) -> u32 {
        let own = rife::scale_for(size);
        let over = self.costs.iter().any(|((timed, scale), cost)| {
            *scale == own && *cost > budget && area(*timed, own) <= area(size, own)
        });
        if over {
            (own * 2).min(rife::MOST_SCALE)
        } else {
            own
        }
    }

    /// Times frames of `size` on a thread of its own, the scales it needs
    /// from its own down ([`choose_scale`]): timed in the window, waiting
    /// for the GPU held the window up a tenth of a second or more each time,
    /// at each new size and every 30 s while a size was over its budget, and
    /// the video jerked.
    fn time(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        passes: &Arc<Passes>,
        size: (u32, u32),
        budget: Duration,
        retry: bool,
    ) {
        let (send, done) = mpsc::channel();
        let (device, queue, passes) = (device.clone(), queue.clone(), passes.clone());
        let known: Vec<((u32, u32), u32, Duration)> = self
            .costs
            .iter()
            .map(|((timed, scale), cost)| (*timed, *scale, *cost))
            .collect();
        let spawned = std::thread::Builder::new()
            .name("ai smoothness timing".into())
            .spawn(move || {
                let limits = device.limits();
                let fits = |scale: u32| {
                    let largest = plan(size, scale, &passes.offsets).0;
                    bytes_for(size, scale) <= MOST_BYTES
                        && [largest.0, largest.1, largest.3].iter().all(|vectors| {
                            vectors * 16 <= u64::from(limits.max_storage_buffer_binding_size)
                        })
                };
                let mut tried = Vec::new();
                let cost = |scale: u32| {
                    if let Some(cost) = known_cost(&known, size, scale, budget, retry) {
                        return cost;
                    }
                    let cost = passes.cost(&device, &queue, size, scale);
                    tried.push((scale, cost));
                    cost
                };
                let scale = choose_scale(size, budget, fits, cost);
                if send.send((scale, tried)).is_err() {
                    tracing::debug!("AI Smoothness: a size timed after the window let go");
                }
            });
        match spawned {
            Ok(_) => {
                self.timing = Some(Timing {
                    size,
                    budget,
                    done: Mutex::new(done),
                });
            }
            Err(error) => {
                tracing::warn!(%error, "AI Smoothness: no thread to time a size on");
                let scale = self.guess(size, budget);
                self.chosen.insert(
                    size,
                    Chosen {
                        scale,
                        budget,
                        at: Instant::now(),
                        tries: 0,
                    },
                );
            }
        }
    }

    /// Takes in the size timed, once it's done (waited for if `wait`).
    fn collect(&mut self, wait: bool) {
        let Some(timing) = &self.timing else {
            return;
        };
        let size = timing.size;
        let own = rife::scale_for(size);
        let done = {
            let done = timing
                .done
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if wait {
                done.recv().map_err(|_| mpsc::TryRecvError::Disconnected)
            } else {
                done.try_recv()
            }
        };
        let (scale, tried) = match done {
            Ok(done) => done,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => ((own * 2).min(rife::MOST_SCALE), Vec::new()),
        };
        let budget = timing.budget;
        self.timing = None;
        for (at, cost) in tried {
            self.costs.insert((size, at), cost);
        }
        let cost = self.costs.get(&(size, scale)).copied();
        let mb = bytes_for(size, scale) >> 20;
        let tries = match self.chosen.get(&size) {
            Some(chosen) if scale > own => chosen.tries + 1,
            _ => 0,
        };
        if scale == own {
            tracing::info!(
                ?size,
                ?cost,
                mb,
                scale,
                "AI Smoothness: a picture's cost at this size"
            );
        } else {
            tracing::warn!(
                ?size,
                ?cost,
                mb,
                own,
                scale,
                ?budget,
                again_in_s = RETRY.saturating_mul(1 << tries.min(5)).as_secs(),
                "AI Smoothness: over its budget at this size's own scale; its flow found coarser, 60 a second all the same"
            );
        }
        self.chosen.insert(
            size,
            Chosen {
                scale,
                budget,
                at: Instant::now(),
                tries,
            },
        );
    }
}

/// What a picture of `size` at `scale` costs by what's `known` (each
/// size timed, its scale and cost), without timing it: timed already, or a
/// size no smaller was within the budget at this scale, so it costs no
/// more; or, unless this is a `retry`, a size no larger was over the
/// budget at this scale, so it costs no less. Timing it would work the GPU
/// beside the window's frames again at each of a camera's sizes (one
/// filming larger and smaller as its network allows comes at a new one
/// every few seconds), each a jerk. A retry times it all the same: the
/// cost over the budget may have been the GPU busy with something else,
/// and taking it again kept the size at a coarser scale until restart.
fn known_cost(
    known: &[((u32, u32), u32, Duration)],
    size: (u32, u32),
    scale: u32,
    budget: Duration,
    retry: bool,
) -> Option<Duration> {
    let kept = known
        .iter()
        .filter(|(timed, at, cost)| {
            *at == scale
                && (*timed == size || (*cost <= budget && area(*timed, scale) >= area(size, scale)))
        })
        .map(|(_, _, cost)| *cost)
        .min();
    if kept.is_some() || retry {
        return kept;
    }
    known
        .iter()
        .filter(|(timed, at, cost)| {
            *at == scale && *cost > budget && area(*timed, scale) <= area(size, scale)
        })
        .map(|(_, _, cost)| *cost)
        .max()
}

/// Which of a picture's two frames, each with whether it's held, shows in
/// its place: the nearer at `time` where both are, else the one held (the
/// second where neither is, which [`Smoother::put`] then doesn't find).
fn nearer_held((first, has_first): (Id, bool), (second, has_second): (Id, bool), time: f32) -> Id {
    match (has_first, has_second) {
        (true, true) if time < 0.5 => first,
        (true, false) => first,
        _ => second,
    }
}

/// The pixels the network works over at `scale` for frames of `size`.
fn area(size: (u32, u32), scale: u32) -> u64 {
    let (w, h) = rife::padded(size, scale);
    u64::from(w) * u64::from(h)
}

/// AI Smoothness on the GPU for the window: its passes, each smoothed
/// source's frames, and what a picture cost at each size and scale.
pub struct Smoother {
    build: Build,
    sources: HashMap<String, Source>,
    scales: Scales,
    idle: Idle,
    /// Made the first time a source's size changes.
    resizer: Option<Resizer>,
    /// The errors the GPU reported, for how long until it's built again.
    errors: u32,
    /// When the wait after the last one ended, or ends.
    waited: Option<Instant>,
    /// Tests: each picture's budget, whatever the sources.
    #[cfg(test)]
    pub budget: Option<Duration>,
}

impl Default for Smoother {
    fn default() -> Self {
        Self {
            build: Build::Unasked,
            sources: HashMap::new(),
            scales: Scales::default(),
            idle: Idle::default(),
            resizer: None,
            errors: 0,
            waited: None,
            #[cfg(test)]
            budget: None,
        }
    }
}

impl Smoother {
    /// Puts into `target` (a texture of `size`, as the frames) what `show`
    /// asks of the source `key`, whose newest frame is `newest`, its
    /// pixels `pixels` (uploaded once, [`Self::hold`]): a frame, or the
    /// picture between two. A picture whose frames aren't both on the GPU,
    /// or before the passes are built, is the nearer of them held. False
    /// when nothing was put: a frame asked for that isn't held. It used to
    /// put the newest frame then, up to the pacer's delay ahead, and the
    /// video jumped ahead and back; the caller keeps its last picture.
    #[allow(clippy::too_many_arguments, reason = "what a frame's drawn from")]
    pub fn put(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        size: (u32, u32),
        (newest, pixels): (Id, &[u8]),
        show: Show,
        target: &wgpu::Texture,
    ) -> bool {
        if !self.hold(device, queue, key, size, (newest, pixels), show) {
            return false;
        }
        let at = |source: &Source, id: Id| source.frames.iter().position(|(kept, ..)| *kept == id);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ai smoothness"),
        });
        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let copy = |encoder: &mut wgpu::CommandEncoder, from: &wgpu::Texture| {
            encoder.copy_texture_to_texture(from.as_image_copy(), target.as_image_copy(), extent);
        };
        let sources = self.sources.len();
        #[cfg(test)]
        let budget = self.budget.unwrap_or_else(|| budget(sources));
        #[cfg(not(test))]
        let budget = budget(sources);
        let real = match show {
            Show::Real(id) => Some(id),
            Show::Between {
                first,
                second,
                time,
            } => {
                let source = self.sources.get(key).expect("the source just kept");
                let pair = at(source, first).zip(at(source, second));
                match (pair, &self.build) {
                    (Some(_), Build::Ready(passes)) => {
                        let scale = self.scales.scale(device, queue, passes, size, budget);
                        let source = self.sources.get_mut(key).expect("the source just kept");
                        if source
                            .network
                            .as_ref()
                            .is_some_and(|network| network.scale != scale)
                        {
                            source.network = None;
                            source.bound = None;
                        }
                        let network = source
                            .network
                            .get_or_insert_with(|| Network::new(device, passes, size, scale));
                        if source.bound != Some((first, second)) {
                            let view = |id: Id| {
                                source
                                    .frames
                                    .iter()
                                    .find(|(kept, ..)| *kept == id)
                                    .map(|(_, _, view)| view)
                                    .expect("both frames kept")
                            };
                            network.bind(device, passes, (view(first), view(second)));
                            source.bound = Some((first, second));
                        }
                        network.record(queue, passes, &mut encoder, time);
                        copy(&mut encoder, &network.picture);
                        None
                    }
                    _ => Some(nearer_held(
                        (first, at(source, first).is_some()),
                        (second, at(source, second).is_some()),
                        time,
                    )),
                }
            }
        };
        let source = self.sources.get(key).expect("the source just kept");
        if let Some(id) = real {
            let Some(found) = at(source, id) else {
                return false;
            };
            copy(&mut encoder, &source.frames[found].1);
        }
        queue.submit([encoder.finish()]);
        true
    }

    /// Uploads the source `key`'s newest frame `newest`, its pixels
    /// `pixels`, unless it's held already, whatever is shown: those
    /// `show` asks for are kept. A frame that came while the picture shown
    /// stayed the same used to be uploaded never, and the picture between
    /// it and the one before showed the newest frame instead. False when
    /// the pixels aren't a frame of `size`.
    pub fn hold(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        size: (u32, u32),
        (newest, pixels): (Id, &[u8]),
        show: Show,
    ) -> bool {
        let length = size.0 as usize * size.1 as usize * 4;
        if pixels.len() < length || size.0 == 0 || size.1 == 0 {
            return false;
        }
        let source = self
            .sources
            .entry(key.to_owned())
            .or_insert_with(|| Source::new(size));
        if source.size != size {
            if super::same_shape(source.size, size) && !source.frames.is_empty() {
                // The same shape: the frames kept made over at the new size,
                // so the pictures between go on across the change.
                let resizer = self.resizer.get_or_insert_with(|| Resizer::new(device));
                let source = self.sources.get_mut(key).expect("the source just kept");
                resizer.resize(device, queue, &mut source.frames, size);
                source.size = size;
                source.network = None;
                source.bound = None;
            } else {
                *source = Source::new(size);
            }
        }
        let source = self.sources.get_mut(key).expect("the source just kept");
        source.used = Instant::now();
        if !source.frames.iter().any(|(id, ..)| *id == newest) {
            // It takes the place of the oldest, once that's shown past, or
            // when there are as many as there can be, unless it's shown now.
            let (texture, view) = if source.passed(show) > 0 || source.frames.len() >= KEPT_FRAMES {
                let keep = match show {
                    Show::Real(id) => [id, id],
                    Show::Between { first, second, .. } => [first, second],
                };
                let at = source
                    .frames
                    .iter()
                    .position(|(id, ..)| !keep.contains(id))
                    .unwrap_or(0);
                let (_, texture, view) = source.frames.remove(at).expect("a frame kept");
                if source
                    .bound
                    .is_some_and(|(a, b)| !keep.contains(&a) || !keep.contains(&b))
                {
                    source.bound = None;
                }
                (texture, view)
            } else {
                let texture = frame_texture(device, size);
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                (texture, view)
            };
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &pixels[..length],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.0 * 4),
                    rows_per_image: Some(size.1),
                },
                wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
            );
            source.frames.push_back((newest, texture, view));
        }
        source.settle(show, Instant::now());
        true
    }

    /// Asks for the passes, the first time or once it's time to build
    /// them again; takes them once built. Whether smoothing goes on.
    pub fn ask(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        match self.build {
            Build::Unasked => self.build = build(device, queue, None),
            Build::Resting(ref pipelines) => {
                let pipelines = pipelines.clone();
                self.build = build(device, queue, Some(pipelines));
            }
            Build::Waiting(until) if Instant::now() >= until => {
                tracing::info!("AI Smoothness: its passes built again");
                self.build = build(device, queue, None);
            }
            _ => {}
        }
        if let Build::Building(built) = &self.build {
            let built = built
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .try_recv();
            match built {
                Ok(Some(passes)) => self.build = Build::Ready(Arc::new(passes)),
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.fail(None),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        !matches!(self.build, Build::Unavailable)
    }

    /// Waits for the passes to be built: whether they were.
    #[cfg(test)]
    pub fn wait(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if let Build::Waiting(_) = self.build {
            self.build = Build::Unasked;
        }
        self.ask(device, queue);
        if let Build::Building(built) = &self.build {
            let built = built
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .recv();
            self.build = built
                .ok()
                .flatten()
                .map_or(Build::Unavailable, |passes| Build::Ready(Arc::new(passes)));
        }
        matches!(self.build, Build::Ready(_))
    }

    /// The GPU reported an error smoothing, or couldn't build the passes:
    /// they're let go with every source's frames and built again shortly,
    /// later after each error, the nearer frame showing in each picture's
    /// place meanwhile. The log says so.
    pub fn fail(&mut self, error: Option<&wgpu::Error>) {
        let now = Instant::now();
        let calm = self
            .waited
            .and_then(|waited| now.checked_duration_since(waited));
        let (errors, wait) = after_error(self.errors, calm);
        self.errors = errors;
        self.waited = Some(now + wait);
        match error {
            Some(error) => tracing::warn!(
                %error,
                again_in_s = wait.as_secs(),
                "AI Smoothness: the GPU reported an error; built again shortly, frames shown meanwhile"
            ),
            None => tracing::warn!(
                again_in_s = wait.as_secs(),
                "AI Smoothness: its passes weren't built; built again shortly, frames shown meanwhile"
            ),
        }
        self.build = Build::Waiting(now + wait);
        self.sources.clear();
        self.scales = Scales::default();
    }

    /// Whether the passes are built, to make pictures with.
    #[cfg(test)]
    pub fn ready(&self) -> bool {
        matches!(self.build, Build::Ready(_))
    }

    /// How many frames of the source `key` are on the GPU.
    #[cfg(test)]
    pub fn frames(&self, key: &str) -> usize {
        self.sources
            .get(key)
            .map_or(0, |source| source.frames.len())
    }

    /// Lets go of the source `key`'s frames, no longer smoothed.
    pub fn forget(&mut self, key: &str) {
        self.sources.remove(key);
    }

    /// Lets go of the frames of sources no longer drawn, and of the weights
    /// a minute after the last.
    pub fn trim(&mut self) {
        self.trim_at(Instant::now());
    }

    /// As [`Self::trim`], at `now`, with no frame drawn: whether it still
    /// holds what goes later.
    pub fn rest(&mut self, now: Instant) -> bool {
        self.trim_at(now);
        !self.sources.is_empty() || matches!(self.build, Build::Ready(_))
    }

    fn trim_at(&mut self, now: Instant) {
        self.sources
            .retain(|_, source| now.saturating_duration_since(source.used) < KEPT);
        let busy = !self.sources.is_empty();
        if self.idle.rests(busy, now)
            && let Build::Ready(passes) = &self.build
        {
            self.build = Build::Resting(passes.pipelines.clone());
        }
    }

    /// What a picture was timed at over frames of `size`, at the scale
    /// chosen for it.
    #[cfg(test)]
    pub fn cost(&self, size: (u32, u32)) -> Option<Duration> {
        let scale = self.scale(size)?;
        self.scales.costs.get(&(size, scale)).copied()
    }

    /// Waits for the size being timed, and takes it in.
    #[cfg(test)]
    pub fn settle(&mut self) {
        self.scales.collect(true);
    }

    /// The scale chosen for frames of `size`.
    #[cfg(test)]
    pub fn scale(&self, size: (u32, u32)) -> Option<u32> {
        self.scales.chosen.get(&size).map(|chosen| chosen.scale)
    }
}

fn build(device: &wgpu::Device, queue: &wgpu::Queue, pipelines: Option<Pipelines>) -> Build {
    if !runs_on(&device.limits()) {
        tracing::warn!("AI Smoothness: the GPU can't run its passes");
        UNAVAILABLE.store(true, Ordering::Relaxed);
        return Build::Unavailable;
    }
    let (send, built) = mpsc::channel();
    let (device, queue) = (device.clone(), queue.clone());
    let spawned = std::thread::Builder::new()
        .name("ai smoothness passes".into())
        .spawn(move || {
            if send.send(Passes::with(&device, &queue, pipelines)).is_err() {
                tracing::debug!("AI Smoothness: its passes built after the window let go");
            }
        });
    match spawned {
        Ok(_) => Build::Building(Mutex::new(built)),
        Err(error) => {
            tracing::warn!(%error, "AI Smoothness: no thread to build its passes on");
            UNAVAILABLE.store(true, Ordering::Relaxed);
            Build::Unavailable
        }
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    /// Each error waits twice as long as the last, up to the most; one long
    /// after the last wait begins again at the shortest.
    #[test]
    fn errors_long_apart_dont_add_up() {
        let mut errors = 0;
        for wait in [2, 4, 8, 16, 32, 64, 64, 64] {
            let next = after_error(errors, Some(Duration::from_secs(5)));
            assert_eq!(next.1, Duration::from_secs(wait));
            errors = next.0;
        }
        assert_eq!(after_error(errors, None).1, MOST_REBUILD);
        assert_eq!(
            after_error(errors, Some(CALM + Duration::from_secs(1))),
            (1, REBUILD)
        );
        assert_eq!(after_error(u32::MAX, None), (u32::MAX, MOST_REBUILD));
    }

    /// A retry times a size again though a smaller one was over the budget
    /// at that scale; a first timing takes that cost rather than time it.
    #[test]
    fn a_retry_times_a_size_again_though_a_smaller_one_was_over() {
        let budget = Duration::from_millis(4);
        let scale = rife::scale_for((1280, 720));
        let known = [((640, 360), scale, Duration::from_millis(9))];
        assert_eq!(
            known_cost(&known, (1280, 720), scale, budget, false),
            Some(Duration::from_millis(9))
        );
        assert_eq!(known_cost(&known, (1280, 720), scale, budget, true), None);
        // Its own cost, kept at the coarser scale chosen, is taken all the same.
        let known = [((1280, 720), scale * 2, Duration::from_millis(2))];
        assert_eq!(
            known_cost(&known, (1280, 720), scale * 2, budget, true),
            Some(Duration::from_millis(2))
        );
    }

    /// The weights stay through a pause between two streams, and go a minute
    /// after the last.
    #[test]
    fn the_weights_go_a_minute_after_the_last_source() {
        let start = Instant::now();
        let mut idle = Idle::default();
        assert!(!idle.rests(false, start));
        assert!(!idle.rests(false, start + RESTS / 2));
        // One comes: the minute counts anew from its end.
        assert!(!idle.rests(true, start + RESTS));
        assert!(!idle.rests(false, start + RESTS * 2));
        assert!(!idle.rests(false, start + RESTS * 5 / 2));
        assert!(idle.rests(false, start + RESTS * 3));
    }

    /// A picture whose frames aren't both held shows the one held, not the
    /// newest frame come.
    #[test]
    fn a_picture_missing_a_frame_shows_the_one_held() {
        let id = || iced::advanced::image::Handle::from_rgba(1, 1, vec![0; 4]).id();
        let (a, b) = (id(), id());
        assert_eq!(nearer_held((a, true), (b, true), 0.2), a);
        assert_eq!(nearer_held((a, true), (b, true), 0.7), b);
        assert_eq!(nearer_held((a, true), (b, false), 0.9), a);
        assert_eq!(nearer_held((a, false), (b, true), 0.1), b);
    }
}
