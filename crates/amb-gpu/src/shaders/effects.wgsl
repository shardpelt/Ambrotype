// SPDX-License-Identifier: GPL-3.0-or-later
// The post-crop vignette (amb-engine's effects/vignette.rs is the reference):
// the light taken off, or the way to white, looked up by the distance from the
// centre.

struct Vignette {
    w: u32,
    h: u32,
    // Where this image sits in the full frame the mask is laid out on.
    x0: u32,
    y0: u32,
    // Entries in `light`.
    size: u32,
    // Color Priority: by luminance, not by channel.
    color: u32,
    darken: u32,
    keep: f32,
    keep_from: f32,
    white: f32,
    chroma_limit: f32,
    lum: array<f32, 3>,
}

@group(0) @binding(0) var<storage, read_write> img: array<f32>;
@group(0) @binding(1) var<storage, read> col: array<f32>;
@group(0) @binding(2) var<storage, read> row: array<f32>;
@group(0) @binding(3) var<storage, read> vp: Vignette;
@group(0) @binding(4) var<storage, read> light: array<f32>;

fn light_at(x: u32, y: u32) -> f32 {
    let pos = clamp(sqrt(col[x] + row[y]), 0.0, 1.0) * f32(vp.size - 1u);
    let i = min(u32(pos), vp.size - 2u);
    return light[i] + (light[i + 1u] - light[i]) * (pos - f32(i));
}

// The share of the darkening that HighlightContrast gives back at `v`.
fn kept(v: f32) -> f32 {
    return vp.keep * clamp((v - vp.keep_from) / (1.0 - vp.keep_from), 0.0, 1.0);
}

@compute @workgroup_size(256)
fn vignette(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= vp.w * vp.h) { return; }
    let l = light_at(vp.x0 + i % vp.w, vp.y0 + i / vp.w);
    if (l <= 0.0) { return; }
    var c = vec3<f32>(img[i * 3u], img[i * 3u + 1u], img[i * 3u + 2u]);
    let y = vp.lum[0] * c.x + vp.lum[1] * c.y + vp.lum[2] * c.z;
    if (vp.darken == 1u && vp.color == 1u) {
        c *= 1.0 - l * (1.0 - kept(y));
    } else if (vp.darken == 1u) {
        c *= vec3<f32>(1.0) - l * (vec3<f32>(1.0) - vec3<f32>(kept(c.x), kept(c.y), kept(c.z)));
    } else if (vp.color == 0u) {
        c += max(vec3<f32>(vp.white) - c, vec3<f32>(0.0)) * l;
    } else {
        // As much colour as light, while no channel passes white.
        let to = y + max(vp.white - y, 0.0) * l;
        let over = max(c.x, max(c.y, c.z)) - y;
        var s = vp.chroma_limit;
        if (y * vp.chroma_limit > to) {
            s = to / y;
        }
        if (over > 1e-6) {
            s = min(s, max(vp.white - to, 0.0) / over);
        }
        c = max(vec3<f32>(to) + (c - vec3<f32>(y)) * s, c);
    }
    img[i * 3u] = c.x;
    img[i * 3u + 1u] = c.y;
    img[i * 3u + 2u] = c.z;
}
