// SPDX-License-Identifier: GPL-3.0-or-later
// Filling the edges a lens correction leaves (amb-engine lens/camera.rs
// `fill_blank` is the reference): the flagged pixels get one grey.

struct Params {
    value: f32,
}

@group(0) @binding(0) var<storage, read_write> img: array<f32>;
@group(0) @binding(1) var<storage, read> size: Size;
// One bit a pixel, 32 to a word, the first pixel in the lowest bit.
@group(0) @binding(2) var<storage, read> bits: array<u32>;
@group(0) @binding(3) var<storage, read> bp: Params;

@compute @workgroup_size(256)
fn blank_fill(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) g: vec3<u32>) {
    let i = pixel_index(id, g);
    if (i >= size.pixels) {
        return;
    }
    if (((bits[i / 32u] >> (i % 32u)) & 1u) == 0u) {
        return;
    }
    img[i * 3u] = bp.value;
    img[i * 3u + 1u] = bp.value;
    img[i * 3u + 2u] = bp.value;
}
