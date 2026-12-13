// SPDX-License-Identifier: GPL-3.0-or-later
// Texture and Clarity: the local Laplacian filter's fine levels, as
// amb-engine's local/laplacian.rs works them out. Four reference levels go
// through the pyramid at once, one per component of a vec4.

struct Lap {
    // The finer level's size, and the coarser one's.
    w: u32,
    h: u32,
    cw: u32,
    ch: u32,
    // The remap's range, the first of the four references, their distance
    // and this level's strength.
    sigma: f32,
    first: f32,
    step: f32,
    strength: f32,
    // 0: this is level 0, whose remapped picture is worked out on the spot.
    level: u32,
    floor_light: f32,
    max_light: f32,
    // Where the picture is in the photo (pixels), and the coarse half's grid.
    x0: u32,
    y0: u32,
    full_w: f32,
    full_h: f32,
    cells_x: f32,
    cells_y: f32,
    grid_w: u32,
    grid_h: u32,
    limited: u32,
    // 1: the change is of the light plus its floor.
    of_light: u32,
    // The remap's fades in the dark and towards white.
    dark: array<f32, 2>,
    bright: array<f32, 2>,
    lum: array<f32, 3>,
}

@group(0) @binding(0) var<storage, read> in_a: array<f32>;
@group(0) @binding(0) var<storage, read> in_a4: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> in_b: array<f32>;
@group(0) @binding(1) var<storage, read> in_b4: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> in_c: array<f32>;
@group(0) @binding(2) var<storage, read> in_c4: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> out: array<f32>;
@group(0) @binding(3) var<storage, read_write> out4: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> lp: Lap;

fn is_finite(v: f32) -> bool {
    return v == v && abs(v) <= 3.4028235e38;
}

// Luminance of the image `in_a`, 0 for what isn't light.
@compute @workgroup_size(256)
fn lap_light(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.w * lp.h) { return; }
    let y = lp.lum[0] * in_a[i * 3u] + lp.lum[1] * in_a[i * 3u + 1u] + lp.lum[2] * in_a[i * 3u + 2u];
    out[i] = 0.0;
    if (is_finite(y) && y < lp.max_light) {
        out[i] = max(y, 0.0);
    }
}

// The darkest and brightest of each 256 pixels of `in_a`.
@compute @workgroup_size(256)
fn lap_range(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    let n = lp.w * lp.h;
    if (i * 256u >= n) { return; }
    var lo = in_a[i * 256u];
    var hi = lo;
    for (var j = i * 256u; j < min(i * 256u + 256u, n); j++) {
        lo = min(lo, in_a[j]);
        hi = max(hi, in_a[j]);
    }
    out[2u * i] = lo;
    out[2u * i + 1u] = hi;
}

// Light to stops.
@compute @workgroup_size(256)
fn lap_log(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.w * lp.h) { return; }
    out[i] = log2(in_a[i] + lp.floor_light);
}

// The finer level's index at (x, y), edges clamped.
fn fine(x: i32, y: i32) -> u32 {
    let cx = clamp(x, 0, i32(lp.w) - 1);
    let cy = clamp(y, 0, i32(lp.h) - 1);
    return u32(cy) * lp.w + u32(cx);
}

fn binomial(j: i32) -> f32 {
    let d = abs(j);
    if (d == 0) { return 0.375; }
    if (d == 1) { return 0.25; }
    return 0.0625;
}

// The next level of a Gaussian pyramid.
@compute @workgroup_size(256)
fn lap_down(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.cw * lp.ch) { return; }
    let x = i32(i % lp.cw) * 2;
    let y = i32(i / lp.cw) * 2;
    var acc = 0.0;
    for (var dy = -2; dy <= 2; dy++) {
        var row = 0.0;
        for (var dx = -2; dx <= 2; dx++) {
            row += binomial(dx) * in_a[fine(x + dx, y + dy)];
        }
        acc += binomial(dy) * row;
    }
    out[i] = acc;
}

@compute @workgroup_size(256)
fn lap_down4(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.cw * lp.ch) { return; }
    let x = i32(i % lp.cw) * 2;
    let y = i32(i / lp.cw) * 2;
    var acc = vec4<f32>(0.0);
    for (var dy = -2; dy <= 2; dy++) {
        var row = vec4<f32>(0.0);
        for (var dx = -2; dx <= 2; dx++) {
            row += binomial(dx) * in_a4[fine(x + dx, y + dy)];
        }
        acc += binomial(dy) * row;
    }
    out4[i] = acc;
}

// How far `v` is from each of the four references.
fn offsets(v: f32) -> vec4<f32> {
    return vec4<f32>(v - lp.first) - lp.step * vec4<f32>(0.0, 1.0, 2.0, 3.0);
}

// r(d) = d·e^(−d² / 2σ²).
fn remap(d: vec4<f32>) -> vec4<f32> {
    return d * exp(-d * d / (2.0 * lp.sigma * lp.sigma));
}

// Level 1 of the pyramids of the picture remapped around each reference.
@compute @workgroup_size(256)
fn lap_down_remap(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.cw * lp.ch) { return; }
    let x = i32(i % lp.cw) * 2;
    let y = i32(i / lp.cw) * 2;
    var acc = vec4<f32>(0.0);
    for (var dy = -2; dy <= 2; dy++) {
        var row = vec4<f32>(0.0);
        for (var dx = -2; dx <= 2; dx++) {
            row += binomial(dx) * remap(offsets(in_a[fine(x + dx, y + dy)]));
        }
        acc += binomial(dy) * row;
    }
    out4[i] = acc;
}

// The three coarse samples a fine one is made of are i − 1, i and i + 1 (with
// i = x / 2): their weights, with what lies past the edge left out.
fn up_weights(x: u32, coarse: u32) -> vec3<f32> {
    let i = x / 2u;
    var w = vec3<f32>(1.0, 6.0, 1.0);
    if (x % 2u == 1u) {
        w = vec3<f32>(0.0, 4.0, 4.0);
    }
    if (i == 0u) { w.x = 0.0; }
    if (i + 1u >= coarse) { w.z = 0.0; }
    return w / (w.x + w.y + w.z);
}

// Add what this level gives for four references: `in_a` the level itself,
// `in_b4` the remapped pictures there, `in_c4` one level coarser.
@compute @workgroup_size(256)
fn lap_sum(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.w * lp.h) { return; }
    let d = offsets(in_a[i]);
    let near = max(vec4<f32>(1.0) - abs(d) / lp.step, vec4<f32>(0.0));
    if (near.x + near.y + near.z + near.w <= 0.0) { return; }
    var here: vec4<f32>;
    if (lp.level == 0u) {
        here = remap(d);
    } else {
        here = in_b4[i];
    }
    let x = i % lp.w;
    let y = i / lp.w;
    let wx = up_weights(x, lp.cw);
    let wy = up_weights(y, lp.ch);
    var above = vec4<f32>(0.0);
    for (var j = 0u; j < 3u; j++) {
        if (wy[j] <= 0.0) { continue; }
        let row = (y / 2u + j - 1u) * lp.cw + x / 2u;
        var acc = wx.y * in_c4[row];
        if (wx.x > 0.0) { acc += wx.x * in_c4[row - 1u]; }
        if (wx.z > 0.0) { acc += wx.z * in_c4[row + 1u]; }
        above += wy[j] * acc;
    }
    let full = 1.0 - smoothstep_(lp.bright[0], lp.bright[1], in_a[i]);
    out[i] += lp.strength * full * dot(near, here - above);
}

// Add the coarser level `in_a` to `out`.
@compute @workgroup_size(256)
fn lap_add_up(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.w * lp.h) { return; }
    let x = i % lp.w;
    let y = i / lp.w;
    let wx = up_weights(x, lp.cw);
    let wy = up_weights(y, lp.ch);
    var sum = 0.0;
    for (var j = 0u; j < 3u; j++) {
        if (wy[j] <= 0.0) { continue; }
        let row = (y / 2u + j - 1u) * lp.cw + x / 2u;
        var acc = wx.y * in_a[row];
        if (wx.x > 0.0) { acc += wx.x * in_a[row - 1u]; }
        if (wx.z > 0.0) { acc += wx.z * in_a[row + 1u]; }
        sum += wy[j] * acc;
    }
    out[i] += sum;
}

// Cubic B-spline weights at the fraction f past the second of four samples.
fn spline(f: f32) -> vec4<f32> {
    let g = 1.0 - f;
    return vec4<f32>(
        g * g * g / 6.0,
        (3.0 * f * f * f - 6.0 * f * f + 4.0) / 6.0,
        (3.0 * g * g * g - 6.0 * g * g + 4.0) / 6.0,
        f * f * f / 6.0,
    );
}

// What the coarse half (`in_b`) adds at a pixel of the picture.
fn coarse_at(x: u32, y: u32) -> f32 {
    let cx = (f32(x + lp.x0) + 0.5) * lp.cells_x / lp.full_w - 0.5;
    let cy = (f32(y + lp.y0) + 0.5) * lp.cells_y / lp.full_h - 0.5;
    let wx = spline(cx - floor(cx));
    let wy = spline(cy - floor(cy));
    var sum = 0.0;
    for (var j = 0; j < 4; j++) {
        let gy = clamp(i32(floor(cy)) + j - 1, 0, i32(lp.grid_h) - 1);
        var row = 0.0;
        for (var k = 0; k < 4; k++) {
            let gx = clamp(i32(floor(cx)) + k - 1, 0, i32(lp.grid_w) - 1);
            row += wx[k] * in_b[u32(gy) * lp.grid_w + u32(gx)];
        }
        sum += wy[j] * row;
    }
    return sum;
}

// Add one remap's change in stops, as `Remap::stops`: `in_a` the light, `in_b`
// the coarse half's grid, `in_c` what the fine levels add up to.
@compute @workgroup_size(256)
fn lap_stops(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.w * lp.h) { return; }
    let y = in_a[i];
    var change = in_c[i];
    if (lp.grid_w > 0u) {
        change += coarse_at(i % lp.w, i / lp.w);
    }
    change *= smoothstep_(lp.dark[0], lp.dark[1], log2(y + lp.floor_light));
    if (lp.of_light == 1u && change != 0.0 && y > 0.0) {
        let light = (y + lp.floor_light) * exp2(change) - lp.floor_light;
        change = log2(max(light / y, 1.0 / 16.0));
    }
    out[i] += change;
}

fn headroom_limit(l: f32, d: f32) -> f32 {
    let room = 1.0 - l;
    if (room <= 0.0) { return 0.0; }
    let x = d / room;
    return room * x / sqrt(1.0 + x * x);
}

// The change `in_a` (stops) on the image `out`.
@compute @workgroup_size(256)
fn lap_apply(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= lp.w * lp.h) { return; }
    let px = vec3<f32>(out[i * 3u], out[i * 3u + 1u], out[i * 3u + 2u]);
    let y = lp.lum[0] * px.x + lp.lum[1] * px.y + lp.lum[2] * px.z;
    let stops = in_a[i];
    if (stops == 0.0 || !is_finite(px.x) || !is_finite(px.y) || !is_finite(px.z) || abs(y) >= lp.max_light) {
        return;
    }
    var gain = exp2(stops);
    let m = max(px.x, max(px.y, px.z));
    if (lp.limited == 1u && stops > 0.0 && m > 0.0) {
        if (m >= 1.0) {
            gain = 1.0;
        } else {
            let e = srgb_encode(m);
            gain = srgb_decode(e + headroom_limit(e, srgb_encode(m * gain) - e)) / m;
        }
    }
    out[i * 3u] = px.x * gain;
    out[i * 3u + 1u] = px.y * gain;
    out[i * 3u + 2u] = px.z * gain;
}
