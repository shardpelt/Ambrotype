// SPDX-License-Identifier: GPL-3.0-or-later
//! Raw decoding into linear camera RGB, via `rawler` (pure Rust).
//!
//! rawler handles container parsing, decompression and black/white scaling;
//! demosaicing is ours: RCD for Bayer sensors ([`crate::rcd`]) and
//! Markesteijn for X-Trans ([`crate::xtrans`]), with rawler's for anything
//! else. Colour (white balance, camera matrix) is done by our pipeline.

use std::path::Path;

use amb_color::matrix::{Mat3, PROPHOTO_TO_XYZ_D50, apply3, invert3_or_identity, mul3, xy_to_xyz};
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rayon::prelude::*;

use crate::{Error, camera_colour, dng_opcodes};

mod claimed;
mod embedded;
mod endless;
mod jxl_size;
mod metadata;
mod panasonic;
mod preview;

pub use embedded::EmbeddedCurve;
pub use metadata::{Gps, PhotoMetadata, Ratio, read_metadata, read_shot};
use metadata::{calibration_matrices, color_matrix};
pub use preview::{embedded_preview, embedded_thumbnail, raw_size};

/// The most a DNG's `BaselineExposure` may brighten or darken, in stops: as
/// far as a half float's range above white (an HDR merge's) reaches.
const MAX_BASELINE_STOPS: f32 = 16.0;

/// Linear camera-space image, scaled so the sensor white level is 1.0.
#[derive(Clone)]
pub struct CameraImage {
    pub width: usize,
    pub height: usize,
    /// Interleaved RGB, row-major.
    pub rgb: Vec<f32>,
    /// XYZ → camera matrix (D65 calibration preferred).
    pub xyz_to_cam: Mat3,
    /// The camera's matrices for each of its calibration illuminants
    /// (temperature in kelvin, XYZ → camera), coolest first. With two, the
    /// white balance picks the mix, as the DNG specification says
    /// ([`CameraImage::xyz_to_cam_at`]); otherwise `xyz_to_cam` is used.
    pub matrices: Vec<(f64, Mat3)>,
    /// Camera RGB of the as-shot white (green normalised to 1).
    pub as_shot_neutral: [f64; 3],
    /// Level at which each channel clips ([`clip_levels`]); infinity when it doesn't.
    pub clip: [f32; 3],
    /// Partly clipped pixels were rebuilt ([`crate::highlights`]): only
    /// pixels with every channel clipped are made neutral.
    pub highlights_rebuilt: bool,
    /// A rendered image (JPEG, PNG, TIFF, WebP) rather than a raw: already
    /// white-balanced and toned ([`crate::raster`]).
    pub rendered: bool,
    pub make: String,
    pub model: String,
    /// Lens and exposure metadata for lens-profile matching.
    pub shot: amb_lens::ShotInfo,
    /// Metadata carried into exports (EXIF), including the orientation.
    pub metadata: PhotoMetadata,
    /// A DNG's embedded profile curve, which stands in for our base curve
    /// when the edit picks that profile ([`crate::base_curve::embedded`]).
    pub embedded_curve: Option<EmbeddedCurve>,
    /// How many of the photo's own pixels one of these is across: 1 at full
    /// size, more in a smaller copy ([`downscale`]), which sharpens less.
    pub shrunk: f32,
}

/// Photo metadata for exports. Values keep their EXIF form.
/// Raw file extensions we open (lower case).
pub const RAW_EXTENSIONS: [&str; 21] = [
    "dng", "nef", "nrw", "cr2", "cr3", "crw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef",
    "srw", "3fr", "iiq", "erf", "mef", "mos", "kdc", "dcr",
];

/// Whether `path` has a raw file extension.
pub fn is_raw_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Open a photo: a raw file, or a rendered image by its extension
/// ([`crate::raster`]), turned as its sidecar says when it was turned in the
/// library ([`crate::orientation`]).
pub fn load(path: &Path) -> Result<CameraImage, Error> {
    let mut img = load_file(path, None)?;
    if let Some(o) = crate::orientation::from_sidecar(path) {
        img.metadata.orientation = o;
    }
    Ok(img)
}

pub(crate) fn load_file(
    path: &Path,
    denoise: Option<&crate::raw_denoise::Denoise<'_>>,
) -> Result<CameraImage, Error> {
    if crate::raster::is_raster(path) {
        return crate::raster::load(path);
    }
    crate::decode::guarded("raw file", || load_raw(path, denoise))
}

fn load_raw(
    path: &Path,
    denoise: Option<&crate::raw_denoise::Denoise<'_>>,
) -> Result<CameraImage, Error> {
    let src = endless::source(path)?;
    // The size from the header first: decoding allocates the whole sensor.
    preview::check_header(path)?;
    let mut raw = rawler::decode(&src, &rawler::decoders::RawDecodeParams::default())
        .map_err(|e| Error::Decode(e.to_string()))?;
    check_levels(&raw.whitelevel, &raw.blacklevel)?;
    let sensor = panasonic::apply_crop(path, &mut raw);
    if raw.cpp == 1 && raw.cfa_is_four_color() {
        return Err(Error::Unsupported(
            "four-colour CFA sensors are not supported yet".into(),
        ));
    }
    let (xyz_to_cam, matrices) = colour_matrices(path, &raw)?;

    let develop = RawDevelop::new_with(&[
        ProcessingStep::Rescale,
        ProcessingStep::Demosaic,
        ProcessingStep::FujiRotate,
        ProcessingStep::CropActiveArea,
        ProcessingStep::CropDefault,
    ]);
    let developed = match develop_xtrans(&raw)? {
        Some(xtrans) => xtrans,
        None => match develop_bayer(&raw, denoise)? {
            Some(bayer) => bayer,
            None => developed(
                develop
                    .develop_intermediate(&raw)
                    .map_err(|e| Error::Decode(e.to_string()))?,
            )?,
        },
    };
    let (width, height, mut rgb) = developed;
    // A floating-point DNG (an HDR merge) keeps its range above white with a
    // WhiteLevel over 1, which rawler divided by, and a BaselineExposure
    // that makes up for it. Lightroom applies both, so we do too.
    if matches!(raw.data, rawler::rawimage::RawImageData::Float(_)) {
        let gain = baseline_exposure(path).exp2();
        if gain != 1.0 {
            rgb.par_iter_mut().for_each(|v| *v *= gain);
        }
    }
    // A DNG's own corrections: lens shading now, its lens warp and vignette
    // as the photo's built-in lens correction (applied in the lens pass).
    let opcodes = read_opcodes(path);
    let placement = placement(&raw, width, height);
    let gain_maps: Vec<&dng_opcodes::GainMap> = opcodes
        .iter()
        .filter_map(|o| match o {
            dng_opcodes::Opcode::GainMap(m) => Some(m),
            _ => None,
        })
        .collect();
    if !gain_maps.is_empty() {
        use rawler::imgop::sensor::SensorType;
        use rawler::rawimage::RawPhotometricInterpretation as P;
        let (ax, ay) = raw.active_area.map_or((0, 0), |a| (a.p.x, a.p.y));
        match &raw.photometric {
            P::Cfa(c) if c.sensor == SensorType::Bayer => {
                let colour = |r: usize, col: usize| c.cfa.color_at(r + ay, col + ax);
                dng_opcodes::apply_gain_maps(
                    &mut rgb,
                    width,
                    height,
                    &gain_maps,
                    placement,
                    Some(&colour),
                );
            }
            P::LinearRaw => {
                dng_opcodes::apply_gain_maps(&mut rgb, width, height, &gain_maps, placement, None)
            }
            _ => {}
        }
    }
    // Else the distortion correction the camera's maker keeps in the raw (what
    // its JPEGs show).
    let embedded = dng_opcodes::correction(&opcodes, placement, width, height)
        .or_else(|| crate::sony::correction(path, placement, width, height))
        .or_else(|| crate::maker_lens::correction(path, placement, width, height));

    // As-shot white: rawler stores multipliers (1 / neutral). Fall back to D65.
    let wb = raw.wb_coeffs;
    let as_shot_neutral = if wb[..3].iter().all(|c| c.is_finite() && *c > 0.0) {
        let n = [
            1.0 / f64::from(wb[0]),
            1.0 / f64::from(wb[1]),
            1.0 / f64::from(wb[2]),
        ];
        [n[0] / n[1], 1.0, n[2] / n[1]]
    } else {
        neutral_for_xy(&xyz_to_cam, 0.3127, 0.3290)
    };

    let (mut shot, mut metadata) = read_metadata(path).unwrap_or_else(|_| {
        (
            amb_lens::ShotInfo {
                camera_make: raw.clean_make.clone(),
                camera_model: raw.clean_model.clone(),
                ..Default::default()
            },
            PhotoMetadata {
                make: raw.clean_make.clone(),
                model: raw.clean_model.clone(),
                orientation: orientation_code(raw.orientation),
                ..Default::default()
            },
        )
    });

    shot.embedded = embedded;
    shot.sensor = sensor.filter(|s| *s != (1.0, 1.0));
    // Some formats only carry the orientation in the decoder's own field.
    if metadata.orientation == 1 {
        metadata.orientation = orientation_code(raw.orientation);
    }

    let clip = clip_levels(&rgb);
    // Channels that clipped where others didn't, rebuilt from those others.
    let rebuilt = crate::highlights::reconstruct(&mut rgb, width, height, clip, as_shot_neutral);
    Ok(CameraImage {
        width,
        height,
        rgb,
        clip,
        rendered: false,
        xyz_to_cam,
        matrices,
        highlights_rebuilt: rebuilt > 0,
        embedded_curve: embedded::embedded_curve(path),
        shrunk: 1.0,
        as_shot_neutral,
        make: raw.clean_make.clone(),
        model: raw.clean_model.clone(),
        shot,
        metadata,
    })
}

/// XYZ → camera: the main matrix, and those of the calibration illuminants.
/// Our own fit for the cameras it lists ([`camera_colour`]); a DNG names its
/// own, and any other raw has rawler's.
fn colour_matrices(path: &Path, raw: &rawler::RawImage) -> Result<(Mat3, Vec<(f64, Mat3)>), Error> {
    let dng = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dng"));
    if let (false, Some(c)) = (dng, camera_colour::of(&raw.clean_make, &raw.clean_model)) {
        let pair = camera_colour::ILLUMINANTS.into_iter().zip(c.color);
        return Ok((c.color[1], pair.collect()));
    }
    Ok((color_matrix(raw)?, calibration_matrices(raw)))
}

/// The opcodes in a DNG's `OpcodeList2` and `OpcodeList3`, in that order
/// (none for other raws, or when they can't be read).
fn read_opcodes(path: &Path) -> Vec<dng_opcodes::Opcode> {
    use rawler::decoders::WellKnownIFD;
    use rawler::formats::tiff::Value;
    use rawler::tags::DngTag;
    let read = || -> Option<Vec<dng_opcodes::Opcode>> {
        let src = endless::source(path).ok()?;
        let decoder = rawler::get_decoder(&src).ok()?;
        let ifd = decoder.ifd(WellKnownIFD::VirtualDngRawTags).ok()??;
        let mut out = Vec::new();
        for tag in [DngTag::OpcodeList2, DngTag::OpcodeList3] {
            if let Some(Value::Undefined(b) | Value::Byte(b)) = ifd.get_entry(tag).map(|e| &e.value)
            {
                out.extend(dng_opcodes::parse(b));
            }
        }
        Some(out)
    };
    crate::decode::guarded("raw file", || Ok(read().unwrap_or_default())).unwrap_or_else(|e| {
        eprintln!(
            "{}: opened without its DNG corrections. {e}",
            path.display()
        );
        Vec::new()
    })
}

/// A DNG's `BaselineExposure` in stops, within [`MAX_BASELINE_STOPS`]; 0 for
/// other raws or when it can't be read.
fn baseline_exposure(path: &Path) -> f32 {
    use rawler::decoders::WellKnownIFD;
    use rawler::tags::DngTag;
    let read = || -> Option<f32> {
        let src = endless::source(path).ok()?;
        let decoder = rawler::get_decoder(&src).ok()?;
        let ifd = decoder.ifd(WellKnownIFD::VirtualDngRootTags).ok()??;
        ifd.get_entry(DngTag::BaselineExposure)?
            .value
            .get_f32(0)
            .ok()?
    };
    std::panic::catch_unwind(read)
        .ok()
        .flatten()
        .filter(|v| v.is_finite())
        .map_or(0.0, |v| v.clamp(-MAX_BASELINE_STOPS, MAX_BASELINE_STOPS))
}

/// Where the developed photo sits in the image DNG opcodes describe (the
/// active area), from the default crop rawler applied.
fn placement(raw: &rawler::RawImage, width: usize, height: usize) -> dng_opcodes::Placement {
    let stage = raw
        .active_area
        .map_or((raw.width, raw.height), |a| (a.d.w, a.d.h));
    let origin = match (raw.crop_area, raw.active_area) {
        (Some(c), Some(a)) => (c.p.x.saturating_sub(a.p.x), c.p.y.saturating_sub(a.p.y)),
        (Some(c), None) => (c.p.x, c.p.y),
        _ => (0, 0),
    };
    // Something else cropped it (an X-Trans rotation): assume centred.
    if origin.0 + width > stage.0 || origin.1 + height > stage.1 {
        return dng_opcodes::Placement {
            stage,
            origin: (
                stage.0.saturating_sub(width) / 2,
                stage.1.saturating_sub(height) / 2,
            ),
        };
    }
    dng_opcodes::Placement { stage, origin }
}

/// Width, height and interleaved RGB of a developed image.
type Developed = (usize, usize, Vec<f32>);

fn developed(intermediate: Intermediate) -> Result<Developed, Error> {
    let (width, height, rgb) = match intermediate {
        Intermediate::ThreeColor(pixels) => (pixels.dim().w, pixels.dim().h, pixels.flatten()),
        Intermediate::Monochrome(pixels) => {
            let rgb = pixels.data.iter().flat_map(|v| [*v, *v, *v]).collect();
            (pixels.dim().w, pixels.dim().h, rgb)
        }
        Intermediate::FourColor(_) => {
            return Err(Error::Unsupported(
                "four-colour images are not supported yet".into(),
            ));
        }
    };
    // An empty crop or active area: nothing to render, and the pipeline
    // panics on it.
    if width == 0 || height == 0 {
        return Err(Error::Decode(
            "Couldn't read this raw file: the file looks damaged.".into(),
        ));
    }
    Ok((width, height, rgb))
}

/// A sensor's samples, its width and height, and its colour pattern.
type Mosaic = (Vec<f32>, usize, usize, rawler::CFA);

/// The sensor's mosaic, black/white scaled, cut to its active area, with
/// the colour pattern from the area's top-left; `None` for a sensor of
/// another kind.
fn mosaic(
    raw: &rawler::RawImage,
    sensor: rawler::imgop::sensor::SensorType,
) -> Result<Option<Mosaic>, Error> {
    use rawler::rawimage::RawPhotometricInterpretation;
    let RawPhotometricInterpretation::Cfa(config) = &raw.photometric else {
        return Ok(None);
    };
    if config.sensor != sensor
        || !config.cfa.is_rgb()
        || raw.cpp != 1
        || raw.fuji_rotation_width.is_some()
    {
        return Ok(None);
    }
    let Intermediate::Monochrome(mosaic) = RawDevelop::new_with(&[ProcessingStep::Rescale])
        .develop_intermediate(raw)
        .map_err(|e| Error::Decode(e.to_string()))?
    else {
        return Ok(None);
    };
    // An active area outside the sensor means the whole sensor.
    let (x, y0, w, h) = raw
        .active_area
        .and_then(|a| clamp_rect((a.p.x, a.p.y, a.d.w, a.d.h), mosaic.width, mosaic.height))
        .unwrap_or((0, 0, mosaic.width, mosaic.height));
    let cfa = config.cfa.shift(x, y0);
    let mut samples = Vec::with_capacity(w * h);
    for y in 0..h {
        let start = (y0 + y) * mosaic.width + x;
        samples.extend_from_slice(&mosaic.data[start..start + w]);
    }
    Ok(Some((samples, w, h, cfa)))
}

/// The default crop rawler would apply after the active area, on a
/// developed `w × h` image.
fn crop_default(raw: &rawler::RawImage, w: usize, h: usize, mut rgb: Vec<f32>) -> Developed {
    let rel = |crop: rawler::imgop::Rect| match &raw.active_area {
        // Relative to the active area; outside it is no crop.
        Some(a) => Some((
            crop.p.x.checked_sub(a.p.x)?,
            crop.p.y.checked_sub(a.p.y)?,
            crop.d.w,
            crop.d.h,
        )),
        None => Some((crop.p.x, crop.p.y, crop.d.w, crop.d.h)),
    };
    let rect = raw
        .crop_area
        .or(raw.active_area)
        .and_then(rel)
        .and_then(|r| clamp_rect(r, w, h));
    if let Some((x, y0, cw, ch)) = rect
        && (cw, ch) != (w, h)
    {
        // In place: each cropped row moves to or before where it was.
        let row = cw * 3;
        for (i, y) in (y0..y0 + ch).enumerate() {
            let start = (y * w + x) * 3;
            rgb.copy_within(start..start + row, i * row);
        }
        rgb.truncate(ch * row);
        rgb.shrink_to_fit();
        return (cw, ch, rgb);
    }
    (w, h, rgb)
}

/// A rectangle `(x, y, width, height)` cut to a `w × h` picture; `None`
/// when nothing is left of it (a crop or active area a damaged file puts
/// outside the picture), which callers take as "the whole picture".
fn clamp_rect(
    r: (usize, usize, usize, usize),
    w: usize,
    h: usize,
) -> Option<(usize, usize, usize, usize)> {
    let (x0, y0) = (r.0.min(w), r.1.min(h));
    let (x1, y1) = (
        r.0.saturating_add(r.2).min(w),
        r.1.saturating_add(r.3).min(h),
    );
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

/// X-Trans sensors: our Markesteijn demosaic instead of rawler's bilinear
/// one, then the same default crop rawler would apply.
fn develop_xtrans(raw: &rawler::RawImage) -> Result<Option<Developed>, Error> {
    let Some((samples, w, h, cfa)) = mosaic(raw, rawler::imgop::sensor::SensorType::Xtrans)? else {
        return Ok(None);
    };
    let pattern: crate::xtrans::Pattern =
        std::array::from_fn(|r| std::array::from_fn(|c| cfa.color_at(r, c) as u8));
    let rgb = crate::xtrans::demosaic(&samples, w, h, &pattern);
    drop(samples);
    Ok(Some(crop_default(raw, w, h, rgb)))
}

/// Bayer sensors: RCD instead of rawler's PPG, worked at the as-shot white
/// balance, then the same default crop rawler would apply.
fn develop_bayer(
    raw: &rawler::RawImage,
    denoise: Option<&crate::raw_denoise::Denoise<'_>>,
) -> Result<Option<Developed>, Error> {
    let Some((samples, w, h, cfa)) = mosaic(raw, rawler::imgop::sensor::SensorType::Bayer)? else {
        return Ok(None);
    };
    let pattern: crate::rcd::Pattern =
        std::array::from_fn(|r| std::array::from_fn(|c| cfa.color_at(r, c) as u8));
    // rawler's multipliers, green 1; none known: as they are.
    let c = raw.wb_coeffs;
    let wb = if c[..3].iter().all(|v| v.is_finite() && *v > 0.0) {
        [c[0] / c[1], 1.0, c[2] / c[1]]
    } else {
        [1.0; 3]
    };
    let rgb = match denoise {
        Some(d) => d.bayer(&samples, (w, h), pattern, wb)?,
        None => crate::rcd::demosaic(&samples, w, h, &pattern, wb),
    };
    drop(samples);
    Ok(Some(crop_default(raw, w, h, rgb)))
}

/// The sensor's white level must be above its black level on every channel,
/// or the rescale divides by zero (NaN) or flips the picture.
fn check_levels(
    white: &rawler::rawimage::WhiteLevel,
    black: &rawler::rawimage::BlackLevel,
) -> Result<(), Error> {
    let (white, black) = (white.as_vec(), black.as_vec());
    let n = white.len().max(black.len());
    if white.is_empty() || black.is_empty() {
        return Ok(());
    }
    let bad = (0..n).any(|i| {
        let (w, b) = (white[i % white.len()], black[i % black.len()]);
        !(w.is_finite() && b.is_finite() && w > b)
    });
    if bad {
        return Err(Error::Decode(
            "this raw file's white level is not above its black level, so it can't be developed"
                .into(),
        ));
    }
    Ok(())
}

/// Area-average downscale of camera RGB so the long edge is at most `max_edge`.
pub fn downscale(img: &CameraImage, max_edge: usize) -> CameraImage {
    let long = img.width.max(img.height);
    let factor = long.div_ceil(max_edge.max(1)).max(1);
    if factor == 1 {
        return img.with_pixels(img.rgb.clone(), img.width, img.height);
    }
    let (w, h, rgb) = crate::math::block_average(&img.rgb, img.width, img.height, factor);
    CameraImage {
        shrunk: img.shrunk * factor as f32,
        ..img.with_pixels(rgb, w, h)
    }
}

impl CameraImage {
    /// The same photo (colour data and metadata) with other pixels.
    pub fn with_pixels(&self, rgb: Vec<f32>, width: usize, height: usize) -> CameraImage {
        CameraImage {
            width,
            height,
            rgb,
            xyz_to_cam: self.xyz_to_cam,
            matrices: self.matrices.clone(),
            highlights_rebuilt: self.highlights_rebuilt,
            embedded_curve: self.embedded_curve.clone(),
            shrunk: self.shrunk,
            as_shot_neutral: self.as_shot_neutral,
            clip: self.clip,
            rendered: self.rendered,
            make: self.make.clone(),
            model: self.model.clone(),
            shot: self.shot.clone(),
            metadata: self.metadata.clone(),
        }
    }
}

/// Where each channel clips: the level its brightest values pile up at, or
/// infinity when nothing piles up. Sensors saturate at slightly different
/// levels per channel and camera, and demosaicing blurs the edge, so this is
/// read from the image rather than taken from the white level.
pub fn clip_levels(rgb: &[f32]) -> [f32; 3] {
    // Histogram of the top 30% of each channel's range; a clip is a spike in
    // the top 10% well above the counts lower down.
    const BINS: usize = 120;
    let step = (rgb.len() / 3 / 2_000_000).max(1);
    let mut out = [f32::INFINITY; 3];
    for (ch, slot) in out.iter_mut().enumerate() {
        let values = || rgb.chunks_exact(3).step_by(step).map(|p| p[ch]);
        let max = values().fold(0.0f32, f32::max);
        if max <= 0.25 {
            continue;
        }
        let lo = 0.7 * max;
        let width = (max - lo) / BINS as f32;
        let mut hist = [0usize; BINS];
        let mut n = 0usize;
        for v in values() {
            n += 1;
            if v >= lo {
                hist[(((v - lo) / width) as usize).min(BINS - 1)] += 1;
            }
        }
        let baseline = hist[..BINS / 3].iter().sum::<usize>() as f64 / (BINS / 3) as f64;
        let (peak, count) = hist
            .iter()
            .enumerate()
            .skip(BINS * 2 / 3)
            .max_by_key(|(_, c)| **c)
            .unwrap();
        if *count as f64 >= n as f64 * 5e-5 && *count as f64 > 5.0 * baseline.max(1.0) {
            *slot = lo + peak as f32 * width;
        }
    }
    out
}

fn orientation_code(o: rawler::decoders::Orientation) -> u16 {
    use rawler::decoders::Orientation as O;
    match o {
        O::Normal | O::Unknown => 1,
        O::HorizontalFlip => 2,
        O::Rotate180 => 3,
        O::VerticalFlip => 4,
        O::Transpose => 5,
        O::Rotate90 => 6,
        O::Transverse => 7,
        O::Rotate270 => 8,
    }
}

/// Camera RGB of a white with chromaticity (x, y), green normalised to 1.
impl CameraImage {
    /// XYZ → camera for a white of `temp` kelvin: the two calibration
    /// illuminants' matrices mixed by inverse temperature (the cooler one's
    /// alone at or below its temperature), or the one matrix there is.
    pub fn xyz_to_cam_at(&self, temp: f64) -> Mat3 {
        let (Some(lo), Some(hi)) = (self.matrices.first(), self.matrices.last()) else {
            return self.xyz_to_cam;
        };
        if self.matrices.len() < 2 || lo.0 >= hi.0 {
            return self.xyz_to_cam;
        }
        mix(&lo.1, &hi.1, cooler_share(temp, lo.0, hi.0))
    }

    /// White-balanced camera RGB → XYZ D50 for a white of `temp` kelvin:
    /// Lightroom's for the cameras fitted to it, else what the calibration
    /// matrices give. `None` when their illuminants aren't known.
    fn forward_at(&self, temp: f64) -> Option<Mat3> {
        let (lo, hi) = (self.matrices.first()?, self.matrices.last()?);
        let (a, b, [cool, warm]) = match camera_colour::of(&self.make, &self.model) {
            Some(c) => (c.forward[0], c.forward[1], camera_colour::ILLUMINANTS),
            None => (
                camera_colour::forward(&lo.1, lo.0),
                camera_colour::forward(&hi.1, hi.0),
                [lo.0, hi.0],
            ),
        };
        Some(if cool < warm {
            mix(&a, &b, cooler_share(temp, cool, warm))
        } else {
            b
        })
    }

    /// Camera RGB of a white with chromaticity (x, y), green = 1.
    pub fn neutral_for(&self, x: f64, y: f64) -> [f64; 3] {
        let temp = amb_color::temperature::xy_to_temp_tint(x, y).temperature;
        neutral_for_xy(&self.xyz_to_cam_at(temp), x, y)
    }

    /// Chromaticity of a camera-space white. The matrix depends on it, so
    /// it is found by iteration, as the DNG specification describes.
    pub fn white_xy(&self, neutral: [f64; 3]) -> (f64, f64) {
        if self.matrices.len() < 2 {
            return xy_for_neutral(&self.xyz_to_cam, neutral);
        }
        let (mut x, mut y) = (0.3457, 0.3585);
        for _ in 0..30 {
            let temp = amb_color::temperature::xy_to_temp_tint(x, y).temperature;
            let (nx, ny) = xy_for_neutral(&self.xyz_to_cam_at(temp), neutral);
            if !(nx.is_finite() && ny.is_finite()) {
                break;
            }
            let done = (nx - x).abs() + (ny - y).abs() < 1e-7;
            (x, y) = (nx, ny);
            if done {
                break;
            }
        }
        (x, y)
    }

    /// Camera RGB → linear ProPhoto for white balance `neutral`, with the
    /// matrix for that white. A raw's white balance scales the camera's own
    /// channels, the smallest gain 1, before the forward matrix, as
    /// Lightroom does (trial, 2026-12-13).
    pub fn to_prophoto(&self, neutral: [f64; 3]) -> Mat3 {
        let (x, y) = self.white_xy(neutral);
        let temp = amb_color::temperature::xy_to_temp_tint(x, y).temperature;
        match self.forward_at(temp) {
            Some(fm) if !self.rendered && neutral.iter().all(|n| *n > 0.0) => {
                let top = neutral[0].max(neutral[1]).max(neutral[2]);
                let m = mul3(&invert3_or_identity(&PROPHOTO_TO_XYZ_D50), &fm);
                m.map(|row| std::array::from_fn(|c| row[c] * top / neutral[c]))
            }
            _ => self.to_prophoto_adapted(neutral),
        }
    }

    /// The same by adapting the white instead, for a rendered image, whose
    /// channels aren't a camera's, and a converted negative.
    pub fn to_prophoto_adapted(&self, neutral: [f64; 3]) -> Mat3 {
        let (x, y) = self.white_xy(neutral);
        let temp = amb_color::temperature::xy_to_temp_tint(x, y).temperature;
        crate::pipeline::camera_to_prophoto(&self.xyz_to_cam_at(temp), neutral)
    }
}

/// The cooler of two calibration illuminants' share at `temp` kelvin: linear
/// in inverse temperature, as the DNG specification mixes them.
fn cooler_share(temp: f64, cool: f64, warm: f64) -> f64 {
    let inv = |t: f64| 1.0 / t.max(1.0);
    ((inv(temp) - inv(warm)) / (inv(cool) - inv(warm))).clamp(0.0, 1.0)
}

fn mix(a: &Mat3, b: &Mat3, w: f64) -> Mat3 {
    std::array::from_fn(|r| std::array::from_fn(|c| w * a[r][c] + (1.0 - w) * b[r][c]))
}

pub fn neutral_for_xy(xyz_to_cam: &Mat3, x: f64, y: f64) -> [f64; 3] {
    let n = apply3(xyz_to_cam, xy_to_xyz(x, y));
    [n[0] / n[1], 1.0, n[2] / n[1]]
}

/// Chromaticity of a camera-space white (the inverse of [`neutral_for_xy`]).
pub fn xy_for_neutral(xyz_to_cam: &Mat3, neutral: [f64; 3]) -> (f64, f64) {
    let xyz = apply3(&invert3_or_identity(xyz_to_cam), neutral);
    let sum = xyz[0] + xyz[1] + xyz[2];
    (xyz[0] / sum, xyz[1] / sum)
}

trait CfaExt {
    fn cfa_is_four_color(&self) -> bool;
}

impl CfaExt for rawler::RawImage {
    fn cfa_is_four_color(&self) -> bool {
        match &self.photometric {
            rawler::rawimage::RawPhotometricInterpretation::Cfa(config) => {
                config.cfa.unique_colors() == 4
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod crop_tests {
    use super::clamp_rect;

    #[test]
    fn a_rectangle_outside_the_picture_is_cut_or_dropped() {
        assert_eq!(
            clamp_rect((10, 10, 80, 80), 100, 100),
            Some((10, 10, 80, 80))
        );
        assert_eq!(
            clamp_rect((90, 0, 50, 100), 100, 100),
            Some((90, 0, 10, 100))
        );
        // Wholly outside, empty, or so large its end overflows.
        assert_eq!(clamp_rect((200, 0, 50, 50), 100, 100), None);
        assert_eq!(clamp_rect((0, 0, 0, 50), 100, 100), None);
        assert_eq!(clamp_rect((usize::MAX, 0, usize::MAX, 5), 100, 100), None);
        assert_eq!(
            clamp_rect((0, 0, usize::MAX, 5), 100, 100),
            Some((0, 0, 100, 5))
        );
    }
}

#[cfg(test)]
mod thumbnail_tests {
    /// Runs on real files when given: AMB_TEST_RAWS=a.nef:b.cr3 (none are in the repo).
    #[test]
    fn embedded_thumbnails_of_real_raws() {
        let Ok(list) = std::env::var("AMB_TEST_RAWS") else {
            return;
        };
        for path in list.split(':') {
            let start = std::time::Instant::now();
            let t = super::embedded_thumbnail(std::path::Path::new(path), 256).unwrap();
            let t = t.unwrap_or_else(|| panic!("{path}: no embedded preview"));
            assert!(
                t.width().max(t.height()) <= 256 && t.width().min(t.height()) > 64,
                "{path}"
            );
            if let Ok(dir) = std::env::var("AMB_TEST_OUT") {
                let name = std::path::Path::new(path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string();
                t.save(format!("{dir}/{name}.thumb.png")).unwrap();
            }
            eprintln!(
                "{path}: {}x{} in {:?}",
                t.width(),
                t.height(),
                start.elapsed()
            );
        }
    }
}

#[cfg(test)]
mod matrix_tests {
    use super::*;

    /// A camera with an illuminant-A and a D65 matrix (made up, but shaped
    /// like a real one's).
    fn camera() -> CameraImage {
        let d65: Mat3 = [
            [0.70, -0.20, -0.05],
            [-0.40, 1.20, 0.20],
            [-0.08, 0.15, 0.60],
        ];
        let a: Mat3 = [
            [0.85, -0.30, -0.02],
            [-0.45, 1.25, 0.22],
            [-0.05, 0.25, 0.75],
        ];
        CameraImage {
            width: 1,
            height: 1,
            rgb: vec![0.5; 3],
            xyz_to_cam: d65,
            matrices: vec![(2856.0, a), (6504.0, d65)],
            highlights_rebuilt: false,
            embedded_curve: None,
            shrunk: 1.0,
            as_shot_neutral: [1.0; 3],
            clip: [f32::INFINITY; 3],
            rendered: false,
            make: "Test".into(),
            model: "Two matrices".into(),
            shot: Default::default(),
            metadata: Default::default(),
        }
    }

    #[test]
    fn the_matrix_follows_the_white() {
        let img = camera();
        assert_eq!(img.xyz_to_cam_at(2000.0), img.matrices[0].1);
        assert_eq!(img.xyz_to_cam_at(2856.0), img.matrices[0].1);
        assert_eq!(img.xyz_to_cam_at(9000.0), img.matrices[1].1);
        // Halfway in inverse temperature, halfway between the matrices.
        let mid = 2.0 / (1.0 / 2856.0 + 1.0 / 6504.0);
        let m = img.xyz_to_cam_at(mid);
        assert!((m[0][0] - 0.775).abs() < 1e-9, "{}", m[0][0]);
    }

    #[test]
    fn whites_round_trip_through_the_mixed_matrix() {
        let img = camera();
        for (t, tint) in [(2900.0, 0.0), (4300.0, 10.0), (6500.0, -5.0)] {
            let (x, y) = amb_color::temperature::temp_tint_to_xy(t, tint);
            let n = img.neutral_for(x, y);
            let (bx, by) = img.white_xy(n);
            assert!(
                (bx - x).abs() < 1e-5 && (by - y).abs() < 1e-5,
                "{t}: {bx},{by} vs {x},{y}"
            );
            // That white comes out neutral.
            let m = img.to_prophoto(n);
            let out = apply3(&m, n);
            assert!(
                (out[0] - out[1]).abs() < 1e-6 && (out[2] - out[1]).abs() < 1e-6,
                "{out:?}"
            );
        }
        // One matrix: as before.
        let mut one = camera();
        one.matrices.clear();
        let n = [0.5, 1.0, 0.7];
        assert_eq!(one.white_xy(n), xy_for_neutral(&one.xyz_to_cam, n));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_white_level_not_above_the_black_level_is_refused() {
        use rawler::rawimage::{BlackLevel, WhiteLevel};
        let black = BlackLevel::new(&[100u32], 1, 1, 1);
        assert!(check_levels(&WhiteLevel::new(vec![4095]), &black).is_ok());
        assert!(check_levels(&WhiteLevel::new(vec![100]), &black).is_err());
        assert!(check_levels(&WhiteLevel::new(vec![4095, 50, 4095, 4095]), &black).is_err());
    }

    /// The small synthetic DNG's bytes.
    fn synthetic_dng() -> Vec<u8> {
        use amb_testkit::dng::{LinearImage, encode};
        let mut img = LinearImage::new(16, 12);
        img.data.fill(0.4);
        encode(&img, &Default::default())
    }

    /// A file of its own for one test (`a_crafted…` removes its folder).
    fn temp_dng(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("amb-raw-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// The synthetic DNG with one inline IFD value changed, written to disk.
    fn patched_dng(name: &str, tag: u16, value: u32) -> std::path::PathBuf {
        let mut bytes = synthetic_dng();
        let at = entry_value(&bytes, tag);
        // Inline value, little-endian: a SHORT reads the first two bytes.
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        let dir = std::env::temp_dir().join(format!("amb-raw-crafted-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// Where `tag`'s value is in its entry.
    fn entry_value(bytes: &[u8], tag: u16) -> usize {
        let count = usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
        (0..count)
            .map(|i| 10 + i * 12)
            .find(|&p| u16::from_le_bytes([bytes[p], bytes[p + 1]]) == tag)
            .expect("the tag is in the synthetic DNG")
            + 8
    }

    #[test]
    fn a_crafted_dng_is_refused_not_a_panic() {
        // The unpatched file loads, so the refusals below are the patches'.
        let fine = patched_dng("fine.dng", 274, 1);
        assert!(load(&fine).is_ok());
        for (name, tag, value, says) in [
            // WhiteLevel = BlackLevel (0).
            (
                "white-is-black.dng",
                50717,
                0,
                "white level is not above its black level",
            ),
            // SamplesPerPixel = 2: the decoder panics, and the panic is caught.
            ("two-samples.dng", 277, 2, "the file looks damaged"),
        ] {
            let path = patched_dng(name, tag, value);
            let e = load(&path).err().expect(name).to_string();
            assert!(e.contains(says), "{name}: {e}");
        }
        let _ = std::fs::remove_dir_all(fine.parent().unwrap());
    }

    /// The synthetic DNG with tags added, each a row of SHORTs.
    fn tagged_dng(name: &str, tags: Tags) -> std::path::PathBuf {
        let mut bytes = synthetic_dng();
        let count = usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
        let mut entries: Vec<[u8; 12]> = bytes[10..10 + 12 * count]
            .chunks_exact(12)
            .map(|e| e.try_into().unwrap())
            .collect();
        for &(tag, values) in tags {
            let mut data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
            if data.len() > 4 {
                let at = bytes.len() as u32;
                bytes.append(&mut data);
                data = at.to_le_bytes().to_vec();
            }
            data.resize(4, 0);
            let mut e = [0; 12];
            e[..2].copy_from_slice(&tag.to_le_bytes());
            e[2..4].copy_from_slice(&3u16.to_le_bytes());
            e[4..8].copy_from_slice(&(values.len() as u32).to_le_bytes());
            e[8..].copy_from_slice(&data);
            entries.push(e);
        }
        entries.sort_by_key(|e| u16::from_le_bytes([e[0], e[1]]));
        let root = (bytes.len() as u32).to_le_bytes();
        bytes.extend((entries.len() as u16).to_le_bytes());
        bytes.extend(entries.concat());
        bytes.extend([0; 4]);
        bytes[4..8].copy_from_slice(&root);
        temp_dng(name, &bytes)
    }

    // DefaultCropOrigin, DefaultCropSize and ActiveArea.
    const CROP_ORIGIN: u16 = 50719;
    const CROP_SIZE: u16 = 50720;
    const ACTIVE_AREA: u16 = 50829;

    /// Tags to add: each a number and its SHORTs.
    type Tags<'a> = &'a [(u16, &'a [u16])];

    #[test]
    fn a_linear_dng_with_nothing_to_show_is_refused() {
        let cases: [(&str, Tags); 3] = [
            (
                "no-crop.dng",
                &[(CROP_ORIGIN, &[0, 0]), (CROP_SIZE, &[0, 0])],
            ),
            ("no-area.dng", &[(ACTIVE_AREA, &[10, 10, 10, 10])]),
            ("half-area.dng", &[(ACTIVE_AREA, &[0, 0])]),
        ];
        for (name, tags) in cases {
            let path = tagged_dng(name, tags);
            let e = load(&path).err().expect(name).to_string();
            assert!(e.contains("looks damaged"), "{name}: {e}");
            std::fs::remove_file(path).unwrap();
        }
        // A real crop still opens, at its size.
        let path = tagged_dng(
            "cropped.dng",
            &[(CROP_ORIGIN, &[2, 2]), (CROP_SIZE, &[8, 6])],
        );
        let img = load(&path).unwrap();
        assert_eq!((img.width, img.height), (8, 6));
        // No rows: ImageLength (inline) zeroed.
        let mut bytes = synthetic_dng();
        let at = entry_value(&bytes, 257);
        bytes[at..at + 4].fill(0);
        let path = temp_dng("no-rows.dng", &bytes);
        assert!(load(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_dng_with_a_singular_colour_matrix_is_refused() {
        // Every numerator of ColorMatrix1 zero.
        let mut bytes = synthetic_dng();
        let at = entry_value(&bytes, 50721);
        let data = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        for number in bytes[data..data + 9 * 8].chunks_exact_mut(8) {
            number[..4].fill(0);
        }
        let path = temp_dng("flat-matrix.dng", &bytes);
        let e = load(&path).err().expect("refused").to_string();
        assert!(e.contains("colour profile is damaged"), "{e}");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_mosaics_crop_or_area_outside_the_picture_is_cut() {
        use rawler::imgop::{Dim2, Point, Rect, sensor::SensorType};
        // The synthetic DNG read as a 16 x 12 Bayer mosaic.
        let tags: Tags = &[
            (262, &[32803]),
            (277, &[1]),
            (33421, &[2, 2]),
            (33422, &[0, 1, 1, 2]),
        ];
        let path = tagged_dng("mosaic.dng", tags);
        let mut raw = rawler::decode(
            &endless::source(&path).unwrap(),
            &rawler::decoders::RawDecodeParams::default(),
        )
        .unwrap();
        std::fs::remove_file(path).unwrap();
        let size = |raw: &rawler::RawImage| {
            let (_, w, h, _) = mosaic(raw, SensorType::Bayer).unwrap().expect("Bayer");
            (w, h)
        };
        assert_eq!(size(&raw), (16, 12));
        // An area past the right and bottom edges, then one wholly outside.
        raw.active_area = Some(Rect::new(Point::new(4, 2), Dim2::new(100, 100)));
        assert_eq!(size(&raw), (12, 10));
        raw.active_area = Some(Rect::new(Point::new(100, 100), Dim2::new(8, 8)));
        assert_eq!(size(&raw), (16, 12));
        raw.active_area = None;
        for (crop, want) in [((10, 0, 100, 100), (6, 12)), ((100, 100, 8, 8), (16, 12))] {
            raw.crop_area = Some(Rect::new(
                Point::new(crop.0, crop.1),
                Dim2::new(crop.2, crop.3),
            ));
            let (w, h, rgb) = crop_default(&raw, 16, 12, vec![0.5; 16 * 12 * 3]);
            assert_eq!((w, h), want, "{crop:?}");
            assert_eq!(rgb.len(), w * h * 3);
        }
    }

    #[test]
    fn a_very_thin_picture_shrinks_to_something() {
        let img = CameraImage {
            width: 10,
            height: 8000,
            rgb: vec![0.5; 10 * 8000 * 3],
            xyz_to_cam: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            matrices: Vec::new(),
            highlights_rebuilt: false,
            as_shot_neutral: [1.0; 3],
            clip: [1.0; 3],
            rendered: false,
            make: "Test".into(),
            model: "Synthetic".into(),
            shot: Default::default(),
            metadata: Default::default(),
            embedded_curve: None,
            shrunk: 1.0,
        };
        let small = downscale(&img, 768);
        assert!(small.width >= 1 && small.height >= 1);
        assert_eq!(small.rgb.len(), small.width * small.height * 3);
        assert!(small.rgb.iter().all(|v| (v - 0.5).abs() < 1e-5));
    }
}

#[cfg(test)]
mod opcode_tests {
    /// Z1-17: a panic is caught by the shared guard and said, not dropped.
    /// No file is known that panics only here, so the source is read.
    #[test]
    fn opcodes_are_read_under_the_shared_guard() {
        let src = include_str!("mod.rs");
        let body = src.split("\nfn read_opcodes(").nth(1).expect("there");
        let body = body.split("\n}\n").next().expect("there");
        assert!(body.contains("guarded(") && body.contains("eprintln!("));
        assert!(!body.contains("catch_unwind"));
    }
}
