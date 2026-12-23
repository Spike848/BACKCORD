struct VertexInput {
    @builtin(vertex_index) vertex_idx: u32,
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) dim: vec2<f32>,
    @location(4) color: u32,
    @location(5) content_type_with_srgb: u32,
    @location(6) depth: f32,
}

struct VertexOutput {
    @invariant @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) content_type: u32,
    // BACKCORD port: a stretched glyph's own part of the atlas; empty for
    // one drawn pixel for pixel.
    @location(3) @interpolate(flat) within: vec4<f32>,
};

struct Params {
    screen_resolution: vec2<u32>,
    _pad: vec2<u32>,
};

@group(0) @binding(0)
var color_atlas_texture: texture_2d<f32>;

@group(0) @binding(1)
var mask_atlas_texture: texture_2d<f32>;

@group(0) @binding(2)
var atlas_sampler: sampler;

@group(0) @binding(3)
var smooth_sampler: sampler;

@group(1) @binding(0)
var<uniform> params: Params;

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    } else {
        return pow((c + 0.055) / 1.055, 2.4);
    }
}

@vertex
fn vs_main(in_vert: VertexInput) -> VertexOutput {
    let color = in_vert.color;

    let corner_position = vec2<f32>(
        f32(in_vert.vertex_idx & 1u),
        f32((in_vert.vertex_idx >> 1u) & 1u),
    );

    let uv = in_vert.uv + in_vert.dim * corner_position;
    let pos = in_vert.pos + in_vert.size * corner_position;

    var vert_output: VertexOutput;

    vert_output.position = vec4<f32>(
        2.0 * pos / vec2<f32>(params.screen_resolution) - 1.0,
        in_vert.depth,
        1.0,
    );

    vert_output.position.y *= -1.0;

    let content_type = in_vert.content_type_with_srgb & 0xffu;
    let stretched = (in_vert.content_type_with_srgb & 0xff00u) != 0u;
    let srgb = (in_vert.content_type_with_srgb & 0xffff0000u) >> 16u;

    switch srgb {
        case 0u: {
            vert_output.color = vec4<f32>(
                f32((color & 0x00ff0000u) >> 16u) / 255.0,
                f32((color & 0x0000ff00u) >> 8u) / 255.0,
                f32(color & 0x000000ffu) / 255.0,
                f32((color & 0xff000000u) >> 24u) / 255.0,
            );
        }
        case 1u: {
            vert_output.color = vec4<f32>(
                srgb_to_linear(f32((color & 0x00ff0000u) >> 16u) / 255.0),
                srgb_to_linear(f32((color & 0x0000ff00u) >> 8u) / 255.0),
                srgb_to_linear(f32(color & 0x000000ffu) / 255.0),
                f32((color & 0xff000000u) >> 24u) / 255.0,
            );
        }
        default: {}
    }

    var dim: vec2<u32> = vec2(0u);
    switch content_type {
        case 0u: {
            dim = textureDimensions(color_atlas_texture);
            break;
        }
        case 1u: {
            dim = textureDimensions(mask_atlas_texture);
            break;
        }
        default: {}
    }

    vert_output.content_type = content_type;

    vert_output.uv = uv / vec2<f32>(dim);
    vert_output.within = vec4<f32>(0.0);
    if stretched {
        // Never past the middle of its edge pixels, where its neighbours
        // in the atlas would show.
        let half = min(vec2<f32>(0.5), in_vert.dim / 2.0);
        vert_output.within = vec4<f32>(
            (in_vert.uv + half) / vec2<f32>(dim),
            (in_vert.uv + in_vert.dim - half) / vec2<f32>(dim),
        );
    }

    return vert_output;
}

@fragment
fn fs_main(in_frag: VertexOutput) -> @location(0) vec4<f32> {
    if in_frag.within.z > 0.0 {
        let uv = clamp(in_frag.uv, in_frag.within.xy, in_frag.within.zw);
        if in_frag.content_type == 0u {
            return textureSampleLevel(color_atlas_texture, smooth_sampler, uv, 0.0);
        }
        return vec4<f32>(in_frag.color.rgb, in_frag.color.a * textureSampleLevel(mask_atlas_texture, smooth_sampler, uv, 0.0).x);
    }

    switch in_frag.content_type {
        case 0u: {
            return textureSampleLevel(color_atlas_texture, atlas_sampler, in_frag.uv, 0.0);
        }
        case 1u: {
            return vec4<f32>(in_frag.color.rgb, in_frag.color.a * textureSampleLevel(mask_atlas_texture, atlas_sampler, in_frag.uv, 0.0).x);
        }
        default: {
            return vec4<f32>(0.0);
        }
    }
}
