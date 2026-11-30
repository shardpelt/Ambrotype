// SPDX-License-Identifier: GPL-3.0-or-later
//! The smaller copy of an export: a JPEG for sharing, as sharp as fits.

use super::*;

/// Where the smaller copy of an export to `path` goes: "photo-small.jpg"
/// beside "photo.tif".
pub fn small_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}-small.jpg"))
}

/// The lowest JPEG quality the smaller copy goes to before it is made
/// smaller in pixels instead (below it, JPEG blocks start to show).
pub const SMALL_MIN_QUALITY: u8 = 85;

/// The smaller copy: a JPEG in sRGB, full size when it fits at quality
/// [`SMALL_MIN_QUALITY`] or more, else made smaller in pixels until it does,
/// at the highest quality that fits.
pub(super) fn export_small(
    img: &Image,
    meta: &PhotoMetadata,
    s: &ExportSettings,
    path: &Path,
    limit: u64,
) -> Result<SmallCopy, Error> {
    let mut small = s.clone();
    small.format = Format::Jpeg;
    small.bit_depth = None;
    small.color_space = OutputSpace::Srgb;
    small.small_copy = None;
    small.quality = 100;
    small.max_bytes = Some(limit.max(10_000));
    let mut long: Option<u32> = None;
    for _ in 0..8 {
        if let Some(l) = long {
            small.resize = Resize::LongEdge(l);
        }
        match export_one(img, meta, &small, path) {
            Ok(r) if r.quality >= SMALL_MIN_QUALITY => {
                return Ok(SmallCopy {
                    path: path.to_path_buf(),
                    width: r.width,
                    height: r.height,
                    bytes: r.bytes,
                    quality: r.quality,
                });
            }
            // Too large at a good quality: fewer pixels. Measure it at the
            // lowest good quality; JPEG size goes roughly with pixel count.
            Ok(r) => {
                let mut at = small.clone();
                at.quality = SMALL_MIN_QUALITY;
                at.max_bytes = None;
                let m = export_one(img, meta, &at, path)?;
                let edge = m.width.max(m.height) as f64;
                let ratio = (m.bytes as f64 / limit as f64).max(1.02);
                long = Some(((edge / ratio.sqrt()) * 0.97).max(64.0) as u32);
                let _ = r;
            }
            Err(Error::Encode(_)) => {
                let edge =
                    long.map_or_else(|| f64::from(img.width.max(img.height) as u32), f64::from);
                long = Some((edge * 0.6).max(64.0) as u32);
            }
            Err(e) => return Err(e),
        }
    }
    Err(Error::Encode(format!(
        "cannot make a copy under {limit} bytes; choose a larger size"
    )))
}
