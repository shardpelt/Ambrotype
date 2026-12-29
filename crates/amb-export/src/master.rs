// SPDX-License-Identifier: GPL-3.0-or-later
//! The flat master: a 16-bit TIFF of the photo as the pipeline has it at the
//! end of stage 2 (scene-linear ProPhoto, [`amb_engine::pipeline::render_master`]),
//! for other editors to continue from. Two encodings: linear, or flat log
//! with the ACEScct curve, which keeps highlights far above white.
//!
//! No frame, watermark, resize or sharpening: a master is the whole photo as
//! it is. The ICC profile in the file has ProPhoto's primaries and the
//! curve, so a colour-managed editor reads the numbers right.

use std::path::Path;

use amb_color::space::OutputSpace;
use amb_engine::buffer::Image;
use amb_engine::raw::PhotoMetadata;
use rayon::prelude::*;

use crate::{BitDepth, Error, ExportReport, ExportSettings, Format, exif, geometry, tiff_file};

/// How a master's values are encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasterCurve {
    /// ACEScct: scene white 1.0 is code 0.5547 and about 222 times white
    /// still fits.
    Log,
    /// Linear light: scene white 1.0 is 65535, and brighter values clip.
    Linear,
}

impl MasterCurve {
    pub fn from_name(name: &str) -> Option<MasterCurve> {
        match name.to_ascii_lowercase().as_str() {
            "log" => Some(MasterCurve::Log),
            "linear" => Some(MasterCurve::Linear),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            MasterCurve::Log => "log",
            MasterCurve::Linear => "linear",
        }
    }

    /// Linear light → code value 0..1 (clipped; values below 0 and, for
    /// linear, above 1 are lost).
    pub fn encode(self, linear: f64) -> f64 {
        match self {
            MasterCurve::Log => acescct_encode(linear),
            MasterCurve::Linear => linear,
        }
        .clamp(0.0, 1.0)
    }

    /// Code value 0..1 → linear light.
    pub fn decode(self, code: f64) -> f64 {
        match self {
            MasterCurve::Log => acescct_decode(code),
            MasterCurve::Linear => code,
        }
    }

    /// The linear value code 1.0 stands for.
    pub fn top(self) -> f64 {
        self.decode(1.0)
    }

    /// The ICC profile written into the file.
    pub fn icc_profile(self) -> Vec<u8> {
        match self {
            // The identity curve (an empty table), as a gamma 1.0 profile.
            MasterCurve::Linear => {
                OutputSpace::ProPhoto.icc_profile_table("ProPhoto RGB linear (Ambrotype)", &[], 1.0)
            }
            MasterCurve::Log => {
                let top = self.top();
                let table: Vec<f64> = (0..ICC_TABLE_LEN)
                    .map(|i| self.decode(i as f64 / (ICC_TABLE_LEN - 1) as f64) / top)
                    .collect();
                OutputSpace::ProPhoto.icc_profile_table(
                    "ProPhoto RGB ACEScct curve (Ambrotype)",
                    &table,
                    top,
                )
            }
        }
    }
}

/// ACEScct (Academy S-2016-001, ACES "Proposed Equation") linear cut: below
/// it the curve is a straight line.
const ACESCCT_CUT: f64 = 0.0078125;
/// Slope and offset of that line.
const ACESCCT_SLOPE: f64 = 10.540_237_741_654_5;
const ACESCCT_OFFSET: f64 = 0.072_905_534_195_835_5;
/// The log part is `(log2(x) + ACESCCT_SHIFT) / ACESCCT_SPAN`.
const ACESCCT_SHIFT: f64 = 9.72;
const ACESCCT_SPAN: f64 = 17.52;
/// Entries in the ICC `curv` table of the log curve.
const ICC_TABLE_LEN: usize = 4096;

/// Linear light → ACEScct.
pub fn acescct_encode(x: f64) -> f64 {
    if x <= ACESCCT_CUT {
        ACESCCT_SLOPE * x + ACESCCT_OFFSET
    } else {
        (x.log2() + ACESCCT_SHIFT) / ACESCCT_SPAN
    }
}

/// ACEScct → linear light.
pub fn acescct_decode(y: f64) -> f64 {
    if y <= ACESCCT_SLOPE * ACESCCT_CUT + ACESCCT_OFFSET {
        (y - ACESCCT_OFFSET) / ACESCCT_SLOPE
    } else {
        (y * ACESCCT_SPAN - ACESCCT_SHIFT).exp2()
    }
}

/// Write the master of `img` (linear ProPhoto, as `render_master` gives it)
/// to `path`. Refuses what a master doesn't take (`s` is only for the
/// metadata choices and the tags).
pub(crate) fn export(
    img: &Image,
    meta: &PhotoMetadata,
    s: &ExportSettings,
    curve: MasterCurve,
    path: &Path,
) -> Result<ExportReport, Error> {
    if s.border.is_some()
        || s.watermark.is_some()
        || s.sharpen.is_some()
        || s.small_copy.is_some()
        || !matches!(s.resize, crate::Resize::None)
    {
        return Err(Error::Unsupported(
            "A master is the whole photo, flat: it takes no frame, watermark, resize, sharpening or smaller copy. Turn those off, or export without a master.".into(),
        ));
    }
    let upright = geometry::orient(img, meta.orientation);
    let (w, h) = (upright.width as u32, upright.height as u32);
    let samples: Vec<u16> = upright
        .rgb
        .par_iter()
        .map(|&v| (curve.encode(f64::from(v)) * 65535.0).round() as u16)
        .collect();
    let dirs = exif::export_dirs(
        meta,
        s.metadata,
        &s.tags,
        Some(exif::Output {
            width: w,
            height: h,
            srgb: false,
            jpeg: false,
        }),
    );
    let bytes = tiff_file::encode(
        &tiff_file::Samples::U16(samples),
        w,
        h,
        &curve.icc_profile(),
        dirs.as_ref(),
    )
    .map_err(Error::Encode)?;
    let mut warnings = Vec::new();
    let bytes = if matches!(
        s.metadata,
        crate::MetadataPolicy::All | crate::MetadataPolicy::AllExceptLocation
    ) {
        let e = crate::embed::embed(Format::Tiff, bytes, &s.tags)?;
        warnings = e.warnings;
        e.bytes
    } else {
        bytes
    };
    amb_presets::files::write_atomic(path, &bytes).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })?;
    crate::embed::finder_tags(path, s);
    Ok(ExportReport {
        width: upright.width,
        height: upright.height,
        bytes: bytes.len() as u64,
        format: Format::Tiff,
        bit_depth: BitDepth::Sixteen,
        color_space: OutputSpace::ProPhoto,
        quality: 100,
        small: None,
        warnings,
        not_rendered: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo() -> (Image, PhotoMetadata) {
        let mut rgb = Vec::new();
        for i in 0..(8 * 6) {
            let v = i as f32 / 47.0;
            rgb.extend([v, v * 0.5, 0.02]);
        }
        (
            Image {
                width: 8,
                height: 6,
                rgb,
            },
            PhotoMetadata::default(),
        )
    }

    #[test]
    fn the_log_curve_round_trips() {
        for x in [0.0, 0.001, 0.0078125, 0.01, 0.18, 1.0, 16.0, 200.0] {
            let back = acescct_decode(acescct_encode(x));
            assert!((back - x).abs() < 1e-4 * x.max(1.0), "{x}: {back}");
        }
        // Mid grey 0.18 is code 0.4135 in ACEScct.
        assert!((acescct_encode(0.18) - 0.413_588).abs() < 1e-4);
        // Code 1.0 is about 222 times white.
        assert!((MasterCurve::Log.top() - 222.86).abs() < 0.1);
    }

    #[test]
    fn the_log_profile_reads_back_as_the_curve() {
        let icc = MasterCurve::Log.icc_profile();
        let p = amb_color::icc::parse(&icc).expect("a matrix/TRC profile");
        let top = MasterCurve::Log.top();
        for code in [0.2, 0.4, 0.5547, 0.8] {
            // The profile's linear value, with the colorants' scale. A 16-bit
            // table has steps of `top / 65535` in linear light.
            let lin = p.curves[1].to_linear(code) * top;
            let want = acescct_decode(code);
            assert!(
                (lin - want).abs() < 2.0 * top / 65535.0,
                "{code}: {lin} {want}"
            );
        }
        assert!(amb_color::icc::parse(&MasterCurve::Linear.icc_profile()).is_some());
    }

    #[test]
    fn a_linear_master_is_16_bit_with_its_profile() {
        let (img, meta) = photo();
        let dir = std::env::temp_dir().join(format!("amb-master-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("m.tif");
        let s = ExportSettings::new(Format::Tiff);
        let r = export(&img, &meta, &s, MasterCurve::Linear, &path).unwrap();
        assert_eq!(r.bit_depth, BitDepth::Sixteen);
        let bytes = std::fs::read(&path).unwrap();
        let mut dec = tiff::decoder::Decoder::new(std::io::Cursor::new(&bytes)).unwrap();
        assert_eq!(dec.colortype().unwrap(), tiff::ColorType::RGB(16));
        let icc = dec
            .get_tag_u8_vec(tiff::tags::Tag::IccProfile)
            .expect("the ICC tag");
        assert_eq!(&icc[36..40], b"acsp");
        let tiff::decoder::DecodingResult::U16(data) = dec.read_image().unwrap() else {
            panic!("not 16-bit");
        };
        // Scene white 1.0 is 65535; 0.5 is half.
        assert_eq!(data[(8 * 6 - 1) * 3], 65535);
        assert!((i32::from(data[(8 * 6 - 1) * 3 + 1]) - 32768).abs() <= 1);
        // A frame is refused.
        let mut framed = s.clone();
        framed.resize = crate::Resize::LongEdge(100);
        assert!(export(&img, &meta, &framed, MasterCurve::Log, &path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
