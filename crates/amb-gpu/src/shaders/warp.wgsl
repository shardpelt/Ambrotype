// SPDX-License-Identifier: GPL-3.0-or-later
// Stage 0's resample (lens corrections, Transform, crop and straighten):
// each output pixel interpolates (Catmull-Rom) the CPU's coarse map for its red, green
// and blue source positions, then samples each with the CPU pass's
// Catmull-Rom filter, clamped at the photo's edges
// (amb-engine's lens/camera.rs).

struct WarpParams {
    w: u32,
    h: u32,
    nx: u32,
    ny: u32,
    off_x: u32,
    off_y: u32,
    step: u32,
    full_w: u32,
    full_h: u32,
    sx: u32,
    sy: u32,
    sw: u32,
    sh: u32,
    not_finite: f32,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read> nodes: array<f32>;
@group(0) @binding(2) var<storage, read_write> out: array<f32>;
@group(0) @binding(3) var<storage, read> wp: WarpParams;

fn catmull_rom(t: f32) -> vec4<f32> {
    let t2 = t * t;
    let t3 = t2 * t;
    return vec4<f32>(
        0.5 * (-t3 + 2.0 * t2 - t),
        0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
        0.5 * (-3.0 * t3 + 4.0 * t2 + t),
        0.5 * (t3 - t2),
    );
}

fn warp_node(i: u32, j: u32, c: u32) -> vec2<f32> {
    let b = (j * wp.nx + i) * 6u + c * 2u;
    return vec2<f32>(nodes[b], nodes[b + 1u]);
}

// A photo row or column (clamped at its edges) inside the source rectangle.
fn warp_tap(v: i32, full: u32, start: u32, len: u32) -> u32 {
    let a = u32(clamp(v, 0, i32(full) - 1));
    return min(a - min(a, start), len - 1u);
}

fn warp_sample(c: u32, pos: vec2<f32>) -> f32 {
    let x = clamp(pos.x, 0.0, f32(wp.full_w - 1u));
    let y = clamp(pos.y, 0.0, f32(wp.full_h - 1u));
    let x0 = floor(x);
    let y0 = floor(y);
    let wx = catmull_rom(x - x0);
    let wy = catmull_rom(y - y0);
    var xs: array<u32, 4>;
    for (var i = 0; i < 4; i++) {
        xs[i] = warp_tap(i32(x0) + i - 1, wp.full_w, wp.sx, wp.sw);
    }
    var acc = 0.0;
    for (var j = 0; j < 4; j++) {
        let row = warp_tap(i32(y0) + j - 1, wp.full_h, wp.sy, wp.sh) * wp.sw;
        var racc = 0.0;
        for (var i = 0; i < 4; i++) {
            racc += wx[i] * src[(row + xs[i]) * 3u + c];
        }
        acc += wy[j] * racc;
    }
    return acc;
}

@compute @workgroup_size(256)
fn warp(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let i = pixel_index(id, groups);
    if (i >= wp.w * wp.h) {
        return;
    }
    let ax = i % wp.w + wp.off_x;
    let ay = i / wp.w + wp.off_y;
    let ci = ax / wp.step;
    let cj = ay / wp.step;
    let wx = catmull_rom(f32(ax % wp.step) / f32(wp.step));
    let wy = catmull_rom(f32(ay % wp.step) / f32(wp.step));
    var v: array<f32, 3>;
    for (var c = 0u; c < 3u; c++) {
        // The map, Catmull-Rom over the cell's 4 × 4 nodes.
        var pos = vec2<f32>(0.0);
        for (var n = 0u; n < 4u; n++) {
            var row = vec2<f32>(0.0);
            for (var m = 0u; m < 4u; m++) {
                let p = warp_node(ci + m, cj + n, c);
                if (max(abs(p.x), abs(p.y)) >= wp.not_finite) {
                    // Beyond a transformed photo's horizon: black, as on the CPU.
                    out[i * 3u] = 0.0;
                    out[i * 3u + 1u] = 0.0;
                    out[i * 3u + 2u] = 0.0;
                    return;
                }
                row += wx[m] * p;
            }
            pos += wy[n] * row;
        }
        v[c] = warp_sample(c, pos);
    }
    out[i * 3u] = v[0];
    out[i * 3u + 1u] = v[1];
    out[i * 3u + 2u] = v[2];
}
