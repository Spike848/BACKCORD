use crate::{
    ColorMode, FontSystem, GlyphDetails, GlyphToRender, GpuCacheStatus, PrepareError, RenderError,
    SwashCache, SwashContent, TextArea, TextAtlas, Viewport,
};
use std::slice;
use wgpu::{
    Buffer, BufferDescriptor, BufferUsages, COPY_BUFFER_ALIGNMENT, CommandEncoder,
    DepthStencilState, Device, Extent3d, MultisampleState, Origin3d, Queue, RenderPass,
    RenderPipeline, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
};

/// A text renderer that uses cached glyphs to render text into an existing render pass.
pub struct TextRenderer {
    vertex_buffer: Buffer,
    vertex_buffer_size: u64,
    pipeline: RenderPipeline,
    glyphs_to_render: u32,
    /// BACKCORD port: where the glyphs are, as `area` tells.
    area: [f32; 4],
}

impl TextRenderer {
    /// Creates a new `TextRenderer`.
    pub fn new(
        atlas: &mut TextAtlas,
        device: &Device,
        multisample: MultisampleState,
        depth_stencil: Option<DepthStencilState>,
    ) -> Self {
        let vertex_buffer_size = next_copy_buffer_size(4096);
        let vertex_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("glyphon vertices"),
            size: vertex_buffer_size,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let pipeline = atlas.get_or_create_pipeline(device, multisample, depth_stencil);

        Self {
            vertex_buffer,
            vertex_buffer_size,
            pipeline,
            glyphs_to_render: 0,
            area: NOWHERE,
        }
    }

    /// Prepares all of the provided text areas for rendering.
    ///
    /// BACKCORD port: `upload` writes the bytes it's given at the start of the
    /// buffer. Stock, each renderer had a staging belt of its own, whose chunks
    /// stayed for as long as it did.
    pub fn prepare_with_depth<'a>(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        font_system: &mut FontSystem,
        atlas: &mut TextAtlas,
        viewport: &Viewport,
        text_areas: impl IntoIterator<Item = TextArea<'a>>,
        cache: &mut SwashCache,
        mut metadata_to_depth: impl FnMut(usize) -> f32,
        upload: impl FnOnce(&mut CommandEncoder, &Buffer, &[u8]),
    ) -> Result<(), PrepareError> {
        // BACKCORD port: the renderers of an atlas write their glyphs in the
        // same room, one after another; stock, each kept its own.
        let mut glyph_vertices = std::mem::take(&mut atlas.vertices);
        glyph_vertices.clear();

        let resolution = viewport.resolution();

        for text_area in text_areas {
            let bounds_min_x = text_area.bounds.left.max(0);
            let bounds_min_y = text_area.bounds.top.max(0);
            let bounds_max_x = text_area.bounds.right.min(resolution.width as i32);
            let bounds_max_y = text_area.bounds.bottom.min(resolution.height as i32);

            let drawn_scale = text_area.scale * text_area.stretch;
            let is_run_visible = |run: &cosmic_text::LayoutRun| {
                let start_y_physical = (text_area.top + (run.line_top * drawn_scale)) as i32;
                let end_y_physical = start_y_physical + (run.line_height * drawn_scale) as i32;

                start_y_physical <= text_area.bounds.bottom
                    && text_area.bounds.top <= end_y_physical
            };

            let layout_runs = text_area
                .buffer
                .layout_runs()
                .skip_while(|run| !is_run_visible(run))
                .take_while(is_run_visible);

            for run in layout_runs {
                for glyph in run.glyphs.iter() {
                    let physical_glyph =
                        glyph.physical(text_area.rest, text_area.scale);

                    let cache_key = physical_glyph.cache_key;

                    let details = if let Some(details) =
                        atlas.mask_atlas.glyph_cache.get(&cache_key)
                    {
                        atlas.mask_atlas.glyphs_in_use.insert(cache_key);
                        details
                    } else if let Some(details) = atlas.color_atlas.glyph_cache.get(&cache_key) {
                        atlas.color_atlas.glyphs_in_use.insert(cache_key);
                        details
                    } else {
                        // BACKCORD port: stock makes them all, however long.
                        if atlas.left.is_some_and(|left| left.is_zero()) {
                            atlas.left_out = true;
                            continue;
                        }
                        let started = std::time::Instant::now();
                        let image = cache.get_image_uncached(font_system, physical_glyph.cache_key);
                        if let Some(left) = &mut atlas.left {
                            *left = left.saturating_sub(started.elapsed());
                        }
                        let Some(image) = image else {
                            continue;
                        };

                        let content_type = match image.content {
                            SwashContent::Color => ContentType::Color,
                            SwashContent::Mask => ContentType::Mask,
                            SwashContent::SubpixelMask => {
                                // Not implemented yet, but don't panic if this happens.
                                ContentType::Mask
                            }
                        };

                        let width = image.placement.width as usize;
                        let height = image.placement.height as usize;

                        let should_rasterize = width > 0 && height > 0;

                        let (gpu_cache, atlas_id, inner) = if should_rasterize {
                            let mut inner = atlas.inner_for_content_mut(content_type);

                            // Find a position in the packer
                            let allocation = loop {
                                match inner.try_allocate(width, height) {
                                    Some(a) => break a,
                                    None => {
                                        if !atlas.grow(device, queue, content_type) {
                                            return Err(PrepareError::AtlasFull);
                                        }

                                        inner = atlas.inner_for_content_mut(content_type);
                                    }
                                }
                            };
                            let atlas_min = allocation.rectangle.min;

                            queue.write_texture(
                                TexelCopyTextureInfo {
                                    texture: &inner.texture,
                                    mip_level: 0,
                                    origin: Origin3d {
                                        x: atlas_min.x as u32,
                                        y: atlas_min.y as u32,
                                        z: 0,
                                    },
                                    aspect: TextureAspect::All,
                                },
                                &image.data,
                                TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(width as u32 * inner.num_channels() as u32),
                                    rows_per_image: None,
                                },
                                Extent3d {
                                    width: width as u32,
                                    height: height as u32,
                                    depth_or_array_layers: 1,
                                },
                            );

                            (
                                GpuCacheStatus::InAtlas {
                                    x: atlas_min.x as u16,
                                    y: atlas_min.y as u16,
                                    content_type,
                                },
                                Some(allocation.id),
                                inner,
                            )
                        } else {
                            let inner = &mut atlas.color_atlas;
                            (GpuCacheStatus::SkipRasterization, None, inner)
                        };

                        inner.glyphs_in_use.insert(cache_key);
                        // Insert the glyph into the cache and return the details reference
                        inner.glyph_cache.get_or_insert(cache_key, || GlyphDetails {
                            width: image.placement.width as u16,
                            height: image.placement.height as u16,
                            gpu_cache,
                            atlas_id,
                            top: image.placement.top as i16,
                            left: image.placement.left as i16,
                        })
                    };

                    let (atlas_x, atlas_y, content_type) = match details.gpu_cache {
                        GpuCacheStatus::InAtlas { x, y, content_type } => (x, y, content_type),
                        GpuCacheStatus::SkipRasterization => continue,
                    };

                    // BACKCORD port: where it is unstretched, in whole
                    // pixels, then where it's drawn, cut by the bounds.
                    let x = physical_glyph.x + details.left as i32;
                    let y = (run.line_y * text_area.scale).round() as i32 + physical_glyph.y
                        - details.top as i32;
                    let across = Span::of(
                        x,
                        details.width,
                        atlas_x,
                        (text_area.rest.0, text_area.left),
                        text_area.stretch,
                        (bounds_min_x, bounds_max_x),
                    );
                    let down = Span::of(
                        y,
                        details.height,
                        atlas_y,
                        (text_area.rest.1, text_area.top),
                        text_area.stretch,
                        (bounds_min_y, bounds_max_y),
                    );
                    let (Some(across), Some(down)) = (across, down) else {
                        continue;
                    };

                    let color = match glyph.color_opt {
                        Some(some) => some,
                        None => text_area.default_color,
                    };

                    let depth = metadata_to_depth(glyph.metadata);

                    glyph_vertices.push(GlyphToRender {
                        pos: [across.at, down.at],
                        size: [across.length, down.length],
                        uv: [across.from, down.from],
                        dim: [across.of, down.of],
                        color: color.0,
                        content_type_with_srgb: [
                            content_type as u16 | u16::from(text_area.stretch != 1.0) << 8,
                            match atlas.color_mode {
                                ColorMode::Accurate => TextColorConversion::ConvertToLinear,
                                ColorMode::Web => TextColorConversion::None,
                            } as u16,
                        ],
                        depth,
                    });
                }
            }
        }

        self.glyphs_to_render = glyph_vertices.len() as u32;
        self.area = area_of(&glyph_vertices);

        if glyph_vertices.is_empty() {
            atlas.vertices = glyph_vertices;
            return Ok(());
        }

        let vertices = glyph_vertices.as_slice();
        let vertices_raw = unsafe {
            slice::from_raw_parts(
                vertices as *const _ as *const u8,
                std::mem::size_of_val(vertices),
            )
        };

        if self.vertex_buffer_size >= vertices_raw.len() as u64 {
            upload(encoder, &self.vertex_buffer, vertices_raw);
        } else {
            self.vertex_buffer.destroy();

            let (buffer, buffer_size) = create_oversized_buffer(
                device,
                Some("glyphon vertices"),
                vertices_raw,
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            );

            self.vertex_buffer = buffer;
            self.vertex_buffer_size = buffer_size;
        }

        atlas.vertices = glyph_vertices;

        Ok(())
    }

    pub fn prepare<'a>(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        font_system: &mut FontSystem,
        atlas: &mut TextAtlas,
        viewport: &Viewport,
        text_areas: impl IntoIterator<Item = TextArea<'a>>,
        cache: &mut SwashCache,
        upload: impl FnOnce(&mut CommandEncoder, &Buffer, &[u8]),
    ) -> Result<(), PrepareError> {
        self.prepare_with_depth(
            device,
            queue,
            encoder,
            font_system,
            atlas,
            viewport,
            text_areas,
            cache,
            zero_depth,
            upload,
        )
    }

    /// BACKCORD port: the left, top, right and bottom of all it draws, in
    /// pixels: a frame drawn again only in part needn't draw what's
    /// elsewhere. With no glyphs, the left is right of the right.
    pub fn area(&self) -> [f32; 4] {
        self.area
    }

    /// Renders all layouts that were previously provided to `prepare`.
    pub fn render(
        &self,
        atlas: &TextAtlas,
        viewport: &Viewport,
        pass: &mut RenderPass<'_>,
    ) -> Result<(), RenderError> {
        if self.glyphs_to_render == 0 {
            return Ok(());
        }

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &atlas.bind_group, &[]);
        pass.set_bind_group(1, &viewport.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.draw(0..4, 0..self.glyphs_to_render);

        Ok(())
    }
}

/// BACKCORD port: the `area` of no glyph.
const NOWHERE: [f32; 4] = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];

/// BACKCORD port: the least that has all of `glyphs`.
fn area_of(glyphs: &[GlyphToRender]) -> [f32; 4] {
    glyphs.iter().fold(NOWHERE, |[left, top, right, bottom], glyph| {
        let ([x, y], [width, height]) = (glyph.pos, glyph.size);
        [left.min(x), top.min(y), right.max(x + width), bottom.max(y + height)]
    })
}

/// BACKCORD port: a glyph across or down: where it's drawn and how long, and
/// the part of the atlas that shows there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    at: f32,
    length: f32,
    from: f32,
    of: f32,
}

impl Span {
    /// A glyph `at` a whole pixel and `length` long, `from` there in the
    /// atlas, of a text that begins at the second of `begins` rather than
    /// the first and is drawn `stretch` times as large, cut by `bounds`;
    /// none when they leave nothing of it.
    fn of(
        at: i32,
        length: u16,
        from: u16,
        begins: (f32, f32),
        stretch: f32,
        bounds: (i32, i32),
    ) -> Option<Self> {
        let whole = f32::from(length);
        let mut span = Self {
            at: at as f32,
            length: whole,
            from: f32::from(from),
            of: whole,
        };
        if stretch != 1.0 {
            span.at = begins.1 + (span.at - begins.0) * stretch;
            span.length = whole * stretch;
        }
        let end = (span.at + span.length).min(bounds.1 as f32);
        let start = span.at.max(bounds.0 as f32);
        if start >= end {
            return None;
        }
        span.from += (start - span.at) / stretch;
        span.of = (end - start) / stretch;
        span.at = start;
        span.length = end - start;
        Some(span)
    }
}

#[repr(u16)]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ContentType {
    Color = 0,
    Mask = 1,
}

#[repr(u16)]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum TextColorConversion {
    None = 0,
    ConvertToLinear = 1,
}

fn next_copy_buffer_size(size: u64) -> u64 {
    let align_mask = COPY_BUFFER_ALIGNMENT - 1;
    ((size.next_power_of_two() + align_mask) & !align_mask).max(COPY_BUFFER_ALIGNMENT)
}

fn create_oversized_buffer(
    device: &Device,
    label: Option<&str>,
    contents: &[u8],
    usage: BufferUsages,
) -> (Buffer, u64) {
    let size = next_copy_buffer_size(contents.len() as u64);
    let buffer = device.create_buffer(&BufferDescriptor {
        label,
        size,
        usage,
        mapped_at_creation: true,
    });
    buffer.slice(..).get_mapped_range_mut()[..contents.len()].copy_from_slice(contents);
    buffer.unmap();
    (buffer, size)
}

fn zero_depth(_: usize) -> f32 {
    0f32
}

#[cfg(test)]
mod tests {
    use super::{GlyphToRender, NOWHERE, Span, area_of};

    #[test]
    fn the_area_has_every_glyph() {
        let glyph = |pos, size| GlyphToRender {
            pos,
            size,
            uv: [0.0; 2],
            dim: size,
            color: 0,
            content_type_with_srgb: [0; 2],
            depth: 0.0,
        };
        assert_eq!(area_of(&[]), NOWHERE);
        let glyphs = [glyph([5.0, 40.0], [3.0, 9.0]), glyph([-2.0, 44.5], [4.0, 1.0])];
        assert_eq!(area_of(&glyphs), [-2.0, 40.0, 8.0, 49.0]);
    }

    /// A glyph 10 pixels long at 100, in a text that begins at 90.
    fn span(begins: f32, stretch: f32, bounds: (i32, i32)) -> Option<Span> {
        Span::of(100, 10, 40, (90.0, begins), stretch, bounds)
    }

    #[test]
    fn a_glyph_is_drawn_pixel_for_pixel_and_cut_by_its_bounds() {
        let whole = Span { at: 100.0, length: 10.0, from: 40.0, of: 10.0 };
        assert_eq!(span(90.0, 1.0, (0, 500)), Some(whole));
        let cut = Span { at: 103.0, length: 5.0, from: 43.0, of: 5.0 };
        assert_eq!(span(90.0, 1.0, (103, 108)), Some(cut));
        assert_eq!(span(90.0, 1.0, (110, 500)), None);
        assert_eq!(span(90.0, 1.0, (0, 100)), None);
    }

    #[test]
    fn a_stretched_glyph_keeps_its_pixels_in_the_atlas() {
        let half = Span { at: 205.0, length: 5.0, from: 40.0, of: 10.0 };
        assert_eq!(span(200.0, 0.5, (0, 500)), Some(half));
        let cut = Span { at: 206.0, length: 2.0, from: 42.0, of: 4.0 };
        assert_eq!(span(200.0, 0.5, (206, 208)), Some(cut));
    }
}
