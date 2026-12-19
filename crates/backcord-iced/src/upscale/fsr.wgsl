// Upscale on the GPU: AMD FidelityFX Super Resolution 1.0's two passes,
// EASU (edge adaptive spatial upsampling) and RCAS (robust contrast
// adaptive sharpening), ported to WGSL from `ffx_fsr1.h` (FidelityFX SDK,
// Copyright (c) 2021 Advanced Micro Devices, Inc., MIT licence; see
// THIRD_PARTY.md), with a light deblocking pass before EASU, which would
// otherwise grow a compressed video's blocks with its edges.
//
// Every pass draws one triangle over its target: `deblock` and `easu`
// into textures of their own, `present` into the window.

struct U {
    // The picture's place and size in the window, in its pixels.
    picture: vec4<f32>,
    // The tile its corners are cut round at, in the window's pixels.
    tile: vec4<f32>,
    // The corners' radius, the opacity, the sharpness (0 to 2: RCAS's to 1,
    // clarity past it), and 1
    // while `present` reads EASU's picture, 0 while it reads the frame.
    misc: vec4<f32>,
    // EASU's target's size.
    easu: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var picture_t: texture_2d<f32>;
@group(0) @binding(2) var smooth_s: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn load(at: vec2<i32>) -> vec3<f32> {
    let last = vec2<i32>(textureDimensions(picture_t)) - vec2<i32>(1, 1);
    return textureLoad(picture_t, clamp(at, vec2<i32>(0, 0), last), 0).rgb;
}

// FSR's luma, times two: half blue, half red, all green.
fn luma(c: vec3<f32>) -> f32 {
    return c.b * 0.5 + (c.r * 0.5 + c.g);
}

// ---------------------------------------------------------------------------
// Deblocking: a 3 by 3 bilateral filter. Neighbours close in colour to the
// pixel (a block's step, mosquito noise) are averaged in; those far from it
// (a real edge) aren't.

// 1 / (2 sigma^2), sigma about 7 of 255 levels per channel: blocks' steps
// and mosquito noise are that faint; at 12 skin, hair and grass were
// averaged away too, and the picture grown looked no sharper than before.
const DEBLOCK_RANGE: f32 = 330.0;

@fragment
fn deblock(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(floor(pos.xy));
    let c = load(at);
    var sum = c;
    var weight = 1.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            if (x == 0 && y == 0) {
                continue;
            }
            let s = load(at + vec2<i32>(x, y));
            let d = s - c;
            let near = select(0.5, 0.3, x != 0 && y != 0);
            let w = near * exp(-dot(d, d) * (DEBLOCK_RANGE / 3.0));
            sum += s * w;
            weight += w;
        }
    }
    return vec4<f32>(sum / weight, 1.0);
}

// ---------------------------------------------------------------------------
// EASU, from FsrEasuF: a 12-tap lanczos-like kernel, turned and stretched
// along the local edge, its result kept within the 4 nearest pixels.
//
//    b c
//  e f g h
//  i j k l
//    n o

fn easu_set(
    dir: ptr<function, vec2<f32>>,
    len: ptr<function, f32>,
    w: f32,
    la: f32,
    lb: f32,
    lc: f32,
    ld: f32,
    le: f32,
) {
    // The '+' around c: a above, b left, d right, e below.
    let dc = ld - lc;
    let cb = lc - lb;
    var len_x = max(abs(dc), abs(cb));
    len_x = 1.0 / max(len_x, 1.0 / 32768.0);
    let dir_x = ld - lb;
    len_x = clamp(abs(dir_x) * len_x, 0.0, 1.0);
    len_x *= len_x;
    let ec = le - lc;
    let ca = lc - la;
    var len_y = max(abs(ec), abs(ca));
    len_y = 1.0 / max(len_y, 1.0 / 32768.0);
    let dir_y = le - la;
    len_y = clamp(abs(dir_y) * len_y, 0.0, 1.0);
    len_y *= len_y;
    *dir += vec2<f32>(dir_x, dir_y) * w;
    *len += (len_x + len_y) * w;
}

fn easu_tap(
    acc: ptr<function, vec3<f32>>,
    total: ptr<function, f32>,
    off: vec2<f32>,
    dir: vec2<f32>,
    len: vec2<f32>,
    lob: f32,
    clp: f32,
    c: vec3<f32>,
) {
    // Turned to the edge, then stretched.
    var v = vec2<f32>(off.x * dir.x + off.y * dir.y, off.x * -dir.y + off.y * dir.x);
    v *= len;
    // Limited to the window: at a corner, two taps easily fall outside.
    let d2 = min(dot(v, v), clp);
    // Lanczos 2, approximated with no sin, rcp or sqrt:
    // (25/16 * (2/5 * x^2 - 1)^2 - (25/16 - 1)) * (lob * x^2 - 1)^2
    var wb = 2.0 / 5.0 * d2 - 1.0;
    var wa = lob * d2 - 1.0;
    wb *= wb;
    wa *= wa;
    wb = 25.0 / 16.0 * wb - (25.0 / 16.0 - 1.0);
    let w = wb * wa;
    *acc += c * w;
    *total += w;
}

@fragment
fn easu(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let from_size = vec2<f32>(textureDimensions(picture_t));
    let scale = from_size / u.easu.xy;
    // Where the output pixel falls in the frame, from 'f'.
    let full = floor(pos.xy) * scale + (0.5 * scale - vec2<f32>(0.5, 0.5));
    let fp = floor(full);
    let pp = full - fp;
    let at = vec2<i32>(fp);
    let b = load(at + vec2<i32>(0, -1));
    let c = load(at + vec2<i32>(1, -1));
    let e = load(at + vec2<i32>(-1, 0));
    let f = load(at);
    let g = load(at + vec2<i32>(1, 0));
    let h = load(at + vec2<i32>(2, 0));
    let i = load(at + vec2<i32>(-1, 1));
    let j = load(at + vec2<i32>(0, 1));
    let k = load(at + vec2<i32>(1, 1));
    let l = load(at + vec2<i32>(2, 1));
    let n = load(at + vec2<i32>(0, 2));
    let o = load(at + vec2<i32>(1, 2));
    let bl = luma(b);
    let cl = luma(c);
    let el = luma(e);
    let fl = luma(f);
    let gl = luma(g);
    let hl = luma(h);
    let il = luma(i);
    let jl = luma(j);
    let kl = luma(k);
    let ll = luma(l);
    let nl = luma(n);
    let ol = luma(o);
    // The edge's direction and length, bilinearly from f, g, j and k.
    var dir = vec2<f32>(0.0, 0.0);
    var len = 0.0;
    easu_set(&dir, &len, (1.0 - pp.x) * (1.0 - pp.y), bl, el, fl, gl, jl);
    easu_set(&dir, &len, pp.x * (1.0 - pp.y), cl, fl, gl, hl, kl);
    easu_set(&dir, &len, (1.0 - pp.x) * pp.y, fl, il, jl, kl, nl);
    easu_set(&dir, &len, pp.x * pp.y, gl, jl, kl, ll, ol);
    let dir2 = dir * dir;
    var dir_r = dir2.x + dir2.y;
    let flat_dir = dir_r < 1.0 / 32768.0;
    dir_r = select(inverseSqrt(max(dir_r, 1.0 / 32768.0)), 1.0, flat_dir);
    dir.x = select(dir.x, 1.0, flat_dir);
    dir *= dir_r;
    // {0 to 2} to {0 to 1}, shaped by its square.
    len = len * 0.5;
    len *= len;
    // Stretched from 1 along an axis to sqrt(2) on a diagonal.
    let stretch = dot(dir, dir) / max(max(abs(dir.x), abs(dir.y)), 1.0 / 32768.0);
    let len2 = vec2<f32>(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    // The window, from about sqrt(2) to a little past 2 on an edge.
    let lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
    let clp = 1.0 / lob;
    var acc = vec3<f32>(0.0, 0.0, 0.0);
    var total = 0.0;
    easu_tap(&acc, &total, vec2<f32>(0.0, -1.0) - pp, dir, len2, lob, clp, b);
    easu_tap(&acc, &total, vec2<f32>(1.0, -1.0) - pp, dir, len2, lob, clp, c);
    easu_tap(&acc, &total, vec2<f32>(-1.0, 1.0) - pp, dir, len2, lob, clp, i);
    easu_tap(&acc, &total, vec2<f32>(0.0, 1.0) - pp, dir, len2, lob, clp, j);
    easu_tap(&acc, &total, vec2<f32>(0.0, 0.0) - pp, dir, len2, lob, clp, f);
    easu_tap(&acc, &total, vec2<f32>(-1.0, 0.0) - pp, dir, len2, lob, clp, e);
    easu_tap(&acc, &total, vec2<f32>(1.0, 1.0) - pp, dir, len2, lob, clp, k);
    easu_tap(&acc, &total, vec2<f32>(2.0, 1.0) - pp, dir, len2, lob, clp, l);
    easu_tap(&acc, &total, vec2<f32>(2.0, 0.0) - pp, dir, len2, lob, clp, h);
    easu_tap(&acc, &total, vec2<f32>(1.0, 0.0) - pp, dir, len2, lob, clp, g);
    easu_tap(&acc, &total, vec2<f32>(1.0, 2.0) - pp, dir, len2, lob, clp, o);
    easu_tap(&acc, &total, vec2<f32>(0.0, 2.0) - pp, dir, len2, lob, clp, n);
    // Normalized, and kept within the 4 nearest: no ringing.
    let lo = min(min(f, g), min(j, k));
    let hi = max(max(f, g), max(j, k));
    let pix = clamp(acc / max(total, 1.0 / 32768.0), lo, hi);
    return vec4<f32>(pix, 1.0);
}

// ---------------------------------------------------------------------------
// RCAS, from FsrRcasF, as the picture is drawn: each pixel pushed away from
// its 4 neighbours as far as they allow without clipping, less where they
// look like noise, by the sharpness asked. Cut round at the tile's corners,
// faded by the opacity, premultiplied as the window's pictures are.
//
//    b
//  d e f
//    h

const RCAS_LIMIT: f32 = 0.25 - 1.0 / 16.0;

@fragment
fn present(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = u.picture.zw;
    let uv = (pos.xy - u.picture.xy) / size;
    let texel = 1.0 / size;
    let b = textureSampleLevel(picture_t, smooth_s, uv + vec2<f32>(0.0, -texel.y), 0.0).rgb;
    let d = textureSampleLevel(picture_t, smooth_s, uv + vec2<f32>(-texel.x, 0.0), 0.0).rgb;
    let e = textureSampleLevel(picture_t, smooth_s, uv, 0.0).rgb;
    let f = textureSampleLevel(picture_t, smooth_s, uv + vec2<f32>(texel.x, 0.0), 0.0).rgb;
    let h = textureSampleLevel(picture_t, smooth_s, uv + vec2<f32>(0.0, texel.y), 0.0).rgb;
    let bl = luma(b);
    let dl = luma(d);
    let el = luma(e);
    let fl = luma(f);
    let hl = luma(h);
    // Noise: the centre far from its ring's average, for the ring's range.
    let range = max(max(max(bl, dl), max(el, fl)), hl) - min(min(min(bl, dl), min(el, fl)), hl);
    let nz = 1.0 - 0.5 * clamp(abs(0.25 * (bl + dl + fl + hl) - el) / max(range, 1.0 / 1024.0), 0.0, 1.0);
    let mn4 = min(min(b, d), min(f, h));
    let mx4 = max(max(b, d), max(f, h));
    let hit_min = min(mn4, e) / max(4.0 * mx4, vec3<f32>(1.0 / 1024.0));
    let hit_max = (1.0 - max(mx4, e)) / min(4.0 * mn4 - 4.0, vec3<f32>(-1.0 / 1024.0));
    let lobes = max(-hit_min, hit_max);
    let lobe = max(-RCAS_LIMIT, min(max(max(lobes.r, lobes.g), lobes.b), 0.0)) * min(u.misc.z, 1.0) * nz;
    var rgb = clamp((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0), vec3<f32>(0.0), vec3<f32>(1.0));
    // Past 100%, clarity: each pixel's detail against its neighbours out to
    // two pixels (the ring and the four corners two out) pushed further, up
    // to twice and a half at 200%, kept within the nearest ring's range
    // widened by a quarter of it, so edges stand out without wide halos.
    let clarity = max(u.misc.z - 1.0, 0.0);
    if (clarity > 0.0) {
        let t2 = texel * 2.0;
        let c1 = textureSampleLevel(picture_t, smooth_s, uv + vec2<f32>(-t2.x, -t2.y), 0.0).rgb;
        let c2 = textureSampleLevel(picture_t, smooth_s, uv + vec2<f32>(t2.x, -t2.y), 0.0).rgb;
        let c3 = textureSampleLevel(picture_t, smooth_s, uv + vec2<f32>(-t2.x, t2.y), 0.0).rgb;
        let c4 = textureSampleLevel(picture_t, smooth_s, uv + vec2<f32>(t2.x, t2.y), 0.0).rgb;
        let around = (b + d + f + h + c1 + c2 + c3 + c4) * 0.125;
        let lo = min(mn4, e);
        let hi = max(mx4, e);
        let wide = (hi - lo) * 0.25;
        rgb = clamp(rgb + (e - around) * (2.5 * clarity), max(lo - wide, vec3<f32>(0.0)), min(hi + wide, vec3<f32>(1.0)));
    }
    // The tile's round corners.
    let half_size = u.tile.zw * 0.5;
    let centre = u.tile.xy + half_size;
    let radius = min(u.misc.x, min(half_size.x, half_size.y));
    let q = abs(pos.xy - centre) - (half_size - vec2<f32>(radius, radius));
    let dist = length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - radius;
    let alpha = u.misc.y * clamp(0.5 - dist, 0.0, 1.0);
    return vec4<f32>(rgb * alpha, alpha);
}
