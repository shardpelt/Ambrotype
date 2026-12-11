// SPDX-License-Identifier: GPL-3.0-or-later
//! A DNG's embedded profile curve: `ProfileToneCurve` and `ProfileName` from
//! its root tags. Lightroom renders such a DNG through that curve when the
//! edit picks the embedded profile (or picks none, for a camera it has no
//! profile of its own for), as it did the trial's synthetic DNGs.

use std::path::Path;
use std::sync::Arc;

use crate::profile::ToneCurve;

/// The most values a `ProfileToneCurve` may hold (input, output pairs):
/// Adobe's own profiles use a few hundred pairs; past this is a broken file.
const MAX_CURVE_VALUES: usize = 2 * 8192;

/// A DNG's embedded profile curve, with the profile's name.
#[derive(Debug, Clone)]
pub struct EmbeddedCurve {
    /// `ProfileName` (empty when the file names none).
    pub profile: String,
    pub curve: Arc<ToneCurve>,
}

/// The DNG's embedded profile curve; `None` for other raws, a DNG without
/// one, or one that can't be read.
pub(super) fn embedded_curve(path: &Path) -> Option<EmbeddedCurve> {
    use rawler::decoders::WellKnownIFD;
    use rawler::tags::DngTag;
    let read = || -> Option<EmbeddedCurve> {
        let src = rawler::rawsource::RawSource::new(path).ok()?;
        let decoder = rawler::get_decoder(&src).ok()?;
        let ifd = decoder.ifd(WellKnownIFD::VirtualDngRootTags).ok()??;
        let value = &ifd.get_entry(DngTag::ProfileToneCurve)?.value;
        let n = value.count();
        if n > MAX_CURVE_VALUES {
            return None;
        }
        let points = (0..n)
            .map(|i| value.get_f32(i).ok().flatten().map(f64::from))
            .collect::<Option<Vec<f64>>>()?;
        let curve = ToneCurve::from_points(&points)?;
        let profile = ifd
            .get_entry(DngTag::ProfileName)
            .and_then(|e| e.value.as_string().cloned())
            .unwrap_or_default();
        Some(EmbeddedCurve {
            profile: profile.trim_end_matches('\0').trim().to_string(),
            curve: Arc::new(curve),
        })
    };
    std::panic::catch_unwind(read).ok().flatten()
}
