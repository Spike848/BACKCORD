// AI Upscale on the GPU: ArtCNN C4F16 (https://github.com/Artoriuz/ArtCNN,
// Copyright (c) 2024 João Chrisóstomo, MIT licence; see THIRD_PARTY.md), a
// small convolutional network trained to double a picture's luma, run as
// compute passes over a frame already deblocked by `fsr.wgsl`.
//
// The network is seven 3 by 3 convolutions over the frame's luma (BT.709):
// the first to 16 channels, four more of 16 each followed by a ReLU, a
// fifth of 16 with the first's output added back (its one skip), and the
// last to 4, which become the 2 by 2 pixels each frame pixel is grown to
// (depth to space). Each pass is a dispatch over the frame's pixels, 16 by
// 8 a workgroup, which reads its pixels and their ring of neighbours once
// into workgroup memory. Between passes the 16 channels are kept as half
// floats, 32 bytes a pixel, in two textures of 4 layers in turn. Past the
// frame's edge a pass reads its nearest pixel. The skip's first convolution
// is made again where it's added, from the luma, rather than kept in a
// third texture.
//
// Colour doesn't go through the network: the last pass takes the frame
// grown bilinearly and moves each pixel's luma to the network's, by the
// strength asked (0 the bilinear picture, 1 the network's luma).

struct Dims {
    // The frame's size in pixels.
    size: vec2<u32>,
    // How far from the bilinear picture's luma to the network's, 0 to 1.
    strength: f32,
    pad: f32,
};

// One convolution: for each of its 9 taps (row by row), each group of 4
// outputs by each group of 4 inputs, a matrix whose columns are the inputs
// and rows the outputs, at (tap * output groups + output group) * input
// groups + input group; then its bias, 4 outputs a vector.
struct Layer {
    w: array<mat4x4<f32>, 144>,
    b: array<vec4<f32>, 4>,
};

@group(0) @binding(0) var<uniform> dims: Dims;
@group(0) @binding(1) var frame_t: texture_2d<f32>;
@group(0) @binding(2) var frame_s: sampler;
@group(0) @binding(3) var src: texture_2d_array<f32>;
@group(0) @binding(4) var dst: texture_storage_2d_array<rgba16float, write>;
@group(0) @binding(5) var out_t: texture_storage_2d<rgba8unorm, write>;
@group(1) @binding(0) var<uniform> layer: Layer;
@group(1) @binding(1) var<uniform> first: Layer;

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const WG: vec2<u32> = vec2<u32>(16u, 8u);
const THREADS: u32 = 128u;
// The workgroup's pixels and their ring: 18 by 10.
const TILE_W: u32 = 18u;
const TILE: u32 = 180u;

var<workgroup> tile: array<array<vec4<f32>, 4>, 180>;

fn luma_at(at: vec2<i32>) -> f32 {
    let last = vec2<i32>(dims.size) - vec2<i32>(1, 1);
    return dot(textureLoad(frame_t, clamp(at, vec2<i32>(0, 0), last), 0).rgb, LUMA);
}

// One tap `t` of the first convolution over the luma `l`, added to `a`
// (spelled out as [`tap`]'s).
fn first_tap(a: ptr<function, array<vec4<f32>, 4>>, l: f32, t: u32) {
    let m = t * 4u;
    (*a)[0] += first.w[m][0] * l;
    (*a)[1] += first.w[m + 1u][0] * l;
    (*a)[2] += first.w[m + 2u][0] * l;
    (*a)[3] += first.w[m + 3u][0] * l;
}

// The first convolution's 16 channels at `at`, from the luma around it.
fn first_layer(at: vec2<i32>) -> array<vec4<f32>, 4> {
    var a = array<vec4<f32>, 4>(first.b[0], first.b[1], first.b[2], first.b[3]);
    first_tap(&a, luma_at(at + vec2<i32>(-1, -1)), 0u);
    first_tap(&a, luma_at(at + vec2<i32>(0, -1)), 1u);
    first_tap(&a, luma_at(at + vec2<i32>(1, -1)), 2u);
    first_tap(&a, luma_at(at + vec2<i32>(-1, 0)), 3u);
    first_tap(&a, luma_at(at), 4u);
    first_tap(&a, luma_at(at + vec2<i32>(1, 0)), 5u);
    first_tap(&a, luma_at(at + vec2<i32>(-1, 1)), 6u);
    first_tap(&a, luma_at(at + vec2<i32>(0, 1)), 7u);
    first_tap(&a, luma_at(at + vec2<i32>(1, 1)), 8u);
    return a;
}

fn store(at: vec2<u32>, v: array<vec4<f32>, 4>) {
    textureStore(dst, at, 0, v[0]);
    textureStore(dst, at, 1, v[1]);
    textureStore(dst, at, 2, v[2]);
    textureStore(dst, at, 3, v[3]);
}

// The workgroup's pixels of `src` and their ring into `tile`, for all its
// threads, whether or not their pixel is in the frame.
fn load_tile(group: vec2<u32>, index: u32) {
    let origin = vec2<i32>(group * WG) - vec2<i32>(1, 1);
    let last = vec2<i32>(dims.size) - vec2<i32>(1, 1);
    for (var i = index; i < TILE; i += THREADS) {
        let at = clamp(origin + vec2<i32>(i32(i % TILE_W), i32(i / TILE_W)), vec2<i32>(0, 0), last);
        tile[i] = array<vec4<f32>, 4>(
            textureLoad(src, at, 0, 0),
            textureLoad(src, at, 1, 0),
            textureLoad(src, at, 2, 0),
            textureLoad(src, at, 3, 0),
        );
    }
    workgroupBarrier();
}

// One tap `t` of a 16 to 16 convolution over `v`, added to `a`. Called
// with each tap spelled out, so that once inlined every weight's place in
// the uniform is a constant the GPU's compiler can read it from directly.
fn tap(a: ptr<function, array<vec4<f32>, 4>>, v: array<vec4<f32>, 4>, t: u32) {
    let m = t * 16u;
    (*a)[0] += layer.w[m] * v[0] + layer.w[m + 1u] * v[1] + layer.w[m + 2u] * v[2] + layer.w[m + 3u] * v[3];
    (*a)[1] += layer.w[m + 4u] * v[0] + layer.w[m + 5u] * v[1] + layer.w[m + 6u] * v[2] + layer.w[m + 7u] * v[3];
    (*a)[2] += layer.w[m + 8u] * v[0] + layer.w[m + 9u] * v[1] + layer.w[m + 10u] * v[2] + layer.w[m + 11u] * v[3];
    (*a)[3] += layer.w[m + 12u] * v[0] + layer.w[m + 13u] * v[1] + layer.w[m + 14u] * v[2] + layer.w[m + 15u] * v[3];
}

// A 16 to 16 convolution at the thread's pixel, from `tile`.
fn conv(local: vec2<u32>) -> array<vec4<f32>, 4> {
    var a = array<vec4<f32>, 4>(layer.b[0], layer.b[1], layer.b[2], layer.b[3]);
    let at = local.y * TILE_W + local.x;
    tap(&a, tile[at], 0u);
    tap(&a, tile[at + 1u], 1u);
    tap(&a, tile[at + 2u], 2u);
    tap(&a, tile[at + TILE_W], 3u);
    tap(&a, tile[at + TILE_W + 1u], 4u);
    tap(&a, tile[at + TILE_W + 2u], 5u);
    tap(&a, tile[at + 2u * TILE_W], 6u);
    tap(&a, tile[at + 2u * TILE_W + 1u], 7u);
    tap(&a, tile[at + 2u * TILE_W + 2u], 8u);
    return a;
}

// The first convolution, from the frame's luma, into `dst`.
@compute @workgroup_size(16, 8)
fn conv_in(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= dims.size)) {
        return;
    }
    store(id.xy, first_layer(vec2<i32>(id.xy)));
}

// One of the four convolutions with a ReLU, `src` into `dst`.
@compute @workgroup_size(16, 8)
fn conv_relu(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    load_tile(group.xy, index);
    if (any(id.xy >= dims.size)) {
        return;
    }
    let a = conv(local.xy);
    let zero = vec4<f32>(0.0);
    store(id.xy, array<vec4<f32>, 4>(max(a[0], zero), max(a[1], zero), max(a[2], zero), max(a[3], zero)));
}

// The fifth convolution with the first's output added back.
@compute @workgroup_size(16, 8)
fn conv_skip(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    load_tile(group.xy, index);
    if (any(id.xy >= dims.size)) {
        return;
    }
    let a = conv(local.xy);
    let f = first_layer(vec2<i32>(id.xy));
    store(id.xy, array<vec4<f32>, 4>(a[0] + f[0], a[1] + f[1], a[2] + f[2], a[3] + f[3]));
}

// One tap `t` of the last convolution, 16 channels to 4, added to `o`
// (spelled out as [`tap`]'s).
fn out_tap(o: ptr<function, vec4<f32>>, v: array<vec4<f32>, 4>, t: u32) {
    let m = t * 4u;
    *o += layer.w[m] * v[0] + layer.w[m + 1u] * v[1] + layer.w[m + 2u] * v[2] + layer.w[m + 3u] * v[3];
}

// The last convolution, to the 2 by 2 pixels' luma, and the picture at
// twice the frame's size: its colour bilinearly, its luma the network's.
@compute @workgroup_size(16, 8)
fn conv_out(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    load_tile(group.xy, index);
    if (any(id.xy >= dims.size)) {
        return;
    }
    var o = layer.b[0];
    let at = local.y * TILE_W + local.x;
    out_tap(&o, tile[at], 0u);
    out_tap(&o, tile[at + 1u], 1u);
    out_tap(&o, tile[at + 2u], 2u);
    out_tap(&o, tile[at + TILE_W], 3u);
    out_tap(&o, tile[at + TILE_W + 1u], 4u);
    out_tap(&o, tile[at + TILE_W + 2u], 5u);
    out_tap(&o, tile[at + 2u * TILE_W], 6u);
    out_tap(&o, tile[at + 2u * TILE_W + 1u], 7u);
    out_tap(&o, tile[at + 2u * TILE_W + 2u], 8u);
    o = clamp(o, vec4<f32>(0.0), vec4<f32>(1.0));
    let twice = vec2<f32>(dims.size * 2u);
    for (var k = 0u; k < 4u; k++) {
        // Depth to space: output k is the pixel k % 2 across, k / 2 down.
        let p = id.xy * 2u + vec2<u32>(k % 2u, k / 2u);
        let rgb = textureSampleLevel(frame_t, frame_s, (vec2<f32>(p) + vec2<f32>(0.5)) / twice, 0.0).rgb;
        let base = dot(rgb, LUMA);
        let y = mix(base, o[k], dims.strength);
        textureStore(out_t, vec2<i32>(p), vec4<f32>(clamp(rgb + (y - base), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0));
    }
}
