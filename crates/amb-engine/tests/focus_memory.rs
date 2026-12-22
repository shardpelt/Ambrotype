// SPDX-License-Identifier: GPL-3.0-or-later
//! Focus stacking holds two photos at a time, however many it stacks. In a
//! test program of its own, because it counts through the global allocator.

use amb_engine::focus::{FocusOptions, stack};
use amb_engine::raw::{CameraImage, PhotoMetadata};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

const W: usize = 360;
const H: usize = 270;
/// Bytes of a frame's pixels as the loader below allocates them: a length no
/// other buffer in the stack has.
const TRACKED_BYTES: usize = (W * H * 3 + 7) * 4;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// Counts the live pixel buffers of the size above.
struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.size() == TRACKED_BYTES {
            let now = LIVE.fetch_add(1, Ordering::SeqCst) + 1;
            PEAK.fetch_max(now, Ordering::SeqCst);
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if l.size() == TRACKED_BYTES {
            LIVE.fetch_sub(1, Ordering::SeqCst);
        }
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;

/// Rectangles of every size and brightness: corners for the alignment to find.
fn frame() -> CameraImage {
    let mut grey = vec![0.3f32; W * H];
    let mut seed = 7u64;
    let mut below = |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) % n) as usize
    };
    for _ in 0..260 {
        let (x0, y0) = (below(W as u64), below(H as u64));
        let (w, h) = (8 + below(50), 8 + below(50));
        let level = below(100) as f32 / 125.0 + 0.1;
        for row in grey.chunks_exact_mut(W).skip(y0).take(h) {
            row.iter_mut().skip(x0).take(w).for_each(|v| *v = level);
        }
    }
    CameraImage {
        width: W,
        height: H,
        rgb: grey.iter().flat_map(|v| [v * 0.9, *v, v * 0.8]).collect(),
        xyz_to_cam: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        matrices: Vec::new(),
        highlights_rebuilt: false,
        embedded_curve: None,
        shrunk: 1.0,
        as_shot_neutral: [1.0; 3],
        clip: [1.0; 3],
        rendered: false,
        make: "Test".into(),
        model: "Focus".into(),
        shot: Default::default(),
        metadata: PhotoMetadata::default(),
    }
}

#[test]
fn holds_the_reference_and_one_frame_at_a_time() {
    let photo = frame();
    let load = |_: usize| {
        let mut rgb = Vec::with_capacity(W * H * 3 + 7);
        rgb.extend_from_slice(&photo.rgb);
        Ok(photo.with_pixels(rgb, W, H))
    };
    let s = stack(5, &load, &FocusOptions::default()).unwrap();
    assert_eq!(s.reference, 2);
    assert_eq!(s.transforms.len(), 5);
    // The reference, and the frame being worked on; five at once would be 5.
    assert_eq!(PEAK.load(Ordering::SeqCst), 2);
}
