// SPDX-License-Identifier: GPL-3.0-or-later
// Sharpening (amb-engine's detail/ is the reference): a deconvolution of the
// encoded luminance in a few passes, its change softly limited, optionally
// weighted by an edge mask, applied to RGB by luminance ratio.

struct Sharpen {
    w: u32,
    h: u32,
    // One pass: how much of the blur to take off, and of the level to add.
    blur_share: f32,
    level_share: f32,
    max_ratio: f32,
    // Edge mask: on (1) or off, and the gradient where it reaches 1.
    masked: u32,
    edge: f32,
    limits: array<f32, 8>,
    lum: array<f32, 3>,
}

@group(0) @binding(0) var<storage, read_write> img: array<f32>;
@group(0) @binding(1) var<storage, read_write> lvl: array<f32>;
@group(0) @binding(2) var<storage, read> blur: array<f32>;
@group(0) @binding(3) var<storage, read> mask: array<f32>;
@group(0) @binding(4) var<storage, read_write> raw: array<f32>;
@group(0) @binding(5) var<storage, read> sp: Sharpen;

const MAX_LINEAR: f32 = 1e3;
const MIN_SCALE_Y: f32 = 1e-6;
// detail/sharpen.rs `MIN_CHANGE`.
const MIN_CHANGE: f32 = 1e-6;

// The sRGB transfer, odd below 0 and 0 for NaN (detail/util.rs `Transfer`).
fn encode(v: f32) -> f32 {
    if (v != v) { return 0.0; }
    if (v < 0.0) { return -srgb_encode(-v); }
    return srgb_encode(v);
}

fn decode(v: f32) -> f32 {
    if (v != v) { return 0.0; }
    if (v < 0.0) { return -srgb_decode(-v); }
    return srgb_decode(v);
}

fn dot_lum(p: vec3<f32>) -> f32 {
    return sp.lum[0] * p.x + sp.lum[1] * p.y + sp.lum[2] * p.z;
}

fn pixel_lum(i: u32) -> f32 {
    return dot_lum(vec3<f32>(img[i * 3u], img[i * 3u + 1u], img[i * 3u + 2u]));
}

fn finite(v: f32) -> bool {
    return v == v && abs(v) <= 3.4028235e38;
}

// detail/sharpen.rs `stand_in`: the mean level of the finite neighbours.
fn stand_in(i: u32, own: f32) -> f32 {
    let x = i % sp.w;
    let y = i / sp.w;
    var sum = 0.0;
    var n = 0.0;
    for (var v = max(y, 1u) - 1u; v < min(y + 2u, sp.h); v++) {
        for (var u = max(x, 1u) - 1u; u < min(x + 2u, sp.w); u++) {
            let p = pixel_lum(v * sp.w + u);
            if (finite(p)) {
                sum += encode(clamp(p, -MAX_LINEAR, MAX_LINEAR));
                n += 1.0;
            }
        }
    }
    return select(own, sum / max(n, 1.0), n > 0.0);
}

@compute @workgroup_size(256)
fn sharpen_level(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= sp.w * sp.h) { return; }
    let y = pixel_lum(i);
    if (finite(y)) {
        lvl[i] = encode(clamp(y, -MAX_LINEAR, MAX_LINEAR));
    } else {
        lvl[i] = stand_in(i, 0.0);
    }
}

// detail/util.rs `smoothstep`: a step when the edges meet.
fn step_edges(e0: f32, e1: f32, x: f32) -> f32 {
    if (e1 <= e0) {
        return select(0.0, 1.0, x >= e0);
    }
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// The edge mask before its final blur, from the blurred level in `blur`.
@compute @workgroup_size(256)
fn edge_mask(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= sp.w * sp.h) { return; }
    let x = i % sp.w;
    let y = i / sp.w;
    let row = y * sp.w;
    let gx = 0.5 * (blur[row + min(x + 1u, sp.w - 1u)] - blur[row + select(x - 1u, 0u, x == 0u)]);
    let up = select(y - 1u, 0u, y == 0u) * sp.w;
    let down = min(y + 1u, sp.h - 1u) * sp.w;
    let gy = 0.5 * (blur[down + x] - blur[up + x]);
    raw[i] = step_edges(0.0, sp.edge, sqrt(gx * gx + gy * gy));
}

// One pass of the deconvolution, on `raw`.
@compute @workgroup_size(256)
fn sharpen_pass(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= sp.w * sp.h) { return; }
    raw[i] = raw[i] - sp.blur_share * blur[i] + sp.level_share * lvl[i];
}

// detail/sharpen.rs `limited`.
fn limited(change: f32, l: f32) -> f32 {
    var x = change;
    if (l < sp.limits[6]) {
        x *= pow(max(l, 0.0) / sp.limits[6], sp.limits[7]);
    }
    var limit = min(sp.limits[2], sp.limits[3] * (l - sp.limits[4]));
    if (x > 0.0) {
        limit = min(sp.limits[0], sp.limits[1] * (1.0 - l));
    }
    if (limit <= 0.0) {
        return 0.0;
    }
    let knee = sp.limits[5];
    return x / pow(1.0 + pow(abs(x) / limit, knee), 1.0 / knee);
}

@compute @workgroup_size(256)
fn sharpen_apply(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= sp.w * sp.h) { return; }
    let lv = lvl[i];
    var d = limited(raw[i], lv);
    if (sp.masked == 1u) {
        d *= mask[i];
    }
    if (abs(d) < MIN_CHANGE) { return; }
    var px = vec3<f32>(img[i * 3u], img[i * 3u + 1u], img[i * 3u + 2u]);
    let y_old = dot_lum(px);
    if (y_old != y_old || abs(y_old) > 3.4028235e38) { return; }
    let y_new = max(y_old + decode(lv + d) - decode(lv), min(y_old, 0.0));
    if (y_old > MIN_SCALE_Y) {
        let ratio = y_new / y_old;
        if (ratio <= sp.max_ratio) {
            px *= ratio;
        } else {
            px = px * sp.max_ratio + vec3<f32>(y_new - y_old * sp.max_ratio);
        }
    } else {
        px += vec3<f32>(y_new - y_old);
    }
    img[i * 3u] = px.x;
    img[i * 3u + 1u] = px.y;
    img[i * 3u + 2u] = px.z;
}
