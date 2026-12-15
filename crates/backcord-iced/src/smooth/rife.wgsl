// AI Smoothness on the GPU: RIFE v4.6 (Practical-RIFE,
// https://github.com/hzwer/Practical-RIFE, Copyright (c) 2021 hzwer, MIT
// licence; see THIRD_PARTY.md), the picture between two frames at a time
// between them, as compute passes.
//
// The frames come as two textures of their own size; the network runs over
// them padded at the right and bottom with their edge pixels, to a size
// each block divides (`padded`). Activations are storage buffers of vec4s,
// 4 channels each, a group's rows after another's. For each of the four
// blocks, at its scale (`down`):
//
// - `prep` makes its input: both frames warped by the flow so far, the
//   time, the mask and the flow, all shrunk to its scale bilinearly (the
//   first block: the frames and the time).
// - `conv_s2` twice (stride 2), `conv_s1` eight times (each added to its
//   input, as residual blocks are), each followed by a leaky ReLU, 0.2.
// - `deconv`: the 4 by 4 stride 2 transposed convolution to 24 channels,
//   spread 2 by 2 into 6 (pixel shuffle), at the block's scale.
// Each block's flow and mask stay at its scale (`bout_flow`, `bout_mask`);
// where a pass needs the flow at a pixel, it grows each block's there and
// adds them up (`found_at`), as the model adds them grown.
//
// Then `blend` warps both frames to the time by the flow and blends them by
// the mask's sigmoid, into the picture, measuring how far the two warped
// frames disagree and how far the flow goes; `choose` puts the nearer real
// frame in the picture's place where either is past its limit (a cut, or a
// flow it can't follow).
//
// Each pass's sizes and where its weights start are its own `Params`, at
// an offset of the uniform buffer. Weights: each 3 by 3 convolution, by
// group of 8 outputs, group of 4 inputs and tap, two matrices (outputs 0 to 3
// and 4 to 7 of the group) whose columns are the inputs; the transposed one,
// by group of 4 inputs and tap of 16, six matrices; each layer's bias after
// its matrices, a vector per 4 outputs.

struct Params {
    in_size: vec2<u32>,
    out_size: vec2<u32>,
    in_groups: u32,
    out_groups: u32,
    weights: u32,
    bias: u32,
    // The frames' size, and the size the network runs at.
    frame: vec2<u32>,
    padded: vec2<u32>,
    // How much smaller than the padded frame the block works.
    down: f32,
    // Where the picture is between the frames, 0 to 1.
    time: f32,
    // 1 for the first block; for a convolution, 1 where it's residual.
    first: u32,
    residual: u32,
    // The most the warped frames may disagree, on average (0 to 1), and the
    // most the flow may move a pixel on average, in pixels.
    most_error: f32,
    most_flow: f32,
    // The block a pass is of, and how much smaller than the model has it
    // every block works.
    block: u32,
    scale: u32,
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> wt: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> act_in: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> act_out: array<vec4<f32>>;
@group(0) @binding(4) var first_t: texture_2d<f32>;
@group(0) @binding(5) var second_t: texture_2d<f32>;
// Each block's flow and mask at its scale, one block's after another's.
@group(0) @binding(6) var<storage, read_write> bout_flow: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read_write> bout_mask: array<f32>;
@group(0) @binding(8) var picture: texture_storage_2d<rgba8unorm, write>;
// The sum of the warped frames' disagreement (in 1/256ths), of the flow's
// reach (pixels, each at most 255), the pixels counted, and 1 where the
// real frame was shown instead.
@group(0) @binding(9) var<storage, read_write> stats: array<atomic<u32>, 4>;

// How much smaller than the padded frame block `k` works.
fn down_of(k: u32) -> u32 {
    return (8u >> k) * p.scale;
}

// Where block `k`'s outputs start in `bout_flow` and `bout_mask`.
fn offset_of(k: u32) -> u32 {
    var at = 0u;
    for (var j = 0u; j < k; j++) {
        let small = p.padded / down_of(j);
        at += small.x * small.y;
    }
    return at;
}

fn leaky(v: vec4<f32>) -> vec4<f32> {
    return select(v * 0.2, v, v > vec4<f32>(0.0));
}

// A convolution's 8 outputs at `(x, y)`, group `og`: biased already;
// added to its input if residual; through the leaky ReLU.
fn store_conv(x: u32, y: u32, og: u32, a: vec4<f32>, c: vec4<f32>) {
    if (x >= p.out_size.x) {
        return;
    }
    let plane = p.out_size.x * p.out_size.y;
    let at = y * p.out_size.x + x;
    var lo = a;
    var hi = c;
    if (p.residual == 1u) {
        lo += act_in[og * 2u * plane + at];
        hi += act_in[(og * 2u + 1u) * plane + at];
    }
    act_out[og * 2u * plane + at] = leaky(lo);
    act_out[(og * 2u + 1u) * plane + at] = leaky(hi);
}

// A 3 by 3 convolution's 8 outputs over 8 pixels across, a workgroup of 8
// by 8 invocations, each 4 rows 8 apart (stride 1) or 2 (stride 2): for
// each group of 4 inputs, the pixels it reads and the weights it takes are
// read once into workgroup memory, and each weight once into registers for
// all of an invocation's pixels.
var<workgroup> weights: array<vec4<f32>, 72>;
var<workgroup> patch1: array<vec4<f32>, 340>;
var<workgroup> patch2: array<vec4<f32>, 561>;

@compute @workgroup_size(8, 8)
fn conv_s1(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    let tile = group.xy * vec2<u32>(8u, 32u);
    let x = tile.x + local.x;
    let og = group.z;
    let bias_a = wt[p.bias + og * 2u];
    let bias_c = wt[p.bias + og * 2u + 1u];
    var a0 = bias_a;
    var c0 = bias_c;
    var a1 = bias_a;
    var c1 = bias_c;
    var a2 = bias_a;
    var c2 = bias_c;
    var a3 = bias_a;
    var c3 = bias_c;
    let origin = vec2<i32>(tile * 1u) - vec2<i32>(1, 1);
    let base = local.y * 10u + local.x * 1u;
    for (var ig = 0u; ig < p.in_groups; ig++) {
        let plane = ig * p.in_size.y;
        for (var i = index; i < 340u; i += 64u) {
            let at = origin + vec2<i32>(i32(i % 10u), i32(i / 10u));
            var v = vec4<f32>(0.0);
            if (all(at >= vec2<i32>(0, 0)) && all(at < vec2<i32>(p.in_size))) {
                v = act_in[(plane + u32(at.y)) * p.in_size.x + u32(at.x)];
            }
            patch1[i] = v;
        }
        let w = p.weights + (og * p.in_groups + ig) * 72u;
        weights[index] = wt[w + index];
        if (index < 8u) {
            weights[64u + index] = wt[w + 64u + index];
        }
        workgroupBarrier();
        {
            let m = mat4x4<f32>(weights[0u], weights[1u], weights[2u], weights[3u]);
            let n = mat4x4<f32>(weights[4u], weights[5u], weights[6u], weights[7u]);
            let v0 = patch1[base + 0u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 80u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 160u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 240u];
            a3 += m * v3;
            c3 += n * v3;
        }
        {
            let m = mat4x4<f32>(weights[8u], weights[9u], weights[10u], weights[11u]);
            let n = mat4x4<f32>(weights[12u], weights[13u], weights[14u], weights[15u]);
            let v0 = patch1[base + 1u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 81u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 161u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 241u];
            a3 += m * v3;
            c3 += n * v3;
        }
        {
            let m = mat4x4<f32>(weights[16u], weights[17u], weights[18u], weights[19u]);
            let n = mat4x4<f32>(weights[20u], weights[21u], weights[22u], weights[23u]);
            let v0 = patch1[base + 2u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 82u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 162u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 242u];
            a3 += m * v3;
            c3 += n * v3;
        }
        {
            let m = mat4x4<f32>(weights[24u], weights[25u], weights[26u], weights[27u]);
            let n = mat4x4<f32>(weights[28u], weights[29u], weights[30u], weights[31u]);
            let v0 = patch1[base + 10u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 90u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 170u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 250u];
            a3 += m * v3;
            c3 += n * v3;
        }
        {
            let m = mat4x4<f32>(weights[32u], weights[33u], weights[34u], weights[35u]);
            let n = mat4x4<f32>(weights[36u], weights[37u], weights[38u], weights[39u]);
            let v0 = patch1[base + 11u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 91u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 171u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 251u];
            a3 += m * v3;
            c3 += n * v3;
        }
        {
            let m = mat4x4<f32>(weights[40u], weights[41u], weights[42u], weights[43u]);
            let n = mat4x4<f32>(weights[44u], weights[45u], weights[46u], weights[47u]);
            let v0 = patch1[base + 12u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 92u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 172u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 252u];
            a3 += m * v3;
            c3 += n * v3;
        }
        {
            let m = mat4x4<f32>(weights[48u], weights[49u], weights[50u], weights[51u]);
            let n = mat4x4<f32>(weights[52u], weights[53u], weights[54u], weights[55u]);
            let v0 = patch1[base + 20u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 100u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 180u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 260u];
            a3 += m * v3;
            c3 += n * v3;
        }
        {
            let m = mat4x4<f32>(weights[56u], weights[57u], weights[58u], weights[59u]);
            let n = mat4x4<f32>(weights[60u], weights[61u], weights[62u], weights[63u]);
            let v0 = patch1[base + 21u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 101u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 181u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 261u];
            a3 += m * v3;
            c3 += n * v3;
        }
        {
            let m = mat4x4<f32>(weights[64u], weights[65u], weights[66u], weights[67u]);
            let n = mat4x4<f32>(weights[68u], weights[69u], weights[70u], weights[71u]);
            let v0 = patch1[base + 22u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch1[base + 102u];
            a1 += m * v1;
            c1 += n * v1;
            let v2 = patch1[base + 182u];
            a2 += m * v2;
            c2 += n * v2;
            let v3 = patch1[base + 262u];
            a3 += m * v3;
            c3 += n * v3;
        }
        workgroupBarrier();
    }
    if (tile.y + local.y + 0u < p.out_size.y) {
        store_conv(x, tile.y + local.y + 0u, og, a0, c0);
    }
    if (tile.y + local.y + 8u < p.out_size.y) {
        store_conv(x, tile.y + local.y + 8u, og, a1, c1);
    }
    if (tile.y + local.y + 16u < p.out_size.y) {
        store_conv(x, tile.y + local.y + 16u, og, a2, c2);
    }
    if (tile.y + local.y + 24u < p.out_size.y) {
        store_conv(x, tile.y + local.y + 24u, og, a3, c3);
    }
}

// The same at stride 2.
@compute @workgroup_size(8, 8)
fn conv_s2(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    let tile = group.xy * vec2<u32>(8u, 16u);
    let x = tile.x + local.x;
    let og = group.z;
    let bias_a = wt[p.bias + og * 2u];
    let bias_c = wt[p.bias + og * 2u + 1u];
    var a0 = bias_a;
    var c0 = bias_c;
    var a1 = bias_a;
    var c1 = bias_c;
    let origin = vec2<i32>(tile * 2u) - vec2<i32>(1, 1);
    let base = local.y * 34u + local.x * 2u;
    for (var ig = 0u; ig < p.in_groups; ig++) {
        let plane = ig * p.in_size.y;
        for (var i = index; i < 561u; i += 64u) {
            let at = origin + vec2<i32>(i32(i % 17u), i32(i / 17u));
            var v = vec4<f32>(0.0);
            if (all(at >= vec2<i32>(0, 0)) && all(at < vec2<i32>(p.in_size))) {
                v = act_in[(plane + u32(at.y)) * p.in_size.x + u32(at.x)];
            }
            patch2[i] = v;
        }
        let w = p.weights + (og * p.in_groups + ig) * 72u;
        weights[index] = wt[w + index];
        if (index < 8u) {
            weights[64u + index] = wt[w + 64u + index];
        }
        workgroupBarrier();
        {
            let m = mat4x4<f32>(weights[0u], weights[1u], weights[2u], weights[3u]);
            let n = mat4x4<f32>(weights[4u], weights[5u], weights[6u], weights[7u]);
            let v0 = patch2[base + 0u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 272u];
            a1 += m * v1;
            c1 += n * v1;
        }
        {
            let m = mat4x4<f32>(weights[8u], weights[9u], weights[10u], weights[11u]);
            let n = mat4x4<f32>(weights[12u], weights[13u], weights[14u], weights[15u]);
            let v0 = patch2[base + 1u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 273u];
            a1 += m * v1;
            c1 += n * v1;
        }
        {
            let m = mat4x4<f32>(weights[16u], weights[17u], weights[18u], weights[19u]);
            let n = mat4x4<f32>(weights[20u], weights[21u], weights[22u], weights[23u]);
            let v0 = patch2[base + 2u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 274u];
            a1 += m * v1;
            c1 += n * v1;
        }
        {
            let m = mat4x4<f32>(weights[24u], weights[25u], weights[26u], weights[27u]);
            let n = mat4x4<f32>(weights[28u], weights[29u], weights[30u], weights[31u]);
            let v0 = patch2[base + 17u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 289u];
            a1 += m * v1;
            c1 += n * v1;
        }
        {
            let m = mat4x4<f32>(weights[32u], weights[33u], weights[34u], weights[35u]);
            let n = mat4x4<f32>(weights[36u], weights[37u], weights[38u], weights[39u]);
            let v0 = patch2[base + 18u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 290u];
            a1 += m * v1;
            c1 += n * v1;
        }
        {
            let m = mat4x4<f32>(weights[40u], weights[41u], weights[42u], weights[43u]);
            let n = mat4x4<f32>(weights[44u], weights[45u], weights[46u], weights[47u]);
            let v0 = patch2[base + 19u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 291u];
            a1 += m * v1;
            c1 += n * v1;
        }
        {
            let m = mat4x4<f32>(weights[48u], weights[49u], weights[50u], weights[51u]);
            let n = mat4x4<f32>(weights[52u], weights[53u], weights[54u], weights[55u]);
            let v0 = patch2[base + 34u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 306u];
            a1 += m * v1;
            c1 += n * v1;
        }
        {
            let m = mat4x4<f32>(weights[56u], weights[57u], weights[58u], weights[59u]);
            let n = mat4x4<f32>(weights[60u], weights[61u], weights[62u], weights[63u]);
            let v0 = patch2[base + 35u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 307u];
            a1 += m * v1;
            c1 += n * v1;
        }
        {
            let m = mat4x4<f32>(weights[64u], weights[65u], weights[66u], weights[67u]);
            let n = mat4x4<f32>(weights[68u], weights[69u], weights[70u], weights[71u]);
            let v0 = patch2[base + 36u];
            a0 += m * v0;
            c0 += n * v0;
            let v1 = patch2[base + 308u];
            a1 += m * v1;
            c1 += n * v1;
        }
        workgroupBarrier();
    }
    if (tile.y + local.y + 0u < p.out_size.y) {
        store_conv(x, tile.y + local.y + 0u, og, a0, c0);
    }
    if (tile.y + local.y + 8u < p.out_size.y) {
        store_conv(x, tile.y + local.y + 8u, og, a1, c1);
    }
}

// The transposed convolution and pixel shuffle ending a block: each
// invocation one pixel of the transposed convolution's (twice the input's
// size), its 24 outputs written as 6 channels over 2 by 2 pixels.
@compute @workgroup_size(8, 8)
fn deconv(@builtin(global_invocation_id) id: vec3<u32>) {
    let X = id.x;
    let Y = id.y;
    let size = p.in_size * 2u;
    if (X >= size.x || Y >= size.y) {
        return;
    }
    var a0 = wt[p.bias];
    var a1 = wt[p.bias + 1u];
    var a2 = wt[p.bias + 2u];
    var a3 = wt[p.bias + 3u];
    var a4 = wt[p.bias + 4u];
    var a5 = wt[p.bias + 5u];
    // The taps that reach this pixel: rows (Y + 1 - ky) / 2 for the two ky
    // of its parity, columns the same.
    let ky0 = (Y + 1u) & 1u;
    let kx0 = (X + 1u) & 1u;
    let iy0 = i32(Y + 1u - ky0) / 2;
    let ix0 = i32(X + 1u - kx0) / 2;
    for (var ig = 0u; ig < p.in_groups; ig++) {
        {
            let iy = iy0 - 0;
            let ix = ix0 - 0;
            let ky = ky0 + 0u;
            let kx = kx0 + 0u;
            if (iy >= 0 && iy < i32(p.in_size.y) && ix >= 0 && ix < i32(p.in_size.x)) {
                let v = act_in[(ig * p.in_size.y + u32(iy)) * p.in_size.x + u32(ix)];
                let k = p.weights + ((ig * 16u + ky * 4u + kx) * 6u) * 4u;
                a0 += mat4x4<f32>(wt[k + 0u], wt[k + 1u], wt[k + 2u], wt[k + 3u]) * v;
                a1 += mat4x4<f32>(wt[k + 4u], wt[k + 5u], wt[k + 6u], wt[k + 7u]) * v;
                a2 += mat4x4<f32>(wt[k + 8u], wt[k + 9u], wt[k + 10u], wt[k + 11u]) * v;
                a3 += mat4x4<f32>(wt[k + 12u], wt[k + 13u], wt[k + 14u], wt[k + 15u]) * v;
                a4 += mat4x4<f32>(wt[k + 16u], wt[k + 17u], wt[k + 18u], wt[k + 19u]) * v;
                a5 += mat4x4<f32>(wt[k + 20u], wt[k + 21u], wt[k + 22u], wt[k + 23u]) * v;
            }
        }
        {
            let iy = iy0 - 0;
            let ix = ix0 - 1;
            let ky = ky0 + 0u;
            let kx = kx0 + 2u;
            if (iy >= 0 && iy < i32(p.in_size.y) && ix >= 0 && ix < i32(p.in_size.x)) {
                let v = act_in[(ig * p.in_size.y + u32(iy)) * p.in_size.x + u32(ix)];
                let k = p.weights + ((ig * 16u + ky * 4u + kx) * 6u) * 4u;
                a0 += mat4x4<f32>(wt[k + 0u], wt[k + 1u], wt[k + 2u], wt[k + 3u]) * v;
                a1 += mat4x4<f32>(wt[k + 4u], wt[k + 5u], wt[k + 6u], wt[k + 7u]) * v;
                a2 += mat4x4<f32>(wt[k + 8u], wt[k + 9u], wt[k + 10u], wt[k + 11u]) * v;
                a3 += mat4x4<f32>(wt[k + 12u], wt[k + 13u], wt[k + 14u], wt[k + 15u]) * v;
                a4 += mat4x4<f32>(wt[k + 16u], wt[k + 17u], wt[k + 18u], wt[k + 19u]) * v;
                a5 += mat4x4<f32>(wt[k + 20u], wt[k + 21u], wt[k + 22u], wt[k + 23u]) * v;
            }
        }
        {
            let iy = iy0 - 1;
            let ix = ix0 - 0;
            let ky = ky0 + 2u;
            let kx = kx0 + 0u;
            if (iy >= 0 && iy < i32(p.in_size.y) && ix >= 0 && ix < i32(p.in_size.x)) {
                let v = act_in[(ig * p.in_size.y + u32(iy)) * p.in_size.x + u32(ix)];
                let k = p.weights + ((ig * 16u + ky * 4u + kx) * 6u) * 4u;
                a0 += mat4x4<f32>(wt[k + 0u], wt[k + 1u], wt[k + 2u], wt[k + 3u]) * v;
                a1 += mat4x4<f32>(wt[k + 4u], wt[k + 5u], wt[k + 6u], wt[k + 7u]) * v;
                a2 += mat4x4<f32>(wt[k + 8u], wt[k + 9u], wt[k + 10u], wt[k + 11u]) * v;
                a3 += mat4x4<f32>(wt[k + 12u], wt[k + 13u], wt[k + 14u], wt[k + 15u]) * v;
                a4 += mat4x4<f32>(wt[k + 16u], wt[k + 17u], wt[k + 18u], wt[k + 19u]) * v;
                a5 += mat4x4<f32>(wt[k + 20u], wt[k + 21u], wt[k + 22u], wt[k + 23u]) * v;
            }
        }
        {
            let iy = iy0 - 1;
            let ix = ix0 - 1;
            let ky = ky0 + 2u;
            let kx = kx0 + 2u;
            if (iy >= 0 && iy < i32(p.in_size.y) && ix >= 0 && ix < i32(p.in_size.x)) {
                let v = act_in[(ig * p.in_size.y + u32(iy)) * p.in_size.x + u32(ix)];
                let k = p.weights + ((ig * 16u + ky * 4u + kx) * 6u) * 4u;
                a0 += mat4x4<f32>(wt[k + 0u], wt[k + 1u], wt[k + 2u], wt[k + 3u]) * v;
                a1 += mat4x4<f32>(wt[k + 4u], wt[k + 5u], wt[k + 6u], wt[k + 7u]) * v;
                a2 += mat4x4<f32>(wt[k + 8u], wt[k + 9u], wt[k + 10u], wt[k + 11u]) * v;
                a3 += mat4x4<f32>(wt[k + 12u], wt[k + 13u], wt[k + 14u], wt[k + 15u]) * v;
                a4 += mat4x4<f32>(wt[k + 16u], wt[k + 17u], wt[k + 18u], wt[k + 19u]) * v;
                a5 += mat4x4<f32>(wt[k + 20u], wt[k + 21u], wt[k + 22u], wt[k + 23u]) * v;
            }
        }
    }
    // Pixel shuffle: output 4c + 2i + j is channel c at (2X + j, 2Y + i).
    let width = size.x * 2u;
    let out = offset_of(p.block);
    for (var i = 0u; i < 2u; i++) {
        for (var j = 0u; j < 2u; j++) {
            let s = i * 2u + j;
            let at = out + (Y * 2u + i) * width + X * 2u + j;
            bout_flow[at] = vec4<f32>(a0[s], a1[s], a2[s], a3[s]);
            bout_mask[at] = a4[s];
        }
    }
}

// A frame's pixel at `at` of the padded frame: past its edge, its edge's.
fn frame_at(t: texture_2d<f32>, at: vec2<i32>) -> vec3<f32> {
    let last = vec2<i32>(p.frame) - vec2<i32>(1, 1);
    return textureLoad(t, clamp(at, vec2<i32>(0, 0), last), 0).rgb;
}

// A frame sampled bilinearly at `at` (pixels), within the padded frame.
fn sample(t: texture_2d<f32>, at: vec2<f32>) -> vec3<f32> {
    let last = vec2<f32>(p.padded) - vec2<f32>(1.0);
    let s = clamp(at, vec2<f32>(0.0), last);
    let a = vec2<i32>(floor(s));
    let b = min(a + vec2<i32>(1, 1), vec2<i32>(p.padded) - vec2<i32>(1, 1));
    let f = s - vec2<f32>(a);
    let top = mix(frame_at(t, a), frame_at(t, vec2<i32>(b.x, a.y)), f.x);
    let bottom = mix(frame_at(t, vec2<i32>(a.x, b.y)), frame_at(t, b), f.x);
    return mix(top, bottom, f.y);
}

// The bilinear taps (as the resampling's, corners not aligned) of a pixel
// `at` of a picture `down` times smaller than one of `size`, in that
// one: the first, the second, and the second's weight.
struct Taps {
    a: vec2<u32>,
    b: vec2<u32>,
    f: vec2<f32>,
};

fn taps(at: vec2<u32>, down: f32, size: vec2<u32>) -> Taps {
    let s = max((vec2<f32>(at) + vec2<f32>(0.5)) * down - vec2<f32>(0.5), vec2<f32>(0.0));
    let a = min(vec2<u32>(floor(s)), size - vec2<u32>(1u, 1u));
    let b = min(a + vec2<u32>(1u, 1u), size - vec2<u32>(1u, 1u));
    return Taps(a, b, s - vec2<f32>(a));
}

// What `prep` takes at a pixel `q` of the padded frame: both frames
// warped by the flow there, and the mask.
struct Warped {
    first: vec3<f32>,
    second: vec3<f32>,
    mask: f32,
    flow: vec4<f32>,
};

// The flow and mask at a pixel `q` of the padded frame, as the first
// `blocks` blocks found them: each block's grown to the padded frame
// bilinearly, its flow times its scale, added up.
struct Found {
    flow: vec4<f32>,
    mask: f32,
};

fn found_at(q: vec2<u32>, blocks: u32) -> Found {
    var f = vec4<f32>(0.0);
    var m = 0.0;
    var start = 0u;
    for (var k = 0u; k < blocks; k++) {
        let down = down_of(k);
        let small = p.padded / down;
        let t = taps(q, 1.0 / f32(down), small);
        let i00 = start + t.a.y * small.x + t.a.x;
        let i01 = start + t.a.y * small.x + t.b.x;
        let i10 = start + t.b.y * small.x + t.a.x;
        let i11 = start + t.b.y * small.x + t.b.x;
        f += mix(mix(bout_flow[i00], bout_flow[i01], t.f.x), mix(bout_flow[i10], bout_flow[i11], t.f.x), t.f.y) * f32(down);
        m += mix(mix(bout_mask[i00], bout_mask[i01], t.f.x), mix(bout_mask[i10], bout_mask[i11], t.f.x), t.f.y);
        start += small.x * small.y;
    }
    return Found(f, m);
}

fn warped_at(q: vec2<u32>, blocks: u32) -> Warped {
    let found = found_at(q, blocks);
    let here = vec2<f32>(q);
    return Warped(sample(first_t, here + found.flow.xy), sample(second_t, here + found.flow.zw), found.mask, found.flow);
}

fn frames_at(q: vec2<u32>) -> Warped {
    let at = vec2<i32>(q);
    return Warped(frame_at(first_t, at), frame_at(second_t, at), 0.0, vec4<f32>(0.0));
}

// A block's input at its scale, into `act_out`: 12 channels (the first
// block 7, then nothing): first frame warped (3), second warped (3), time,
// mask, flow over the scale (4).
@compute @workgroup_size(8, 8)
fn prep(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= p.out_size)) {
        return;
    }
    let t = taps(id.xy, p.down, p.padded);
    var w: array<Warped, 4>;
    if (p.first == 1u) {
        w = array<Warped, 4>(frames_at(t.a), frames_at(vec2<u32>(t.b.x, t.a.y)), frames_at(vec2<u32>(t.a.x, t.b.y)), frames_at(t.b));
    } else {
        let k = p.block;
        w = array<Warped, 4>(warped_at(t.a, k), warped_at(vec2<u32>(t.b.x, t.a.y), k), warped_at(vec2<u32>(t.a.x, t.b.y), k), warped_at(t.b, k));
    }
    let first = mix(mix(w[0].first, w[1].first, t.f.x), mix(w[2].first, w[3].first, t.f.x), t.f.y);
    let second = mix(mix(w[0].second, w[1].second, t.f.x), mix(w[2].second, w[3].second, t.f.x), t.f.y);
    let m = mix(mix(w[0].mask, w[1].mask, t.f.x), mix(w[2].mask, w[3].mask, t.f.x), t.f.y);
    let f = mix(mix(w[0].flow, w[1].flow, t.f.x), mix(w[2].flow, w[3].flow, t.f.x), t.f.y) / p.down;
    let plane = p.out_size.x * p.out_size.y;
    let at = id.y * p.out_size.x + id.x;
    act_out[at] = vec4<f32>(first, second.x);
    if (p.first == 1u) {
        act_out[plane + at] = vec4<f32>(second.yz, p.time, 0.0);
    } else {
        act_out[plane + at] = vec4<f32>(second.yz, p.time, m);
        act_out[2u * plane + at] = f;
    }
}

var<workgroup> error_sum: atomic<u32>;
var<workgroup> reach_sum: atomic<u32>;
var<workgroup> count_sum: atomic<u32>;

// The picture: both frames warped to the time by the flow, blended by the
// mask's sigmoid; with how far they disagree and the flow reaches, summed.
@compute @workgroup_size(8, 8)
fn blend(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    if (index == 0u) {
        atomicStore(&error_sum, 0u);
        atomicStore(&reach_sum, 0u);
        atomicStore(&count_sum, 0u);
    }
    workgroupBarrier();
    let inside = all(id.xy < p.frame);
    if (inside) {
        let w = warped_at(id.xy, 4u);
        let m = 1.0 / (1.0 + exp(-w.mask));
        let rgb = w.first * m + w.second * (1.0 - m);
        textureStore(picture, vec2<i32>(id.xy), vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0));
        let d = abs(w.first - w.second);
        let error = (d.x + d.y + d.z) / 3.0;
        let reach = max(length(w.flow.xy), length(w.flow.zw));
        atomicAdd(&error_sum, u32(error * 256.0));
        atomicAdd(&reach_sum, u32(min(reach, 255.0)));
        atomicAdd(&count_sum, 1u);
    }
    workgroupBarrier();
    if (index == 0u) {
        atomicAdd(&stats[0], atomicLoad(&error_sum));
        atomicAdd(&stats[1], atomicLoad(&reach_sum));
        atomicAdd(&stats[2], atomicLoad(&count_sum));
    }
}

// Where the warped frames disagree, or the flow reaches, past the limits,
// the nearer real frame in the picture's place.
@compute @workgroup_size(8, 8)
fn choose(@builtin(global_invocation_id) id: vec3<u32>) {
    let count = f32(max(atomicLoad(&stats[2]), 1u));
    let error = f32(atomicLoad(&stats[0])) / 256.0 / count;
    let reach = f32(atomicLoad(&stats[1])) / count;
    if ((error <= p.most_error && reach <= p.most_flow) || any(id.xy >= p.frame)) {
        return;
    }
    if (all(id.xy == vec2<u32>(0u, 0u))) {
        atomicStore(&stats[3], 1u);
    }
    let at = vec2<i32>(id.xy);
    var rgb = frame_at(first_t, at);
    if (p.time >= 0.5) {
        rgb = frame_at(second_t, at);
    }
    textureStore(picture, at, vec4<f32>(rgb, 1.0));
}
