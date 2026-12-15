// SPDX-License-Identifier: GPL-3.0-or-later
//! Guards for decoding files nobody vouched for: a decoder library that
//! panics on a crafted file becomes an error, and a picture too large to hold
//! is refused from its header, before anything is allocated.

use crate::Error;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The most pixels (width × height) a picture may have to be opened. The
/// largest cameras make about 150 million; the rest is room for our own
/// panorama and merge output. Past it a decode would ask for gigabytes (a
/// crafted header can claim 10^10 pixels) and the allocation would abort.
pub(crate) const MAX_DECODE_PIXELS: u64 = 400_000_000;

/// Bytes the `image` crate's decoders may allocate: the worst case of
/// 16-bit RGBA (8 bytes) at [`MAX_DECODE_PIXELS`].
pub(crate) const MAX_DECODE_BYTES: u64 = MAX_DECODE_PIXELS * 8;

/// The most values (one per channel per pixel) a raw decoder may allocate,
/// tile padding included: an RGB picture at [`MAX_DECODE_PIXELS`].
pub(crate) const MAX_DECODE_SAMPLES: u64 = MAX_DECODE_PIXELS * 3;

/// Run `f`, turning a panic inside it (a decoder library's `todo!()` or an
/// index past a crafted size) into an error. `what` names the kind of file.
pub(crate) fn guarded<T>(what: &str, f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(Error::Decode(format!(
            "Couldn't read this {what}: the file looks damaged."
        )))
    })
}

/// Refuse a picture past [`MAX_DECODE_PIXELS`].
pub(crate) fn check_size(width: u64, height: u64) -> Result<(), Error> {
    if width.saturating_mul(height) > MAX_DECODE_PIXELS {
        return Err(Error::Unsupported(format!(
            "This picture is too large to open ({width} × {height} pixels)."
        )));
    }
    Ok(())
}

/// Limits for the `image` crate's decoders (sides are checked by
/// [`check_size`], as an area).
pub(crate) fn image_limits() -> image::Limits {
    let mut l = image::Limits::no_limits();
    l.max_alloc = Some(MAX_DECODE_BYTES);
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_becomes_an_error() {
        let r: Result<(), Error> = guarded("raw file", || panic!("todo"));
        let e = r.unwrap_err().to_string();
        assert!(e.contains("looks damaged"), "{e}");
        assert_eq!(guarded("raw file", || Ok(3)).unwrap(), 3);
    }

    #[test]
    fn a_huge_size_is_refused_a_big_one_is_not() {
        assert!(check_size(100_000, 100_000).is_err());
        assert!(check_size(u64::MAX, u64::MAX).is_err());
        assert!(check_size(14_000, 10_000).is_ok());
    }
}
