//! AI Upscale: a camera's or stream's frames doubled by a small neural
//! network on the GPU, ArtCNN C4F16 (`cnn.wgsl`, MIT licence, credited in
//! THIRD_PARTY.md), before FSR's EASU takes them to the size drawn and
//! RCAS sharpens them as Upscale does. Only the luma goes through the
//! network; the colour is the frame's, grown bilinearly. Its weights,
//! about 12 thousand, come with the app (`artcnn_c4f16.bin`, written by
//! `scripts/artcnn-weights` from ArtCNN's ONNX model).
//!
//! It runs only on the GPU, and only while a frame of its size costs the GPU
//! at most [`BUDGET`]: the first frame of each size is timed, and one over
//! it is drawn through FSR alone ([`Passes::cost`]).

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

use iced::wgpu;

/// The network's passes, in WGSL.
pub const SHADER: &str = include_str!("cnn.wgsl");

/// ArtCNN C4F16's convolutions' weights and biases, as little-endian f32s.
const WEIGHTS: &[u8] = include_bytes!("artcnn_c4f16.bin");

/// Its seven 3 by 3 convolutions' outputs and inputs, in order.
const SHAPES: [(usize, usize); 7] = [
    (16, 1),
    (16, 16),
    (16, 16),
    (16, 16),
    (16, 16),
    (16, 16),
    (4, 16),
];

/// How long the network may take over a frame, on the GPU, before FSR
/// draws that size instead.
pub const BUDGET: Duration = Duration::from_millis(4);

/// One of the network's convolutions.
pub struct Conv {
    pub outputs: usize,
    pub inputs: usize,
    /// By output, input, row and column.
    kernel: Vec<f32>,
    pub bias: Vec<f32>,
}

impl Conv {
    /// The weight from `input` to `output` at row `y` and column `x` of
    /// its 3 by 3.
    pub fn weight(&self, output: usize, input: usize, y: usize, x: usize) -> f32 {
        self.kernel[((output * self.inputs + input) * 3 + y) * 3 + x]
    }
}

/// The network's convolutions, read once.
pub fn model() -> &'static [Conv] {
    static MODEL: OnceLock<Vec<Conv>> = OnceLock::new();
    MODEL.get_or_init(|| {
        let mut values = WEIGHTS
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
        SHAPES
            .iter()
            .map(|&(outputs, inputs)| Conv {
                outputs,
                inputs,
                kernel: values.by_ref().take(outputs * inputs * 9).collect(),
                bias: values.by_ref().take(outputs).collect(),
            })
            .collect()
    })
}

/// The size of one convolution as the shader's `Layer`: 144 matrices and
/// 4 vectors.
const LAYER_BYTES: u64 = 145 * 64;

/// `conv` as the shader's `Layer`: for each tap, group of 4 outputs and
/// group of 4 inputs, a column-major matrix whose columns are the inputs.
pub fn layer_bytes(conv: &Conv) -> Vec<u8> {
    let (groups_in, groups_out) = (conv.inputs.div_ceil(4), conv.outputs.div_ceil(4));
    let mut floats = vec![0.0_f32; 145 * 16];
    for tap in 0..9 {
        for out_group in 0..groups_out {
            for in_group in 0..groups_in {
                let matrix = (tap * groups_out + out_group) * groups_in + in_group;
                for column in 0..4 {
                    for row in 0..4 {
                        let (output, input) = (out_group * 4 + row, in_group * 4 + column);
                        if output < conv.outputs && input < conv.inputs {
                            floats[matrix * 16 + column * 4 + row] =
                                conv.weight(output, input, tap / 3, tap % 3);
                        }
                    }
                }
            }
        }
    }
    floats[144 * 16..144 * 16 + conv.bias.len()].copy_from_slice(&conv.bias);
    floats
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// The AI Strength slider's value unless it's been moved, in percent.
pub const DEFAULT_STRENGTH: u8 = 100;

static STRENGTH: AtomicU8 = AtomicU8::new(DEFAULT_STRENGTH);

/// How far AI Upscale's luma goes from the frame's grown bilinearly to the
/// network's, in percent (0 to 100); every AI upscaled picture follows it
/// from its next frame.
pub fn set_strength(percent: u8) {
    STRENGTH.store(percent.min(100), Ordering::Relaxed);
}

pub fn strength() -> u8 {
    STRENGTH.load(Ordering::Relaxed)
}

/// The workgroup's size, as `cnn.wgsl`'s, and the workgroup memory it
/// takes: 18 by 10 pixels of 16 f32s.
const GROUP: (u32, u32) = (16, 8);
const GROUP_MEMORY: u32 = 18 * 10 * 16 * 4;

/// Whether a device of `limits` runs the network's compute passes at all.
pub fn runs_on(limits: &wgpu::Limits) -> bool {
    limits.max_compute_invocations_per_workgroup >= GROUP.0 * GROUP.1
        && limits.max_compute_workgroup_size_x >= GROUP.0
        && limits.max_compute_workgroup_size_y >= GROUP.1
        && limits.max_compute_workgroup_storage_size >= GROUP_MEMORY
        && limits.max_storage_textures_per_shader_stage >= 2
        && limits.max_texture_array_layers >= 4
}

/// The bytes of each of a frame's two textures of channels: 16 half
/// floats a pixel.
fn channel_bytes(size: (u32, u32)) -> u64 {
    u64::from(size.0) * u64::from(size.1) * 32
}

/// The most each of the two textures of channels may take: a 1080p
/// frame's are 66 MB, a 4K one's would be 265 MB.
const MOST_CHANNEL_BYTES: u64 = 128 << 20;

/// Whether a frame of `size` fits the device's textures, and the memory
/// AI Upscale may take.
pub fn fits(size: (u32, u32), limits: &wgpu::Limits) -> bool {
    size.0 > 0
        && size.1 > 0
        && size.0 * 2 <= limits.max_texture_dimension_2d
        && size.1 * 2 <= limits.max_texture_dimension_2d
        && channel_bytes(size) <= MOST_CHANNEL_BYTES
}

/// How the network's passes are compiled: without zeroing their workgroup
/// memory first, which every pass fills whole (`load_tile`) before it
/// reads any of it. Zeroed, as wgpu does unless told, Direct3D 12's shader
/// compiler (FXC) spent about 50 seconds on each pass, on the window's
/// thread: the window hung and was closed. Unzeroed, under a second each.
pub fn compilation() -> wgpu::PipelineCompilationOptions<'static> {
    wgpu::PipelineCompilationOptions {
        zero_initialize_workgroup_memory: false,
        ..Default::default()
    }
}

/// The network's pipelines and its weights on the GPU, made once.
pub struct Passes {
    frame_layout: wgpu::BindGroupLayout,
    conv_in: wgpu::ComputePipeline,
    conv_relu: wgpu::ComputePipeline,
    conv_skip: wgpu::ComputePipeline,
    conv_out: wgpu::ComputePipeline,
    /// Each convolution's weights, with the first's beside them.
    layers: Vec<wgpu::BindGroup>,
}

impl Passes {
    /// None on a device that can't run them, or where the GPU reports an
    /// error making them, which the log tells. Building them takes a while
    /// on some drivers (Direct3D 12's compiler), so the window asks for
    /// them on a thread of their own ([`super::gpu`]).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !runs_on(&device.limits()) {
            return None;
        }
        let started = Instant::now();
        let (passes, error) = super::gpu::caught(device, || Self::make(device, queue));
        if let Some(error) = error {
            tracing::warn!(%error, "AI Upscale: the GPU couldn't build its passes; Upscale instead");
            return None;
        }
        tracing::info!(took = ?started.elapsed(), "AI Upscale: its passes are built");
        Some(passes)
    }

    fn make(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ai upscale"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let compute = wgpu::ShaderStages::COMPUTE;
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: compute,
            ty,
            count: None,
        };
        let uniform = |size| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(size),
        };
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ai upscale frame layout"),
            entries: &[
                entry(0, uniform(16)),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    3,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(
                    4,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                    },
                ),
                entry(
                    5,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
            ],
        });
        let layer_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ai upscale layer layout"),
            entries: &[
                entry(0, uniform(LAYER_BYTES)),
                entry(1, uniform(LAYER_BYTES)),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ai upscale pipeline layout"),
            bind_group_layouts: &[&frame_layout, &layer_layout],
            push_constant_ranges: &[],
        });
        let pipeline = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: compilation(),
                cache: None,
            })
        };
        let buffers: Vec<wgpu::Buffer> = model()
            .iter()
            .map(|conv| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("ai upscale weights"),
                    size: LAYER_BYTES,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&buffer, 0, &layer_bytes(conv));
                buffer
            })
            .collect();
        let layers = buffers
            .iter()
            .map(|buffer| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ai upscale layer"),
                    layout: &layer_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: buffers[0].as_entire_binding(),
                        },
                    ],
                })
            })
            .collect();
        Self {
            conv_in: pipeline("conv_in"),
            conv_relu: pipeline("conv_relu"),
            conv_skip: pipeline("conv_skip"),
            conv_out: pipeline("conv_out"),
            frame_layout,
            layers,
        }
    }

    /// How long the network takes the GPU over a frame of `size`: the
    /// middle of three runs, each waited for, after one to warm up, over a
    /// blank frame of its own.
    pub fn cost(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sampler: &wgpu::Sampler,
        size: (u32, u32),
    ) -> Duration {
        let frame = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("ai upscale timing frame"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let network = Network::new(device, self, &frame, sampler, size);
        let mut times: Vec<Duration> = (0..4)
            .map(|_| {
                let started = Instant::now();
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("ai upscale timing"),
                });
                network.record(self, &mut encoder);
                let index = queue.submit([encoder.finish()]);
                // Not finished within a second, it's far over the budget.
                match device.poll(wgpu::PollType::Wait {
                    submission_index: Some(index),
                    timeout: Some(Duration::from_secs(1)),
                }) {
                    Ok(_) => started.elapsed(),
                    Err(_) => Duration::MAX,
                }
            })
            .skip(1)
            .collect();
        times.sort();
        times[1]
    }
}

/// The network over a source's frames of one size: its two textures of
/// channels, and the picture it makes at twice the size.
pub struct Network {
    size: (u32, u32),
    dims: wgpu::Buffer,
    /// The picture, for FSR's passes to read.
    pub out: wgpu::TextureView,
    /// Reading the first texture, writing the second, and the other way.
    a_to_b: wgpu::BindGroup,
    b_to_a: wgpu::BindGroup,
}

impl Network {
    /// Over `frame`, a frame of `size` as it's deblocked.
    pub fn new(
        device: &wgpu::Device,
        passes: &Passes,
        frame: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        size: (u32, u32),
    ) -> Self {
        let channels = || {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("ai upscale channels"),
                    size: wgpu::Extent3d {
                        width: size.0.max(1),
                        height: size.1.max(1),
                        depth_or_array_layers: 4,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::STORAGE_BINDING
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    ..Default::default()
                })
        };
        let (a, b) = (channels(), channels());
        let dims = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ai upscale size"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        {
            let mut mapped = dims.slice(..).get_mapped_range_mut();
            let strength = f32::from(DEFAULT_STRENGTH) / 100.0;
            for (at, bytes) in [
                size.0.to_le_bytes(),
                size.1.to_le_bytes(),
                strength.to_le_bytes(),
                [0; 4],
            ]
            .iter()
            .enumerate()
            {
                mapped[at * 4..at * 4 + 4].copy_from_slice(bytes);
            }
        }
        dims.unmap();
        let out = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("ai upscale picture"),
                size: wgpu::Extent3d {
                    width: (size.0 * 2).max(1),
                    height: (size.1 * 2).max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let bind = |src: &wgpu::TextureView, dst: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ai upscale frame"),
                layout: &passes.frame_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: dims.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(frame),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(dst),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&out),
                    },
                ],
            })
        };
        Self {
            size,
            a_to_b: bind(&a, &b),
            b_to_a: bind(&b, &a),
            dims,
            out,
        }
    }

    /// The AI Strength the next frame's made at, 0 to 1.
    pub fn set_strength(&self, queue: &wgpu::Queue, strength: f32) {
        queue.write_buffer(&self.dims, 8, &strength.clamp(0.0, 1.0).to_le_bytes());
    }

    /// The network's seven passes over the frame, into [`Self::out`].
    pub fn record(&self, passes: &Passes, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("ai upscale"),
            timestamp_writes: None,
        });
        let groups = (self.size.0.div_ceil(GROUP.0), self.size.1.div_ceil(GROUP.1));
        // The first into the first texture, then each the other way, the
        // last reading the second.
        for (index, layer) in passes.layers.iter().enumerate() {
            let pipeline = match index {
                0 => &passes.conv_in,
                5 => &passes.conv_skip,
                6 => &passes.conv_out,
                _ => &passes.conv_relu,
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(
                0,
                if index % 2 == 0 {
                    &self.b_to_a
                } else {
                    &self.a_to_b
                },
                &[],
            );
            pass.set_bind_group(1, layer, &[]);
            pass.dispatch_workgroups(groups.0, groups.1, 1);
        }
    }
}
