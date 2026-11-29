// SPDX-License-Identifier: GPL-3.0-or-later
// Defringe (amb-engine lens/defringe.rs is the reference): the manual
// Purple/Green pass and Auto, on scene-linear ProPhoto, in OkLab. Every
// kernel is one thread a pixel; the box and range windows are summed
// directly (the CPU keeps running sums).

struct Params {
    w: u32,
    h: u32,
    n: u32,
    // The search radius in pixels; Auto's surroundings reach three times it.
    radius: u32,
    to_lms: array<f32, 9>,
    from_lms: array<f32, 9>,
    m2: array<f32, 9>,
    m2_inv: array<f32, 9>,
    // Each slider: strength 0..1, hue start, hue end (degrees).
    purple: array<f32, 3>,
    green: array<f32, 3>,
    // Lightness range where the edge weight goes from 0 to 1.
    contrast: array<f32, 2>,
    // The hue ranges Auto takes for fringes: (lo, hi) twice.
    hues: array<f32, 4>,
}

@group(0) @binding(0) var<storage, read_write> img: array<f32>;
@group(0) @binding(1) var<storage, read> fp: Params;
// OkLab planes of the image: L, a, b (n each).
@group(0) @binding(2) var<storage, read_write> lab: array<f32>;
// The lightness window's max (n) and min (n), after the horizontal pass.
@group(0) @binding(3) var<storage, read_write> range: array<f32>;
// Auto: edge, then a, b and the weight of the flat pixels (n each).
@group(0) @binding(4) var<storage, read_write> edge: array<f32>;
// Auto: those three planes box-blurred along rows.
@group(0) @binding(5) var<storage, read_write> blur: array<f32>;

fn from_working(c: vec3<f32>) -> vec3<f32> {
    let m = fp.to_lms;
    let lms = vec3<f32>(
        m[0] * c.x + m[1] * c.y + m[2] * c.z,
        m[3] * c.x + m[4] * c.y + m[5] * c.z,
        m[6] * c.x + m[7] * c.y + m[8] * c.z,
    );
    let q = vec3<f32>(cbrt(lms.x), cbrt(lms.y), cbrt(lms.z));
    let o = fp.m2;
    return vec3<f32>(
        o[0] * q.x + o[1] * q.y + o[2] * q.z,
        o[3] * q.x + o[4] * q.y + o[5] * q.z,
        o[6] * q.x + o[7] * q.y + o[8] * q.z,
    );
}

fn to_working(l: vec3<f32>) -> vec3<f32> {
    let m = fp.m2_inv;
    let q = vec3<f32>(
        m[0] * l.x + m[1] * l.y + m[2] * l.z,
        m[3] * l.x + m[4] * l.y + m[5] * l.z,
        m[6] * l.x + m[7] * l.y + m[8] * l.z,
    );
    let lms = q * q * q;
    let o = fp.from_lms;
    return vec3<f32>(
        o[0] * lms.x + o[1] * lms.y + o[2] * lms.z,
        o[3] * lms.x + o[4] * lms.y + o[5] * lms.z,
        o[6] * lms.x + o[7] * lms.y + o[8] * lms.z,
    );
}

// The CPU's smoothstep: a step when the edges meet or cross.
fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    if (e1 <= e0) {
        return select(0.0, 1.0, x >= e0);
    }
    return smoothstep_(e0, e1, x);
}

fn hue_deg(a: f32, b: f32) -> f32 {
    let d = degrees(atan2(b, a));
    return d - 360.0 * floor(d / 360.0);
}

fn rem360(x: f32) -> f32 {
    return x - 360.0 * floor(x / 360.0);
}

// Weight of `hue` inside [lo, hi] with an 8 degree feather, on the circle.
fn hue_weight(hue: f32, lo: f32, hi: f32) -> f32 {
    let centre = 0.5 * (lo + hi);
    let half = 0.5 * (hi - lo);
    let dist = abs(rem360(hue - centre + 540.0) - 180.0);
    return 1.0 - ss(half, half + 8.0, dist);
}

fn load_lab(i: u32) -> vec3<f32> {
    return vec3<f32>(lab[i], lab[fp.n + i], lab[2u * fp.n + i]);
}

fn store_px(i: u32, c: vec3<f32>) {
    img[i * 3u] = c.x;
    img[i * 3u + 1u] = c.y;
    img[i * 3u + 2u] = c.z;
}

// The image's OkLab (negative values taken as 0, as the CPU does).
@compute @workgroup_size(256)
fn df_lab(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= fp.n) {
        return;
    }
    let c = max(vec3<f32>(img[i * 3u], img[i * 3u + 1u], img[i * 3u + 2u]), vec3<f32>(0.0));
    let l = from_working(c);
    lab[i] = l.x;
    lab[fp.n + i] = l.y;
    lab[2u * fp.n + i] = l.z;
}

// Max and min of the lightness along the row, within the radius.
@compute @workgroup_size(256)
fn df_range_h(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= fp.n) {
        return;
    }
    let x = i % fp.w;
    let row = i - x;
    let lo = x - min(x, fp.radius);
    let hi = min(x + fp.radius, fp.w - 1u);
    var mx = lab[row + lo];
    var mn = mx;
    for (var xx = lo + 1u; xx <= hi; xx++) {
        let v = lab[row + xx];
        mx = max(mx, v);
        mn = min(mn, v);
    }
    range[i] = mx;
    range[fp.n + i] = mn;
}

// The lightness range of the whole window: the row results, down the column.
fn window_range(i: u32) -> f32 {
    let x = i % fp.w;
    let y = i / fp.w;
    let lo = y - min(y, fp.radius);
    let hi = min(y + fp.radius, fp.h - 1u);
    var mx = range[lo * fp.w + x];
    var mn = range[fp.n + lo * fp.w + x];
    for (var yy = lo + 1u; yy <= hi; yy++) {
        mx = max(mx, range[yy * fp.w + x]);
        mn = min(mn, range[fp.n + yy * fp.w + x]);
    }
    return mx - mn;
}

// The Purple and Green sliders.
@compute @workgroup_size(256)
fn df_manual(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= fp.n) {
        return;
    }
    let e = ss(fp.contrast[0], fp.contrast[1], window_range(i));
    if (e <= 0.0) {
        return;
    }
    let l = load_lab(i);
    let chroma = sqrt(l.y * l.y + l.z * l.z);
    if (chroma < 0.01) {
        return;
    }
    let hue = hue_deg(l.y, l.z);
    let wp = fp.purple[0] * hue_weight(hue, fp.purple[1], fp.purple[2]);
    let wg = fp.green[0] * hue_weight(hue, fp.green[1], fp.green[2]);
    let wgt = clamp(e * max(wp, wg), 0.0, 1.0);
    if (wgt <= 0.0) {
        return;
    }
    store_px(i, to_working(vec3<f32>(l.x, l.y * (1.0 - wgt), l.z * (1.0 - wgt))));
}

// Auto, first part: the edge weight, and the flat pixels' colour.
@compute @workgroup_size(256)
fn df_edge(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= fp.n) {
        return;
    }
    let e = ss(fp.contrast[0], fp.contrast[1], window_range(i));
    let flat_ = 1.0 - e;
    let l = load_lab(i);
    edge[i] = e;
    edge[fp.n + i] = l.y * flat_;
    edge[2u * fp.n + i] = l.z * flat_;
    edge[3u * fp.n + i] = flat_;
}

// Box blur along the row (window 2R+1, clamped edges) of a, b and weight.
@compute @workgroup_size(256)
fn df_blur_h(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= fp.n) {
        return;
    }
    let r = 3 * i32(fp.radius);
    let x = i32(i % fp.w);
    let row = i - u32(x);
    var s = vec3<f32>(0.0);
    for (var k = -r; k <= r; k++) {
        let xx = u32(clamp(x + k, 0, i32(fp.w) - 1));
        s += vec3<f32>(
            edge[fp.n + row + xx],
            edge[2u * fp.n + row + xx],
            edge[3u * fp.n + row + xx],
        );
    }
    let win = f32(2 * r + 1);
    blur[i] = s.x / win;
    blur[fp.n + i] = s.y / win;
    blur[2u * fp.n + i] = s.z / win;
}

// In `max(0, ..)`-style: the share of a fringe colour in a fringe hue.
fn in_hues(hue: f32) -> f32 {
    var best = 0.0;
    for (var k = 0u; k < 2u; k++) {
        let lo = fp.hues[2u * k];
        let hi = fp.hues[2u * k + 1u];
        best = max(best, ss(lo - 10.0, lo, hue) * (1.0 - ss(hi, hi + 10.0, hue)));
    }
    return best;
}

// Auto, second part: the surroundings' colour (the blur down the column),
// and the excess chroma removed.
@compute @workgroup_size(256)
fn df_auto(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= fp.n) {
        return;
    }
    let e = edge[i];
    if (e <= 0.0) {
        return;
    }
    let l = load_lab(i);
    let chroma = sqrt(l.y * l.y + l.z * l.z);
    if (chroma < 0.01) {
        return;
    }
    let fringe = in_hues(hue_deg(l.y, l.z));
    if (fringe <= 0.0) {
        return;
    }
    let r = 3 * i32(fp.radius);
    let x = i % fp.w;
    let y = i32(i / fp.w);
    var s = vec3<f32>(0.0);
    for (var k = -r; k <= r; k++) {
        let yy = u32(clamp(y + k, 0, i32(fp.h) - 1)) * fp.w + x;
        s += vec3<f32>(blur[yy], blur[fp.n + yy], blur[2u * fp.n + yy]);
    }
    let win = f32(2 * r + 1);
    let f_sum = s.z / win;
    var ma = 0.0;
    var mb = 0.0;
    if (f_sum > 1e-3) {
        ma = (s.x / win) / f_sum;
        mb = (s.y / win) / f_sum;
    }
    let along = (l.y * ma + l.z * mb) / chroma;
    let excess = clamp((chroma - max(along, 0.0)) / chroma, 0.0, 1.0);
    let wgt = e * fringe * excess;
    if (wgt <= 0.0) {
        return;
    }
    let keep = 1.0 - wgt;
    store_px(i, to_working(vec3<f32>(l.x, l.y * keep, l.z * keep)));
}
