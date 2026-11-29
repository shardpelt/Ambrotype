# Focus stacking

Photo Merge's third kind, after [HDR](hdr-merge.md) and [Panorama](panorama.md). Several raws of one scene, focused at different distances, become one DNG sharp throughout. Lightroom has no focus stacking; Photoshop and Helicon Focus do.

## Using it

- **Library:** select two or more raws of one scene, then **More → Focus stack…** (or search "Focus stack", or Library → Focus Stack…). Keep Auto align on unless the frames come from a focus rail that moves the camera exactly. The stack is written next to the first photo as `<first>-Focus.dng` (`-Focus-2` and so on if taken) and opens in the editor.
- **CLI:** `amb merge focus A.NEF B.NEF C.NEF [--out OUT.dng] [--no-align] [--json]`. It prints each frame's scale against the reference, its shift and its share of the detail.

## How it works (ours)

`amb_engine::focus::stack`, on demosaiced camera RGB; `amb_ops::merge::focus` loads the photos, names the result and writes it with `amb_export::dng::write_linear`, as HDR does.

1. **Reference:** the middle photo by name (the middle of the focus sweep). The stack keeps its geometry, colour data and metadata.
2. **Alignment** (Auto align): refocusing changes the magnification a little (focus breathing), so each frame gets a similarity transform to the reference: scale, rotation and shift. Feature points (Harris corners with patch descriptors, the panorama's `pano::features`) are found on a grey copy at most 1200 px long, blurred a little first: each area is sharp in one frame and soft in the others, and the corners must look alike in both to match. RANSAC on pairs of matches (fixed seed, 1.5 px of the copy), then least squares on the matches that agree. Fewer than 12 agreeing matches stops with "photo N doesn't overlap the others enough to align". Frames are resampled bilinearly.
3. **Fusion:** a Laplacian pyramid per frame, halving until the short side is below 32 px. At each detail level each pixel takes the frame with the largest luminance detail there (all three channels follow), after a 5×5 box smoothing of that measure so neighbours agree. The coarsest level is the mean of the frames. Pixels outside a frame's warped area never win; the reference covers everything. Frames are fused one at a time, so the fusion's own memory grows with the photo's size, not with the number of frames.

## Limits

- Raws only, from one camera, unrotated (no EXIF turning), all the same size.
- A similarity transform only: no perspective, and no lens distortion change between focus distances.
- No depth map or retouching of halos: where a near edge overlaps a far one, a soft halo can show (the maximum-detail rule's known weakness).
- Nothing moving between frames is handled (no deghost).
- Long sweeps of big raws need memory: every frame is loaded before fusing (about 300 MB per 24 MP frame).
