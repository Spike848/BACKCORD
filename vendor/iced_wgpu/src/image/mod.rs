pub(crate) mod cache;
pub(crate) use cache::Cache;

mod atlas;

// BACKCORD port: large pictures' own textures.
#[cfg(feature = "image")]
mod frames;

#[cfg(feature = "image")]
mod raster;
#[cfg(feature = "image")]
pub use raster::set_packed;

#[cfg(feature = "svg")]
mod vector;

use crate::buffer::{Gathered, Kept};
use crate::core::border;
use crate::core::{Rectangle, Size, Transformation};
use crate::graphics::Shell;

use bytemuck::{Pod, Zeroable};

use std::mem;
use std::sync::Arc;

pub use crate::graphics::Image;

pub type Batch = Vec<Image>;

/// BACKCORD port: all a picture is drawn in, in units: its box turned round
/// its middle, cut to its clip. Empty when that leaves nothing.
pub(crate) fn extent(image: &Image) -> Rectangle {
    let (bounds, clip_bounds, turn) = match image {
        Image::Raster {
            image,
            bounds,
            clip_bounds,
        } => (bounds, clip_bounds, f32::from(image.rotation)),
        Image::Vector {
            svg,
            bounds,
            clip_bounds,
        } => (bounds, clip_bounds, f32::from(svg.rotation)),
    };
    let (sin, cos) = (turn.sin().abs(), turn.cos().abs());
    let turned = Size::new(
        bounds.width * cos + bounds.height * sin,
        bounds.width * sin + bounds.height * cos,
    );
    let center = bounds.center();
    Rectangle {
        x: center.x - turned.width / 2.0,
        y: center.y - turned.height / 2.0,
        width: turned.width,
        height: turned.height,
    }
    .intersection(clip_bounds)
    .unwrap_or(Rectangle::new(center, Size::ZERO))
}

#[derive(Debug, Clone)]
pub struct Pipeline {
    raw: wgpu::RenderPipeline,
    backend: wgpu::Backend,
    nearest_sampler: wgpu::Sampler,
    linear_sampler: wgpu::Sampler,
    texture_layout: wgpu::BindGroupLayout,
    constant_layout: wgpu::BindGroupLayout,
}

impl Pipeline {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        backend: wgpu::Backend,
    ) -> Self {
        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            min_filter: wgpu::FilterMode::Nearest,
            mag_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let constant_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("iced_wgpu::image constants layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(
                                mem::size_of::<Uniforms>() as u64,
                            ),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(
                            wgpu::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                ],
            });

        let texture_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("iced_wgpu::image texture atlas layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float {
                            filterable: true,
                        },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                }],
            });

        let layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("iced_wgpu::image pipeline layout"),
                push_constant_ranges: &[],
                bind_group_layouts: &[&constant_layout, &texture_layout],
            });

        let shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("iced_wgpu image shader"),
                source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(
                    concat!(
                        include_str!("../shader/vertex.wgsl"),
                        "\n",
                        include_str!("../shader/image.wgsl"),
                    ),
                )),
            });

        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("iced_wgpu::image pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: mem::size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array!(
                            // Center
                            0 => Float32x2,
                            // Clip bounds
                            1 => Float32x4,
                            // Border radius
                            2 => Float32x4,
                            // Tile
                            3 => Float32x4,
                            // Rotation
                            4 => Float32,
                            // Opacity
                            5 => Float32,
                            // Atlas position
                            6 => Float32x2,
                            // Atlas scale
                            7 => Float32x2,
                            // Layer
                            8 => Sint32,
                            // Snap
                            9 => Uint32,
                        ),
                    }],
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Cw,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            });

        Pipeline {
            raw: pipeline,
            backend,
            nearest_sampler,
            linear_sampler,
            texture_layout,
            constant_layout,
        }
    }

    pub fn create_cache(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shell: &Shell,
    ) -> Cache {
        Cache::new(
            device,
            queue,
            self.backend,
            self.texture_layout.clone(),
            shell,
        )
    }
}

/// BACKCORD port: every layer's pictures are placed by one buffer, and all
/// layers read the same constants. Stock had a buffer of each for every layer,
/// kept for as long as the window.
pub struct State {
    constants: Option<Constants>,
    instances: Gathered<Instance>,
    layers: Vec<Layer>,
    prepare_layer: usize,
    nearest_instances: Vec<Instance>,
    linear_instances: Vec<Instance>,
    /// Where a picture prepared wasn't there to draw yet, in units, while
    /// there's a canvas that has to know.
    pub missing: Vec<Rectangle>,
    /// There is one.
    watched: bool,
    /// How many pixels a unit is.
    scale: f32,
}

impl State {
    pub fn new(watched: bool) -> Self {
        Self {
            constants: None,
            instances: Gathered::new(
                "iced_wgpu::image instance buffer",
                Instance::INITIAL,
            ),
            layers: Vec::new(),
            prepare_layer: 0,
            nearest_instances: Vec::new(),
            linear_instances: Vec::new(),
            missing: Vec::new(),
            watched,
            scale: 1.0,
        }
    }

    /// Takes the next layer's pictures, uploading those that are new.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        cache: &mut Cache,
        images: &Batch,
        #[cfg_attr(
            not(feature = "svg"),
            expect(unused_variables, reason = "only an SVG is drawn at it")
        )]
        scale: f32,
    ) {
        if self.layers.len() <= self.prepare_layer {
            self.layers.push(Layer::default());
        }

        let layer = &mut self.layers[self.prepare_layer];

        let mut atlas: Option<Arc<wgpu::BindGroup>> = None;

        for drawn in images {
            match drawn {
                #[cfg(feature = "image")]
                Image::Raster {
                    image,
                    bounds,
                    clip_bounds,
                } => {
                    if let Some((atlas_entry, bind_group)) = cache
                        .upload_raster(device, encoder, &image.handle)
                    {
                        match atlas.as_mut() {
                            None => {
                                atlas = Some(bind_group.clone());
                            }
                            Some(atlas) if atlas != bind_group => {
                                layer.push(
                                    atlas,
                                    &self.nearest_instances,
                                    &self.linear_instances,
                                );

                                *atlas = Arc::clone(bind_group);
                            }
                            _ => {}
                        }

                        add_instances(
                            *bounds,
                            *clip_bounds,
                            image.border_radius,
                            f32::from(image.rotation),
                            image.opacity,
                            image.snap,
                            atlas_entry,
                            match image.filter_method {
                                crate::core::image::FilterMethod::Nearest => {
                                    &mut self.nearest_instances
                                }
                                crate::core::image::FilterMethod::Linear => {
                                    &mut self.linear_instances
                                }
                            },
                        );
                    } else if self.watched {
                        self.missing.push(self::extent(drawn));
                    }
                }
                #[cfg(not(feature = "image"))]
                Image::Raster { .. } => continue,

                #[cfg(feature = "svg")]
                Image::Vector {
                    svg,
                    bounds,
                    clip_bounds,
                } => {
                    if let Some((atlas_entry, bind_group)) = cache
                        .upload_vector(
                            device,
                            encoder,
                            &svg.handle,
                            svg.color,
                            bounds.size(),
                            scale,
                        )
                    {
                        match atlas.as_mut() {
                            None => {
                                atlas = Some(bind_group.clone());
                            }
                            Some(atlas) if atlas != bind_group => {
                                layer.push(
                                    atlas,
                                    &self.nearest_instances,
                                    &self.linear_instances,
                                );

                                *atlas = bind_group.clone();
                            }
                            _ => {}
                        }

                        add_instances(
                            *bounds,
                            *clip_bounds,
                            border::radius(0),
                            f32::from(svg.rotation),
                            svg.opacity,
                            true,
                            atlas_entry,
                            &mut self.nearest_instances,
                        );
                    } else if self.watched {
                        self.missing.push(self::extent(drawn));
                    }
                }
                #[cfg(not(feature = "svg"))]
                Image::Vector { .. } => continue,
            }
        }

        if let Some(atlas) = &atlas {
            layer.push(atlas, &self.nearest_instances, &self.linear_instances);
        }

        layer.first = self.instances.push(&self.nearest_instances);
        let _ = self.instances.push(&self.linear_instances);

        self.prepare_layer += 1;
        self.nearest_instances.clear();
        self.linear_instances.clear();
    }

    /// Writes the places of the pictures taken, once every layer's are.
    pub fn upload(
        &mut self,
        pipeline: &Pipeline,
        device: &wgpu::Device,
        belt: &mut crate::belt::StagingBelt,
        encoder: &mut wgpu::CommandEncoder,
        transformation: Transformation,
        scale: f32,
    ) {
        if self.prepare_layer == 0 {
            return;
        }
        self.scale = scale;

        self.constants
            .get_or_insert_with(|| Constants::new(device, pipeline))
            .update(device, encoder, belt, transformation, scale);
        self.instances.upload(device, encoder, belt);
    }

    pub fn render<'a>(
        &'a self,
        pipeline: &'a Pipeline,
        layer: usize,
        bounds: Rectangle<u32>,
        render_pass: &mut wgpu::RenderPass<'a>,
    ) {
        if let (Some(layer), Some(constants), Some(instances)) = (
            self.layers.get(layer),
            &self.constants,
            self.instances.slice(),
        ) {
            render_pass.set_pipeline(&pipeline.raw);

            render_pass.set_scissor_rect(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            );

            render_pass.set_vertex_buffer(0, instances);
            let place = crate::layer::place(bounds, self.scale);
            layer.render(constants, place, render_pass);
        }
    }

    pub fn trim(&mut self) {
        for layer in &mut self.layers[..self.prepare_layer] {
            layer.clear();
        }

        self.prepare_layer = 0;
    }
}

/// BACKCORD port: what every picture of the window is placed by, with each of
/// the two ways to scale it.
#[derive(Debug)]
struct Constants {
    uniforms: wgpu::Buffer,
    /// What `uniforms` holds.
    kept: Kept,
    nearest: wgpu::BindGroup,
    linear: wgpu::BindGroup,
}

#[derive(Debug, Default)]
struct Layer {
    /// BACKCORD port: where its pictures begin in the window's buffer.
    first: usize,
    nearest: Vec<Group>,
    nearest_total: usize,
    linear: Vec<Group>,
    linear_total: usize,
}

#[derive(Debug)]
struct Group {
    atlas: Arc<wgpu::BindGroup>,
    instance_count: usize,
    /// BACKCORD port: what they're all drawn in, in units; none when nothing
    /// of them is.
    seen: Option<Rectangle>,
}

/// BACKCORD port: all that `instances` are drawn in.
fn seen(instances: &[Instance]) -> Option<Rectangle> {
    instances
        .iter()
        .filter_map(Instance::extent)
        .reduce(|all, one| all.union(&one))
}

impl Constants {
    fn new(device: &wgpu::Device, pipeline: &Pipeline) -> Self {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("iced_wgpu::image uniforms buffer"),
            size: mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let group = |sampler| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("iced_wgpu::image constants bind group"),
                layout: &pipeline.constant_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        let nearest = group(&pipeline.nearest_sampler);
        let linear = group(&pipeline.linear_sampler);

        Self {
            uniforms,
            kept: Kept::default(),
            nearest,
            linear,
        }
    }

    fn update(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut crate::belt::StagingBelt,
        transformation: Transformation,
        scale_factor: f32,
    ) {
        let uniforms = Uniforms {
            transform: transformation.into(),
            scale_factor,
            _padding: [0.0; 3],
        };
        let bytes = bytemuck::bytes_of(&uniforms);

        if !self.kept.changed(&[bytes], crate::errors::count()) {
            return;
        }

        belt.write_buffer(
            encoder,
            &self.uniforms,
            0,
            (bytes.len() as u64).try_into().expect("Sized uniforms"),
            device,
        )
        .copy_from_slice(bytes);
    }
}

impl Layer {
    fn push(
        &mut self,
        atlas: &Arc<wgpu::BindGroup>,
        nearest: &[Instance],
        linear: &[Instance],
    ) {
        let new_nearest = nearest.len() - self.nearest_total;

        if new_nearest > 0 {
            self.nearest.push(Group {
                atlas: atlas.clone(),
                instance_count: new_nearest,
                seen: seen(&nearest[self.nearest_total..]),
            });

            self.nearest_total = nearest.len();
        }

        let new_linear = linear.len() - self.linear_total;

        if new_linear > 0 {
            self.linear.push(Group {
                atlas: atlas.clone(),
                instance_count: new_linear,
                seen: seen(&linear[self.linear_total..]),
            });

            self.linear_total = linear.len();
        }
    }

    fn render<'a>(
        &'a self,
        constants: &'a Constants,
        place: Rectangle,
        render_pass: &mut wgpu::RenderPass<'a>,
    ) {
        let mut offset = self.first as u32;

        // BACKCORD port: those that don't reach `place` are left out: each
        // large picture is a group of its own.
        for (sampled, groups) in [
            (&constants.nearest, &self.nearest),
            (&constants.linear, &self.linear),
        ] {
            let mut bound = false;
            for group in groups {
                let instances = offset..offset + group.instance_count as u32;
                offset = instances.end;
                if !group.seen.is_some_and(|seen| seen.intersects(&place)) {
                    continue;
                }
                if !std::mem::replace(&mut bound, true) {
                    render_pass.set_bind_group(0, sampled, &[]);
                }
                render_pass.set_bind_group(1, group.atlas.as_ref(), &[]);
                render_pass.draw(0..6, instances);
            }
        }
    }

    fn clear(&mut self) {
        self.nearest.clear();
        self.nearest_total = 0;

        self.linear.clear();
        self.linear_total = 0;
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Zeroable, Pod)]
struct Instance {
    _center: [f32; 2],
    _clip_bounds: [f32; 4],
    _border_radius: [f32; 4],
    _tile: [f32; 4],
    _rotation: f32,
    _opacity: f32,
    _position_in_atlas: [f32; 2],
    _size_in_atlas: [f32; 2],
    _layer: u32,
    _snap: u32,
}

impl Instance {
    /// BACKCORD port: for the whole window, in the 64 KiB a buffer takes on
    /// Direct3D 12 anyway; stock had 20 for each layer.
    pub const INITIAL: usize = 512;

    /// BACKCORD port: all it's drawn in, in units; none when its clip leaves
    /// nothing.
    fn extent(&self) -> Option<Rectangle> {
        let [x, y, width, height] = self._tile;
        let mut drawn = Rectangle { x, y, width, height };
        if self._rotation != 0.0 {
            // Wherever it's turned round the picture's middle.
            let [middle, down] = self._center;
            let across = (middle - x).abs().max((x + width - middle).abs());
            let along = (down - y).abs().max((y + height - down).abs());
            let reach = across.hypot(along);
            drawn = Rectangle {
                x: middle - reach,
                y: down - reach,
                width: reach * 2.0,
                height: reach * 2.0,
            };
        }
        let [x, y, width, height] = self._clip_bounds;
        drawn.intersection(&Rectangle { x, y, width, height })
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Zeroable, Pod)]
struct Uniforms {
    transform: [f32; 16],
    scale_factor: f32,
    // Uniforms must be aligned to their largest member,
    // this uses a mat4x4<f32> which aligns to 16, so align to that
    _padding: [f32; 3],
}

fn add_instances(
    bounds: Rectangle,
    clip_bounds: Rectangle,
    border_radius: border::Radius,
    rotation: f32,
    opacity: f32,
    snap: bool,
    entry: &atlas::Entry,
    instances: &mut Vec<Instance>,
) {
    let center = [
        bounds.x + bounds.width / 2.0,
        bounds.y + bounds.height / 2.0,
    ];

    let clip_bounds = [
        clip_bounds.x,
        clip_bounds.y,
        clip_bounds.width,
        clip_bounds.height,
    ];

    let border_radius = border_radius.into();

    match entry {
        atlas::Entry::Contiguous(allocation) => {
            add_instance(
                center,
                clip_bounds,
                border_radius,
                [bounds.x, bounds.y, bounds.width, bounds.height],
                rotation,
                opacity,
                snap,
                allocation,
                instances,
            );
        }
        atlas::Entry::Fragmented { fragments, size } => {
            let scaling_x = bounds.width / size.width as f32;
            let scaling_y = bounds.height / size.height as f32;

            for fragment in fragments {
                let allocation = &fragment.allocation;
                let (fragment_x, fragment_y) = fragment.position;

                let Size {
                    width: fragment_width,
                    height: fragment_height,
                } = allocation.size();

                let tile = [
                    bounds.x + fragment_x as f32 * scaling_x,
                    bounds.y + fragment_y as f32 * scaling_y,
                    fragment_width as f32 * scaling_x,
                    fragment_height as f32 * scaling_y,
                ];

                add_instance(
                    center,
                    clip_bounds,
                    border_radius,
                    tile,
                    rotation,
                    opacity,
                    snap,
                    allocation,
                    instances,
                );
            }
        }
    }
}

#[inline]
fn add_instance(
    center: [f32; 2],
    clip_bounds: [f32; 4],
    border_radius: [f32; 4],
    tile: [f32; 4],
    rotation: f32,
    opacity: f32,
    snap: bool,
    allocation: &atlas::Allocation,
    instances: &mut Vec<Instance>,
) {
    let (x, y) = allocation.position();
    let Size { width, height } = allocation.size();
    let layer = allocation.layer();
    let atlas_size = allocation.atlas_size();

    let instance = Instance {
        _center: center,
        _clip_bounds: clip_bounds,
        _border_radius: border_radius,
        _tile: tile,
        _rotation: rotation,
        _opacity: opacity,
        _position_in_atlas: [
            x as f32 / atlas_size.width as f32,
            y as f32 / atlas_size.height as f32,
        ],
        _size_in_atlas: [
            width as f32 / atlas_size.width as f32,
            height as f32 / atlas_size.height as f32,
        ],
        _layer: layer as u32,
        _snap: snap as u32,
    };

    instances.push(instance);
}
