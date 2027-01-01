// SPDX-License-Identifier: GPL-3.0-or-later
//! A Panasonic RW2's own crop. The raw keeps the frame the camera shot in
//! (a GH5 set to 3:2 keeps 3:2 inside its 4:3 sensor) as crop tags beside
//! the sensor's borders; rawler takes the borders and drops the crop.
//! Lightroom applies it (the trial's GH5 raw: 1024×683 there, 4:3 here),
//! so we do too.

use std::path::Path;

use rawler::imgop::{Dim2, Point, Rect};

/// The RW2 tags with the crop's edges, in sensor pixels.
const CROP_TOP: u16 = 0x2f;
const CROP_LEFT: u16 = 0x30;
const CROP_BOTTOM: u16 = 0x31;
const CROP_RIGHT: u16 = 0x32;
/// Sensor pixels beside the widest photo that a raw may keep.
const BORDER: usize = 64;

/// Sets `raw`'s crop to the RW2's own when it has one inside the sensor, and
/// says how many times wider and higher the whole sensor is
/// ([`amb_lens::ShotInfo::sensor`]).
pub(super) fn apply_crop(path: &Path, raw: &mut rawler::RawImage) -> Option<(f64, f64)> {
    let is_rw2 = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("rw2"));
    if !is_rw2 {
        return None;
    }
    let crop = crop_tags(path).and_then(|edges| crop_within(raw.active_area, edges))?;
    raw.crop_area = Some(crop);
    let whole = raw.active_area?;
    centred(whole, crop).then(|| larger((whole.d.w, whole.d.h), (crop.d.w, crop.d.h)))
}

/// Whether `crop` has the middle of `whole`, as a camera's own crop does: what
/// is measured on the whole sensor needs that.
fn centred(whole: Rect, crop: Rect) -> bool {
    let off = |a: usize, d: usize, b: usize, e: usize| (2 * a + d).abs_diff(2 * b + e) / 2;
    off(whole.p.x, whole.d.w, crop.p.x, crop.d.w) <= BORDER
        && off(whole.p.y, whole.d.h, crop.p.y, crop.d.h) <= BORDER
}

/// How many times wider and higher `whole` is than `crop`. Sides within
/// [`BORDER`] count as the same: the borders of a raw are no crop.
fn larger(whole: (usize, usize), crop: (usize, usize)) -> (f64, f64) {
    let side = |whole: usize, crop: usize| {
        if whole.saturating_sub(crop) <= BORDER {
            1.0
        } else {
            whole as f64 / crop as f64
        }
    };
    (side(whole.0, crop.0), side(whole.1, crop.1))
}

/// The crop's edges (top, left, bottom, right); `None` without them.
fn crop_tags(path: &Path) -> Option<[usize; 4]> {
    use rawler::formats::tiff::GenericTiffReader;
    use rawler::formats::tiff::reader::TiffReader;
    let read = || -> Option<[usize; 4]> {
        let src = super::endless::source(path).ok()?;
        let tiff = GenericTiffReader::new(&mut src.reader(), 0, 0, None, &[]).ok()?;
        let ifd = tiff.root_ifd();
        let get = |tag: u16| ifd.get_entry(tag)?.value.get_usize(0).ok().flatten();
        Some([
            get(CROP_TOP)?,
            get(CROP_LEFT)?,
            get(CROP_BOTTOM)?,
            get(CROP_RIGHT)?,
        ])
    };
    std::panic::catch_unwind(read).ok().flatten()
}

/// The crop as a rectangle, when it is not empty and lies inside the
/// sensor's active area (the whole raw when there is none).
fn crop_within(active: Option<Rect>, [top, left, bottom, right]: [usize; 4]) -> Option<Rect> {
    if bottom <= top || right <= left {
        return None;
    }
    if let Some(a) = active
        && (left < a.p.x || top < a.p.y || right > a.p.x + a.d.w || bottom > a.p.y + a.d.h)
    {
        return None;
    }
    Some(Rect::new(
        Point::new(left, top),
        Dim2::new(right - left, bottom - top),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_inside_the_sensor_is_kept_and_others_dropped() {
        // The trial's GH5 raw: a 3:2 crop inside its 4:3 sensor.
        let sensor = Rect::new(Point::new(12, 8), Dim2::new(5184, 3888));
        let c = crop_within(Some(sensor), [224, 12, 3680, 5196]).unwrap();
        assert_eq!((c.p.x, c.p.y, c.d.w, c.d.h), (12, 224, 5184, 3456));
        assert!((c.d.w as f64 / c.d.h as f64 - 1.5).abs() < 1e-9);
        assert!(centred(sensor, c));
        let high = Rect::new(Point::new(12, 8), Dim2::new(5184, 3456));
        assert!(!centred(sensor, high));
        // Past the sensor's edge, or empty: no crop.
        assert!(crop_within(Some(sensor), [0, 12, 3680, 5196]).is_none());
        assert!(crop_within(Some(sensor), [224, 12, 3680, 6000]).is_none());
        assert!(crop_within(Some(sensor), [500, 12, 500, 5196]).is_none());
        assert!(crop_within(None, [224, 12, 3680, 5196]).is_some());
    }

    #[test]
    fn a_gh5_photo_names_its_whole_sensor() {
        assert_eq!(larger((5184, 3888), (5184, 3456)), (1.0, 1.125));
        // A raw's few spare rows are no crop.
        assert_eq!(larger((5200, 3904), (5184, 3888)), (1.0, 1.0));
    }
}
