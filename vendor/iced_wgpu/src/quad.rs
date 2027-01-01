mod gradient;
mod solid;

use gradient::Gradient;
use solid::Solid;

use crate::buffer::{Gathered, Kept};
use crate::covered::Ground;
use crate::core::{Background, Rectangle, Transformation};
use crate::graphics;
use crate::graphics::color;

use bytemuck::{Pod, Zeroable};

use std::mem;
use std::ops::Range;

/// BACKCORD port: the quads the window's buffer has room for at first: 64 KiB,
/// the least Direct3D 12 gives a buffer. More make it grow, and it stays so.
const INITIAL_INSTANCES: usize = 512;

/// BACKCORD port: the same for gradients, which are larger.
const INITIAL_GRADIENTS: usize = 256;

/// The properties of a quad.
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct Quad {
    /// The position of the [`Quad`].
    pub position: [f32; 2],

    /// The size of the [`Quad`].
    pub size: [f32; 2],

    /// The border color of the [`Quad`], in __linear RGB__.
    pub border_color: color::Packed,

    /// The border radii of the [`Quad`].
    pub border_radius: [f32; 4],

    /// The border width of the [`Quad`].
    pub border_width: f32,

    /// The shadow color of the [`Quad`].
    pub shadow_color: color::Packed,

    /// The shadow offset of the [`Quad`].
    pub shadow_offset: [f32; 2],

    /// The shadow blur radius of the [`Quad`].
    pub shadow_blur_radius: f32,

    /// Whether the [`Quad`] should be snapped to the pixel grid.
    pub snap: u32,
}

impl Quad {
    /// BACKCORD port: all it's drawn in, its shadow too, as the shaders
    /// place it but for the pixel they round to.
    pub fn extent(&self) -> Rectangle {
        let ([x, y], [width, height]) = (self.position, self.size);
        let ([right, down], blur) =
            (self.shadow_offset, self.shadow_blur_radius);
        Rectangle {
            x: x + right.min(0.0) - blur,
            y: y + down.min(0.0) - blur,
            // One without a size still has the edge the shader softens.
            width: (width + right.abs() + blur * 2.0).max(0.01),
            height: (height + down.abs() + blur * 2.0).max(0.01),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Pipeline {
    solid: solid::Pipeline,
    gradient: gradient::Pipeline,
    constant_layout: wgpu::BindGroupLayout,
}

/// BACKCORD port: every layer's quads are in one buffer for each kind, and all
/// layers read the same constants. Stock had a buffer of each for every layer,
/// kept for as long as the window.
pub struct State {
    constants: Option<Constants>,
    solids: Gathered<Solid>,
    gradients: Gathered<Gradient>,
    /// Where each layer's solid quads begin, and its gradients.
    layers: Vec<(usize, usize)>,
    /// How many pixels a unit is.
    scale: f32,
}

impl State {
    pub fn new() -> Self {
        Self {
            constants: None,
            solids: Gathered::new(
                "iced_wgpu.quad.solid.buffer",
                INITIAL_INSTANCES,
            ),
            gradients: Gathered::new(
                "iced_wgpu.quad.gradient.buffer",
                INITIAL_GRADIENTS,
            ),
            layers: Vec::new(),
            scale: 1.0,
        }
    }

    /// Takes the next layer's quads.
    pub fn prepare(&mut self, quads: &Batch) {
        let solids = self.solids.push(&quads.solids);
        let gradients = self.gradients.push(&quads.gradients);
        self.layers.push((solids, gradients));
    }

    /// Writes the quads taken, once every layer's are.
    pub fn upload(
        &mut self,
        pipeline: &Pipeline,
        device: &wgpu::Device,
        belt: &mut crate::belt::StagingBelt,
        encoder: &mut wgpu::CommandEncoder,
        transformation: Transformation,
        scale: f32,
    ) {
        if self.layers.is_empty() {
            return;
        }
        self.scale = scale;

        self.constants
            .get_or_insert_with(|| {
                Constants::new(device, &pipeline.constant_layout)
            })
            .update(device, encoder, belt, transformation, scale);
        self.solids.upload(device, encoder, belt);
        self.gradients.upload(device, encoder, belt);
    }

    /// BACKCORD port: draws a layer's quads in each of `places`, which have
    /// no pixel in common, but its `grounds` in their own
    /// ([`crate::covered`]).
    pub fn render<'a>(
        &'a self,
        pipeline: &'a Pipeline,
        layer: usize,
        places: &[Rectangle<u32>],
        grounds: &[Ground],
        quads: &Batch,
        render_pass: &mut wgpu::RenderPass<'a>,
    ) {
        let mut grounds = grounds.iter().peekable();
        let (mut solid, mut gradient) = (0, 0);

        for (kind, count) in &quads.order {
            match kind {
                Kind::Solid => {
                    let end = solid + count;
                    while solid < end {
                        let next = grounds.peek().map_or(end, |ground| {
                            ground.solid.clamp(solid, end)
                        });
                        let (until, places) = if next > solid {
                            (next, places)
                        } else {
                            let ground = grounds.next();
                            (
                                solid + 1,
                                ground.map_or(places, |ground| {
                                    ground.places.as_slice()
                                }),
                            )
                        };
                        self.render_solids(
                            pipeline,
                            layer,
                            places,
                            quads,
                            solid..until,
                            render_pass,
                        );
                        solid = until;
                    }
                }
                Kind::Gradient => {
                    self.render_gradients(
                        pipeline,
                        layer,
                        places,
                        quads,
                        gradient..gradient + count,
                        render_pass,
                    );
                    gradient += count;
                }
            }
        }
    }

    /// BACKCORD port: draws those of `range`, which follow one another, in
    /// each of `places`: only from the first that reaches it to the last.
    fn render_solids<'a>(
        &'a self,
        pipeline: &'a Pipeline,
        layer: usize,
        places: &[Rectangle<u32>],
        quads: &Batch,
        range: Range<usize>,
        render_pass: &mut wgpu::RenderPass<'a>,
    ) {
        let (Some(constants), Some(&(solids, _)), Some(instances)) =
            (&self.constants, self.layers.get(layer), self.solids.slice())
        else {
            return;
        };
        let first = solids + range.start;
        for at in places {
            let place = crate::layer::place(*at, self.scale);
            let seen = reaching(&quads.solids[range.clone()], |solid| {
                solid.quad.extent().intersects(&place)
            });
            if let Some(seen) = seen {
                render_pass.set_scissor_rect(at.x, at.y, at.width, at.height);
                pipeline.solid.render(
                    render_pass,
                    &constants.bind_group,
                    instances,
                    first + seen.start..first + seen.end,
                );
            }
        }
    }

    /// BACKCORD port: as [`State::render_solids`], for gradients.
    fn render_gradients<'a>(
        &'a self,
        pipeline: &'a Pipeline,
        layer: usize,
        places: &[Rectangle<u32>],
        quads: &Batch,
        range: Range<usize>,
        render_pass: &mut wgpu::RenderPass<'a>,
    ) {
        let (Some(constants), Some(&(_, gradients)), Some(instances)) = (
            &self.constants,
            self.layers.get(layer),
            self.gradients.slice(),
        ) else {
            return;
        };
        let first = gradients + range.start;
        for at in places {
            let place = crate::layer::place(*at, self.scale);
            let seen = reaching(&quads.gradients[range.clone()], |gradient| {
                gradient.quad.extent().intersects(&place)
            });
            if let Some(seen) = seen {
                render_pass.set_scissor_rect(at.x, at.y, at.width, at.height);
                pipeline.gradient.render(
                    render_pass,
                    &constants.bind_group,
                    instances,
                    first + seen.start..first + seen.end,
                );
            }
        }
    }

    pub fn trim(&mut self) {
        self.layers.clear();
    }
}

/// BACKCORD port: from the first of `all` that `reaches` to the last.
fn reaching<T>(
    all: &[T],
    reaches: impl Fn(&T) -> bool,
) -> Option<Range<usize>> {
    let first = all.iter().position(&reaches)?;
    let last = all.iter().rposition(&reaches)?;
    Some(first..last + 1)
}

impl Pipeline {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Pipeline {
        let constant_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("iced_wgpu::quad uniforms layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(
                            mem::size_of::<Uniforms>() as wgpu::BufferAddress,
                        ),
                    },
                    count: None,
                }],
            });

        // BACKCORD port: both at once, as compiling their shaders is most of
        // it.
        let (solid, gradient) = std::thread::scope(|threads| {
            let solid = threads.spawn(|| {
                solid::Pipeline::new(device, format, &constant_layout)
            });
            let gradient =
                gradient::Pipeline::new(device, format, &constant_layout);
            (crate::engine::made(solid), gradient)
        });

        Self {
            solid,
            gradient,
            constant_layout,
        }
    }
}

/// BACKCORD port: what every quad of the window is placed by.
#[derive(Debug)]
struct Constants {
    bind_group: wgpu::BindGroup,
    buffer: wgpu::Buffer,
    /// What `buffer` holds.
    kept: Kept,
}

impl Constants {
    fn new(
        device: &wgpu::Device,
        constant_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("iced_wgpu::quad uniforms buffer"),
            size: mem::size_of::<Uniforms>() as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("iced_wgpu::quad uniforms bind group"),
            layout: constant_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });

        Self {
            bind_group,
            buffer,
            kept: Kept::default(),
        }
    }

    fn update(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut crate::belt::StagingBelt,
        transformation: Transformation,
        scale: f32,
    ) {
        let uniforms = Uniforms::new(transformation, scale);
        let bytes = bytemuck::bytes_of(&uniforms);

        // BACKCORD port: the same from frame to frame but as it's resized.
        if !self.kept.changed(&[bytes], crate::errors::count()) {
            return;
        }

        belt.write_buffer(
            encoder,
            &self.buffer,
            0,
            (bytes.len() as u64).try_into().expect("Sized uniforms"),
            device,
        )
        .copy_from_slice(bytes);
    }
}

/// A group of [`Quad`]s rendered together.
#[derive(Default, Debug)]
pub struct Batch {
    /// The solid quads of the layer.
    solids: Vec<Solid>,

    /// The gradient quads of the layer.
    gradients: Vec<Gradient>,

    /// The quad order of the layer.
    order: Order,
}

/// The quad order of a layer; stored as a tuple of the quad type & its count.
type Order = Vec<(Kind, usize)>;

impl Batch {
    /// Returns true if there are no quads of any type in [`Quads`].
    pub fn is_empty(&self) -> bool {
        self.solids.is_empty() && self.gradients.is_empty()
    }

    /// Adds a [`Quad`] with the provided `Background` type to the batch.
    pub fn add(&mut self, quad: Quad, background: &Background) {
        let kind = match background {
            Background::Color(color) => {
                self.solids.push(Solid {
                    color: color::pack(*color),
                    quad,
                });

                Kind::Solid
            }
            Background::Gradient(gradient) => {
                self.gradients.push(Gradient {
                    gradient: graphics::gradient::pack(
                        gradient,
                        Rectangle::new(quad.position.into(), quad.size.into()),
                    ),
                    quad,
                });

                Kind::Gradient
            }
        };

        match self.order.last_mut() {
            Some((last_kind, count)) if kind == *last_kind => {
                *count += 1;
            }
            _ => {
                self.order.push((kind, 1));
            }
        }
    }

    pub fn clear(&mut self) {
        self.solids.clear();
        self.gradients.clear();
        self.order.clear();
    }

    /// BACKCORD port: how many solid quads and gradients it has, which is
    /// where the next ones go.
    pub fn place(&self) -> [usize; 2] {
        [self.solids.len(), self.gradients.len()]
    }

    /// BACKCORD port: puts the quads of `new` in place of as many of the
    /// same kinds from `place` on. `differs` hears where those that aren't
    /// the same were and are, in units.
    pub fn replace(
        &mut self,
        [solids, gradients]: [usize; 2],
        new: &Batch,
        mut differs: impl FnMut(Rectangle),
    ) {
        fn put<T: Pod>(
            all: &mut [T],
            from: usize,
            new: &[T],
            mut told: impl FnMut(&T),
        ) {
            let Some(old) = all.get_mut(from..from + new.len()) else {
                return;
            };
            for (old, new) in old.iter_mut().zip(new) {
                if bytemuck::bytes_of(old) != bytemuck::bytes_of(new) {
                    told(old);
                    told(new);
                    *old = *new;
                }
            }
        }

        put(&mut self.solids, solids, &new.solids, |solid| {
            if solid.shows() {
                differs(solid.quad.extent());
            }
        });
        put(&mut self.gradients, gradients, &new.gradients, |gradient| {
            differs(gradient.quad.extent());
        });
    }

    /// BACKCORD port: the pixels its solid quads cover so that nothing under
    /// them shows, `scale` of them a unit, as the shader places them, each
    /// with its number among them. Of one with round corners, the box within
    /// their arcs. Those with a shadow or a see-through colour aren't told,
    /// nor those sure to cover less than `least` pixels, which most are.
    pub(crate) fn opaque(
        &self,
        scale: f32,
        least: u64,
    ) -> impl Iterator<Item = (usize, Rectangle<u32>)> + '_ {
        self.solids
            .iter()
            .enumerate()
            .filter(move |(_, solid)| {
                // Put on the nearest pixels, a side grows by one at most.
                let [width, height] =
                    solid.quad.size.map(|side| side * scale + 2.0);
                width * height >= least as f32 * 0.99
            })
            .filter(|(_, solid)| solid.hides())
            .filter_map(move |(number, solid)| {
                let ([x, y], [width, height]) =
                    (solid.quad.position, solid.quad.size);
                let snaps = solid.quad.snap != 0;
                // How far in from both edges a corner's arc is passed: a
                // little under a third of its radius.
                let most = width.min(height) / 2.0;
                let arc = |one: f32, other: f32| {
                    let radius = one.max(other).min(most).max(0.0) * scale;
                    (radius * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil()
                };
                let [top_left, top_right, bottom_right, bottom_left] =
                    solid.quad.border_radius;
                let edges = |from: f32, long: f32, before: f32, after: f32| {
                    let (from, to) = (from * scale, (from + long) * scale);
                    let (from, to) = if snaps {
                        let nearest =
                            |edge: f32| (edge + 0.001).round_ties_even();
                        (nearest(from), nearest(to))
                    } else {
                        // The pixels it covers whole.
                        (from.ceil(), to.floor())
                    };
                    let (from, to) = ((from + before).max(0.0), to - after);
                    (to > from).then(|| (from as u32, (to - from) as u32))
                };
                let (left, right) =
                    (arc(top_left, bottom_left), arc(top_right, bottom_right));
                let (top, bottom) =
                    (arc(top_left, top_right), arc(bottom_left, bottom_right));
                let (x, width) = edges(x, width, left, right)?;
                let (y, height) = edges(y, height, top, bottom)?;
                Some((
                    number,
                    Rectangle {
                        x,
                        y,
                        width,
                        height,
                    },
                ))
            })
    }

    /// BACKCORD port: its solid quads that show, each with its number among
    /// them, and where it's drawn, in units.
    pub(crate) fn solids(
        &self,
    ) -> impl Iterator<Item = (usize, Rectangle)> + '_ {
        let solids = self.solids.iter().enumerate();
        solids
            .filter(|(_, solid)| solid.shows())
            .map(|(number, solid)| (number, solid.quad.extent()))
    }

    /// BACKCORD port: where each of its quads that shows is drawn, in units.
    pub(crate) fn extents(&self) -> impl Iterator<Item = Rectangle> + '_ {
        let solids = self.solids.iter().filter(|solid| solid.shows());
        solids
            .map(|solid| solid.quad.extent())
            .chain(self.gradients.iter().map(|one| one.quad.extent()))
    }

    pub fn append(&mut self, batch: &mut Batch) {
        self.solids.append(&mut batch.solids);
        self.gradients.append(&mut batch.gradients);
        self.order.append(&mut batch.order);
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
/// The kind of a quad.
enum Kind {
    /// A solid quad
    Solid,
    /// A gradient quad
    Gradient,
}

fn color_target_state(
    format: wgpu::TextureFormat,
) -> [Option<wgpu::ColorTargetState>; 1] {
    [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })]
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Zeroable, bytemuck::Pod)]
struct Uniforms {
    transform: [f32; 16],
    scale: f32,
    // Uniforms must be aligned to their largest member,
    // this uses a mat4x4<f32> which aligns to 16, so align to that
    _padding: [f32; 3],
}

impl Uniforms {
    fn new(transformation: Transformation, scale: f32) -> Uniforms {
        Self {
            transform: *transformation.as_ref(),
            scale,
            _padding: [0.0; 3],
        }
    }
}

impl Default for Uniforms {
    fn default() -> Self {
        Self {
            transform: *Transformation::IDENTITY.as_ref(),
            scale: 1.0,
            _padding: [0.0; 3],
        }
    }
}
