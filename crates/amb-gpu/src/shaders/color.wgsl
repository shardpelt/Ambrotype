// SPDX-License-Identifier: GPL-3.0-or-later
// The colour mixer (HSL bands or the black & white mix, Saturation,
// Vibrance; `Mixer` in amb-engine's mixer.rs is the reference), and Color
// Grading's curves (grading.rs). The two run at different places, each with
// the other's list empty.

@group(0) @binding(0) var<storage, read_write> img: array<f32>;
@group(0) @binding(1) var<storage, read> size: Size;
// `Mixer::numbers`, by the places below; one number when there is no mixer.
@group(0) @binding(2) var<storage, read> mix_: array<f32>;
// Color Grading's three curves; one number when there is none.
@group(0) @binding(3) var<storage, read> luts: array<f32>;

const GRAYSCALE: u32 = 0u;
const SATURATION: u32 = 1u;
const VIBRANCE: u32 = 2u;
const HUE: u32 = 3u;
const SAT: u32 = 11u;
const LUM: u32 = 19u;
const GREY_AMOUNT: u32 = 27u;
const CENTRES: u32 = 35u;
const GREY: u32 = 43u;
const GREY_MIX: u32 = 79u;
const VALUES: u32 = 111u;
const SATS: u32 = 116u;
const RESPONSE: u32 = 122u;

// The working space's luminance.
const LUMA: vec3<f32> = vec3<f32>(0.2880402, 0.7118741, 0.0000857);

// Hue in degrees (0..360), saturation and value; a saturation of -1 for
// black and greys, which have no hue.
fn to_hsv(c: vec3<f32>) -> vec3<f32> {
    let hi = max(c.x, max(c.y, c.z));
    let d = hi - min(c.x, min(c.y, c.z));
    if (!(hi > 0.0 && d > 0.0)) {
        return vec3<f32>(0.0, -1.0, hi);
    }
    var h: f32;
    if (hi == c.x) {
        h = (c.y - c.z) / d;
    } else if (hi == c.y) {
        h = 2.0 + (c.z - c.x) / d;
    } else {
        h = 4.0 + (c.x - c.y) / d;
    }
    h *= 60.0;
    return vec3<f32>(h - 360.0 * floor(h / 360.0), min(d / hi, 1.0), hi);
}

// The colour of a hue in degrees with these highest and lowest channels.
fn rebuild(hue: f32, hi: f32, lo: f32) -> vec3<f32> {
    if (hi <= 0.0) {
        return vec3<f32>(0.0);
    }
    let k = vec3<f32>(5.0, 3.0, 1.0) + hue / 60.0;
    let m = k - 6.0 * floor(k / 6.0);
    let s = 1.0 - lo / hi;
    return hi * (1.0 - s * clamp(min(m, 4.0 - m), vec3<f32>(0.0), vec3<f32>(1.0)));
}

struct Near {
    i: u32,
    j: u32,
    // The second band's share; the first has the rest.
    t: f32,
}

fn bands_at(hue: f32) -> Near {
    var i = 0u;
    for (var b = 1u; b < 8u; b++) {
        if (hue >= mix_[CENTRES + b]) {
            i = b;
        }
    }
    let j = (i + 1u) % 8u;
    let next = select(mix_[CENTRES + j], 360.0, i == 7u);
    let from_ = mix_[CENTRES + i];
    return Near(i, j, smoothstep_(0.0, 1.0, (hue - from_) / (next - from_)));
}

fn amount(list: u32, n: Near) -> f32 {
    return mix_[list + n.i] * (1.0 - n.t) + mix_[list + n.j] * n.t;
}

// The point below `v` in a rising list of `n`, and how far it is to the next.
fn place(list: u32, n: u32, v: f32) -> vec2<f32> {
    var i = 0u;
    for (var p = 1u; p + 1u < n; p++) {
        if (v >= mix_[list + p]) {
            i = p;
        }
    }
    let lo = mix_[list + i];
    return vec2<f32>(f32(i), clamp((v - lo) / (mix_[list + i + 1u] - lo), 0.0, 1.0));
}

// The response table (from number `at` on) on the highest and lowest channels.
fn respond(at: u32, amount: f32, sat: f32, value: f32, ends: vec2<f32>) -> vec2<f32> {
    let row = place(VALUES, 5u, value);
    let col = place(SATS, 6u, sat);
    let first = RESPONSE + (u32(row.x) * 6u + u32(col.x)) * 16u + at;
    let y = abs(amount);
    let half = select(2u, 4u, amount > 0.0);
    let full = select(0u, 6u, amount > 0.0);
    var change = vec2<f32>(0.0);
    for (var c = 0u; c < 2u; c++) {
        for (var q = 0u; q < 2u; q++) {
            let k = first + select(half, full, q == 1u) + c;
            let a = mix_[k] * (1.0 - col.y) + mix_[k + 16u] * col.y;
            let b = mix_[k + 96u] * (1.0 - col.y) + mix_[k + 112u] * col.y;
            change[c] += (a * (1.0 - row.y) + b * row.y)
                * select(y * (4.0 - 4.0 * y), y * (2.0 * y - 1.0), q == 1u);
        }
    }
    let low = select(ends.y + value * change.y, ends.y * (1.0 + change.y), amount > 0.0);
    let hi = max(ends.x * (1.0 + change.x), 0.0);
    return vec2<f32>(hi, clamp(low, 0.0, hi));
}

fn skin(hue: f32) -> f32 {
    if (hue >= 300.0) {
        return (hue - 300.0) / 60.0;
    }
    return clamp((60.0 - hue) / 17.0, 0.0, 1.0);
}

// What a soft toe of width `t` adds to a line at `v`.
fn toe(v: f32, t: f32) -> f32 {
    return t * log(1.0 + exp(-v / t));
}

fn grey(n: Near, hue: f32, sat: f32, value: f32) -> f32 {
    let i = min(u32(hue / 10.0), 35u);
    let f = hue / 10.0 - f32(i);
    let plain = 1.0 - sat * (mix_[GREY + i] * (1.0 - f) + mix_[GREY + (i + 1u) % 36u] * f);
    let m = amount(GREY_AMOUNT, n);
    if (m == 0.0) {
        return value * plain;
    }
    let side = select(2u, 0u, m > 0.0);
    let a = GREY_MIX + n.i * 4u + side;
    let b = GREY_MIX + n.j * 4u + side;
    let gain = mix_[a] * (1.0 - n.t) + mix_[b] * n.t;
    let power = mix_[a + 1u] * (1.0 - n.t) + mix_[b + 1u] * n.t;
    let add = gain * pow(abs(m), power);
    if (m > 0.0) {
        return value * (plain + sat * add);
    }
    let t = 0.069 * pow(clamp(value, 0.02, 1.0), 0.336);
    let dark = value * (plain - sat * add);
    var soft = 0.0;
    if (dark >= -20.0 * t) {
        soft = dark + toe(dark, t);
    }
    return max(soft - toe(value * plain, t), 0.0);
}

fn mixed(rgb: vec3<f32>) -> vec3<f32> {
    let hsv = to_hsv(rgb);
    if (hsv.y < 0.0) {
        return rgb;
    }
    let n = bands_at(hsv.x);
    if (mix_[GRAYSCALE] == 1.0) {
        return vec3<f32>(grey(n, hsv.x, hsv.y, hsv.z));
    }
    let turn = amount(HUE, n);
    let ds = amount(SAT, n);
    let dl = amount(LUM, n);
    var c = rgb;
    if (turn != 0.0 || ds != 0.0 || dl != 0.0) {
        var ends = vec2<f32>(hsv.z, hsv.z * (1.0 - hsv.y));
        if (dl != 0.0) {
            ends = respond(0u, dl, hsv.y, hsv.z, ends);
        }
        if (ds > 0.0 && ends.x > 0.0) {
            let s = 1.0 - ends.y / ends.x;
            let k = 0.375 * (1.0 + 0.197 * s * s) * pow(clamp(ends.x, mix_[VALUES], 1.0), -0.198) * ds;
            ends.y = ends.x * pow(1.0 - s, 1.0 / (1.0 - min(k, 0.9)));
        } else if (ds < 0.0) {
            let mid = (ends.x + ends.y) / 2.0;
            ends = mid + (ends - mid) * max(1.0 + ds, 0.0);
        }
        c = rebuild(hsv.x + turn, ends.x, ends.y);
    }
    if (mix_[SATURATION] != 0.0) {
        let y = dot(LUMA, c);
        c = max(y + (c - y) * (1.0 + mix_[SATURATION]), vec3<f32>(0.0));
    }
    let vibrance = mix_[VIBRANCE];
    if (vibrance != 0.0) {
        let now = to_hsv(c);
        if (now.y >= 0.0) {
            var v = vibrance;
            if (v > 0.0) {
                v *= 1.0 - skin(now.x) * (0.64 - 0.28 * vibrance);
            }
            let ends = respond(8u, v, now.y, now.z, vec2<f32>(now.z, now.z * (1.0 - now.y)));
            c = rebuild(now.x, ends.x, ends.y);
        }
    }
    return c;
}

// Color Grading: a curve per channel, over the square root of linear light.
fn grade(rgb: vec3<f32>) -> vec3<f32> {
    let steps = arrayLength(&luts) / 3u;
    var v = rgb;
    for (var c = 0u; c < 3u; c++) {
        let inside = clamp(v[c], 0.0, 1.0);
        let u = sqrt(inside) * f32(steps - 1u);
        let i = min(u32(u), steps - 2u);
        let lo = luts[c * steps + i];
        let hi = luts[c * steps + i + 1u];
        v[c] = v[c] - inside + lo + (hi - lo) * (u - f32(i));
    }
    return v;
}

@compute @workgroup_size(256)
fn color(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= size.pixels) {
        return;
    }
    var out = vec3<f32>(img[i * 3u], img[i * 3u + 1u], img[i * 3u + 2u]);
    if (arrayLength(&mix_) > 1u) {
        out = mixed(out);
    }
    if (arrayLength(&luts) > 1u) {
        out = grade(out);
    }
    img[i * 3u] = out.x;
    img[i * 3u + 1u] = out.y;
    img[i * 3u + 2u] = out.z;
}
