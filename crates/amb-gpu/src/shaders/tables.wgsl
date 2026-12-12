// SPDX-License-Identifier: GPL-3.0-or-later
// Table stages: a .cube LUT (pipeline/camera.rs `apply_lut`, lut.rs
// `CubeLut::apply`), highlight roll-off (rolloff.rs), Point Color
// (point_color.rs `PointColors::apply`) and a camera profile's hue/sat and
// look tables (profile.rs `HsvTable::apply`).

// Where a table is in `tables` (in floats), and its shape; `at` is
// 0xffffffff for a table that isn't there.
struct Table {
    hues: u32,
    sats: u32,
    vals: u32,
    srgb: u32,
    at: u32,
}

struct Params {
    // The LUT: mix with the original, the 1D shaper's entries and where the
    // 3D table starts, its points per side (0: none), the matrices between
    // ProPhoto and sRGB, and the domains (low r, g, b, then high r, g, b).
    lut_amount: f32,
    one_d_len: u32,
    three_d_at: u32,
    three_d_size: u32,
    to_srgb: array<f32, 9>,
    to_pro: array<f32, 9>,
    domain_1d: array<f32, 6>,
    domain_3d: array<f32, 6>,
    // Roll-off: amount 0..1, knee, ceiling, fade, luminance weights.
    ro_amount: f32,
    ro_knee: f32,
    ro_ceiling: f32,
    ro_fade: f32,
    lum: array<f32, 3>,
    // A camera profile: the two tables, the Exposure gains around the look
    // table, the shadow tint (on, stops, end).
    hue_sat: Table,
    look: Table,
    gain_before: f32,
    gain_after: f32,
    tint: u32,
    tint_stops: f32,
    tint_end: f32,
}

@group(0) @binding(0) var<storage, read_write> img: array<f32>;
@group(0) @binding(1) var<storage, read> size: Size;
@group(0) @binding(2) var<storage, read> tp: Params;
@group(0) @binding(3) var<storage, read> tables: array<f32>;

const NONE: u32 = 0xffffffffu;

fn load_px(i: u32) -> vec3<f32> {
    return vec3<f32>(img[i * 3u], img[i * 3u + 1u], img[i * 3u + 2u]);
}

fn store_px(i: u32, c: vec3<f32>) {
    img[i * 3u] = c.x;
    img[i * 3u + 1u] = c.y;
    img[i * 3u + 2u] = c.z;
}

// ---------------------------------------------------------------- LUT

fn mat_mul(m: array<f32, 9>, c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        m[0] * c.x + m[1] * c.y + m[2] * c.z,
        m[3] * c.x + m[4] * c.y + m[5] * c.z,
        m[6] * c.x + m[7] * c.y + m[8] * c.z,
    );
}

// `v` placed in the domain of channel `ch`, clamped to 0..1 (lut.rs `unit`).
fn unit(v: f32, d: array<f32, 6>, ch: u32) -> f32 {
    let lo = d[ch];
    let hi = d[3u + ch];
    if (hi <= lo) {
        return 0.0;
    }
    return clamp((v - lo) / (hi - lo), 0.0, 1.0);
}

fn lut_apply(rgb: vec3<f32>) -> vec3<f32> {
    var c = array<f32, 3>(rgb.x, rgb.y, rgb.z);
    if (tp.one_d_len > 0u) {
        let n = tp.one_d_len;
        for (var ch = 0u; ch < 3u; ch++) {
            let t = unit(c[ch], tp.domain_1d, ch) * f32(n - 1u);
            let i = min(u32(floor(t)), n - 2u);
            let f = t - f32(i);
            c[ch] = tables[i * 3u + ch] * (1.0 - f) + tables[(i + 1u) * 3u + ch] * f;
        }
    }
    if (tp.three_d_size == 0u) {
        return vec3<f32>(c[0], c[1], c[2]);
    }
    let n = tp.three_d_size;
    var idx: array<u32, 3>;
    var fr: array<f32, 3>;
    for (var ch = 0u; ch < 3u; ch++) {
        let t = unit(c[ch], tp.domain_3d, ch) * f32(n - 1u);
        idx[ch] = min(u32(floor(t)), n - 2u);
        fr[ch] = t - f32(idx[ch]);
    }
    var out = vec3<f32>(0.0);
    for (var dr = 0u; dr < 2u; dr++) {
        let wr = select(1.0 - fr[0], fr[0], dr == 1u);
        for (var dg = 0u; dg < 2u; dg++) {
            let wg = select(1.0 - fr[1], fr[1], dg == 1u);
            for (var db = 0u; db < 2u; db++) {
                let wb = select(1.0 - fr[2], fr[2], db == 1u);
                let w = wr * wg * wb;
                if (w == 0.0) {
                    continue;
                }
                let at = tp.three_d_at
                    + 3u * ((idx[0] + dr) + n * ((idx[1] + dg) + n * (idx[2] + db)));
                out += w * vec3<f32>(tables[at], tables[at + 1u], tables[at + 2u]);
            }
        }
    }
    return out;
}

@compute @workgroup_size(256)
fn lut(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= size.pixels) {
        return;
    }
    let srgb = mat_mul(tp.to_srgb, load_px(i));
    let enc = vec3<f32>(
        srgb_encode(clamp(srgb.x, 0.0, 1.0)),
        srgb_encode(clamp(srgb.y, 0.0, 1.0)),
        srgb_encode(clamp(srgb.z, 0.0, 1.0)),
    );
    let looked = lut_apply(enc);
    let lin = vec3<f32>(
        srgb_decode(clamp(looked.x, 0.0, 1.0)),
        srgb_decode(clamp(looked.y, 0.0, 1.0)),
        srgb_decode(clamp(looked.z, 0.0, 1.0)),
    );
    store_px(i, mat_mul(tp.to_pro, srgb + (lin - srgb) * tp.lut_amount));
}

// ---------------------------------------------------------------- roll-off

fn shoulder(m: f32, k: f32) -> f32 {
    if (m <= k || k >= tp.ro_ceiling) {
        return m;
    }
    let span = tp.ro_ceiling - k;
    return k + span * (1.0 - exp(-(m - k) / span));
}

@compute @workgroup_size(256)
fn rolloff(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= size.pixels) {
        return;
    }
    let p = load_px(i);
    let k = tp.ro_knee;
    let m = max(p.x, max(p.y, p.z));
    // Also skips NaN.
    if (!(m > k)) {
        return;
    }
    let sh = shoulder(m, k);
    let c = p * (sh / m);
    let t = clamp((sh - k) / (tp.ro_ceiling - k), 0.0, 1.0);
    let fade = tp.ro_fade * tp.ro_amount * t * t;
    let y = tp.lum[0] * c.x + tp.lum[1] * c.y + tp.lum[2] * c.z;
    store_px(i, c + (vec3<f32>(y) - c) * fade);
}

// ---------------------------------------------------------------- profile

fn rem6(x: f32) -> f32 {
    var r = x % 6.0;
    if (r < 0.0) {
        r += 6.0;
    }
    return r;
}

fn hsv_entry(t: Table, vi: u32, hi: u32, si: u32) -> vec3<f32> {
    let k = t.at + ((vi * t.hues + hi) * t.sats + si) * 3u;
    return vec3<f32>(tables[k], tables[k + 1u], tables[k + 2u]);
}

// DNG's HSV table on one linear ProPhoto pixel (hue 0..6, value = max),
// trilinear with the hue wrapping around.
fn hsv_apply(t: Table, rgb: vec3<f32>) -> vec3<f32> {
    let v = max(rgb.x, max(rgb.y, rgb.z));
    if (v <= 0.0) {
        return rgb;
    }
    let lo = min(rgb.x, min(rgb.y, rgb.z));
    let delta = v - lo;
    let s = delta / v;
    var h = 0.0;
    if (delta <= 0.0) {
        h = 0.0;
    } else if (v == rgb.x) {
        h = rem6((rgb.y - rgb.z) / delta);
    } else if (v == rgb.y) {
        h = (rgb.z - rgb.x) / delta + 2.0;
    } else {
        h = (rgb.x - rgb.y) / delta + 4.0;
    }
    let hf = h * f32(t.hues) / 6.0;
    let h_floor = floor(hf);
    let ht = hf - h_floor;
    let hues = i32(t.hues);
    var h0i = i32(h_floor) % hues;
    if (h0i < 0) {
        h0i += hues;
    }
    let h0 = u32(h0i);
    let h1 = (h0 + 1u) % t.hues;
    let sf = clamp(s, 0.0, 1.0) * f32(t.sats - 1u);
    let s0 = min(u32(floor(sf)), t.sats - 2u);
    let st = sf - f32(s0);
    var v0 = 0u;
    var v1 = 0u;
    var vt = 0.0;
    if (t.vals > 1u) {
        var vv = min(v, 1.0);
        if (t.srgb == 1u) {
            vv = srgb_encode(vv);
        }
        let vf = vv * f32(t.vals - 1u);
        v0 = min(u32(floor(vf)), t.vals - 2u);
        v1 = v0 + 1u;
        vt = vf - f32(v0);
    }
    var e = vec3<f32>(0.0);
    for (var a = 0u; a < 2u; a++) {
        let vi = select(v0, v1, a == 1u);
        let wv = select(1.0 - vt, vt, a == 1u);
        if (wv == 0.0) {
            continue;
        }
        for (var b = 0u; b < 2u; b++) {
            let hi = select(h0, h1, b == 1u);
            let wh = select(1.0 - ht, ht, b == 1u);
            for (var c = 0u; c < 2u; c++) {
                let si = s0 + c;
                let ws = select(1.0 - st, st, c == 1u);
                e += (wv * wh * ws) * hsv_entry(t, vi, hi, si);
            }
        }
    }
    let h2 = rem6(h + e.x * 6.0 / 360.0);
    let s2 = clamp(s * e.y, 0.0, 1.0);
    let v2 = v * e.z;
    let i = min(u32(max(floor(h2), 0.0)), 5u);
    let f = h2 - f32(i);
    let p = v2 * (1.0 - s2);
    let q = v2 * (1.0 - s2 * f);
    let tt = v2 * (1.0 - s2 * (1.0 - f));
    switch (i) {
        case 0u: { return vec3<f32>(v2, tt, p); }
        case 1u: { return vec3<f32>(q, v2, p); }
        case 2u: { return vec3<f32>(p, v2, tt); }
        case 3u: { return vec3<f32>(p, q, v2); }
        case 4u: { return vec3<f32>(tt, p, v2); }
        default: { return vec3<f32>(v2, p, q); }
    }
}

@compute @workgroup_size(256)
fn profile_tables(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= size.pixels) {
        return;
    }
    var o = load_px(i);
    if (tp.hue_sat.at != NONE) {
        o = hsv_apply(tp.hue_sat, o);
    }
    o *= tp.gain_before;
    if (tp.look.at != NONE) {
        o = hsv_apply(tp.look, o);
    }
    o *= tp.gain_after;
    if (tp.tint == 1u) {
        // The Calibration panel's shadow tint (primaries.rs `tint_shadows`).
        let y = max(0.288 * o.x + 0.712 * o.y, 0.0);
        let t = min(y / tp.tint_end, 1.0);
        let w = 1.0 - t * t * (3.0 - 2.0 * t);
        if (w > 0.0) {
            let gg = exp2(-tp.tint_stops * w);
            let rb = 1.0 / sqrt(gg);
            o = vec3<f32>(o.x * rb, o.y * gg, o.z * rb);
        }
    }
    store_px(i, o);
}

// ---------------------------------------------------------------- profile curve

// A camera profile's tone curve (profile.rs `ToneCurve`): `tables` is its
// lookup table over 0..1, applied the DNG way, which keeps the hue: the
// largest and smallest channels go through it and the middle one keeps its
// place between them.
fn curve_eval(x: f32) -> f32 {
    let len = arrayLength(&tables);
    let pos = clamp(x, 0.0, 1.0) * f32(len - 1u);
    let i = min(u32(pos), len - 2u);
    let f = pos - f32(i);
    return tables[i] * (1.0 - f) + tables[i + 1u] * f;
}

@compute @workgroup_size(256)
fn profile_curve(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= size.pixels) {
        return;
    }
    var c = array<f32, 3>(img[i * 3u], img[i * 3u + 1u], img[i * 3u + 2u]);
    // A stable sort, largest first: ties stay in channel order.
    var idx = array<u32, 3>(0u, 1u, 2u);
    for (var round = 0u; round < 2u; round++) {
        for (var k = 0u; k < 2u - round; k++) {
            if (c[idx[k + 1u]] > c[idx[k]]) {
                let t = idx[k];
                idx[k] = idx[k + 1u];
                idx[k + 1u] = t;
            }
        }
    }
    let hi = c[idx[0]];
    let mid = c[idx[1]];
    let lo = c[idx[2]];
    let hi2 = curve_eval(hi);
    let lo2 = curve_eval(lo);
    var mid2 = hi2;
    if (hi > lo) {
        mid2 = lo2 + (hi2 - lo2) * (mid - lo) / (hi - lo);
    }
    var out = array<f32, 3>(0.0, 0.0, 0.0);
    out[idx[0]] = hi2;
    out[idx[1]] = mid2;
    out[idx[2]] = lo2;
    img[i * 3u] = out[0];
    img[i * 3u + 1u] = out[1];
    img[i * 3u + 2u] = out[2];
}

// ---------------------------------------------------------------- Point Color

// Floats per swatch in `tables` (point_color.rs NUMBERS): the hue, the turn,
// the saturation and value gains less 1, and three fall-offs of four.
const SWATCH: u32 = 16u;
const VALUE_POWER: f32 = 0.577;
const FALL_POWER: f32 = 1.75;

// One side of a fall-off: 0 at `outer`, 1 from `inner` on.
fn fall_side(x: f32, outer: f32, inner: f32) -> f32 {
    let across = max(abs(inner - outer), 1e-4) * select(1.0, -1.0, inner < outer);
    return clamp((x - outer) / across, 0.0, 1.0);
}

fn fall(x: f32, at: u32) -> f32 {
    return fall_side(x, tables[at], tables[at + 1u]) * fall_side(x, tables[at + 3u], tables[at + 2u]);
}

@compute @workgroup_size(256)
fn point_color(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= size.pixels) {
        return;
    }
    let c = load_px(i);
    let value = max(c.x, max(c.y, c.z));
    let d = value - min(c.x, min(c.y, c.z));
    if (!(value > 0.0 && d > 0.0)) {
        return;
    }
    var hue = 0.0;
    if (value == c.x) {
        hue = (c.y - c.z) / d;
    } else if (value == c.y) {
        hue = 2.0 + (c.z - c.x) / d;
    } else {
        hue = 4.0 + (c.x - c.y) / d;
    }
    hue *= 60.0;
    let sat = d / value;
    let v = pow(value, VALUE_POWER);
    var turn = 0.0;
    var sat_gain = 1.0;
    var value_gain = 1.0;
    for (var s = 0u; s + SWATCH <= arrayLength(&tables); s += SWATCH) {
        let off = hue - tables[s] + 180.0;
        let near = off - 360.0 * floor(off / 360.0) - 180.0;
        let w = pow(fall(near, s + 4u) * fall(sat, s + 8u) * fall(v, s + 12u), FALL_POWER);
        turn += tables[s + 1u] * w;
        sat_gain *= 1.0 + tables[s + 2u] * w;
        value_gain *= 1.0 + tables[s + 3u] * w;
    }
    if (turn == 0.0 && sat_gain == 1.0 && value_gain == 1.0) {
        return;
    }
    let to_sat = min(sat * sat_gain, max(sat, 1.0));
    let sextant = (hue + turn) / 60.0;
    let k6 = vec3<f32>(5.0, 3.0, 1.0) + sextant;
    let k = k6 - 6.0 * floor(k6 / 6.0);
    let far = clamp(min(k, 4.0 - k), vec3<f32>(0.0), vec3<f32>(1.0));
    store_px(i, value * value_gain * (1.0 - to_sat * far));
}
