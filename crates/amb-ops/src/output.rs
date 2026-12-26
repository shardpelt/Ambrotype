// SPDX-License-Identifier: GPL-3.0-or-later
//! The rule for a file an operation writes: never over what it reads, and
//! never over a file that is already there by accident. Shared by merges,
//! denoise and `amb render`.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The file at `p` as the disk sees it, even before it exists: its folder's
/// real place plus its name.
fn real(p: &Path) -> PathBuf {
    if let Ok(c) = p.canonicalize() {
        return c;
    }
    let dir = p.parent().filter(|d| !d.as_os_str().is_empty());
    let dir = dir.map_or_else(|| Path::new(".").canonicalize(), |d| d.canonicalize());
    match (dir, p.file_name()) {
        (Ok(d), Some(n)) => d.join(n),
        _ => p.to_path_buf(),
    }
}

/// Refuses an `out` that is one of the `sources`, the file a source decodes
/// (a virtual copy's photo) or a source's sidecar, however the paths are
/// spelled (relative, `..`, a link): an operation must never write over what
/// it reads.
pub fn refuse_own_files(sources: &[&Path], out: &Path) -> Result<(), String> {
    let target = real(out);
    let own = sources.iter().flat_map(|p| {
        [
            p.to_path_buf(),
            amb_engine::source_path(p),
            amb_engine::sidecar_path(p),
        ]
    });
    if own.into_iter().any(|f| real(&f) == target) {
        return Err(format!(
            "{} would replace one of its sources (a photo or its sidecar); give another file name so the original is kept",
            out.display()
        ));
    }
    Ok(())
}

/// [`refuse_own_files`] for every file an export writes: each of `outs`, and
/// its smaller copy when `small_copy`.
pub fn refuse_own_outputs(
    sources: &[&Path],
    outs: &[PathBuf],
    small_copy: bool,
) -> Result<(), String> {
    for out in outs {
        refuse_own_files(sources, out)?;
        if small_copy {
            refuse_own_files(sources, &amb_export::small_path(out))?;
        }
    }
    Ok(())
}

/// A named `out` for a file that is always a DNG: with no extension it gets
/// `.dng`; with another one it is refused, not written under that name.
pub fn dng_name(out: &Path) -> Result<PathBuf, String> {
    match out.extension() {
        None => Ok(out.with_extension("dng")),
        Some(e) if e.eq_ignore_ascii_case("dng") => Ok(out.to_path_buf()),
        Some(_) => Err(format!(
            "{} would be a DNG under another format's name; end the name in .dng",
            out.display()
        )),
    }
}

/// [`refuse_own_files`], and a named `out` that already exists is refused too:
/// the caller chose the name, so it must not replace a file by surprise. So is
/// an `out` whose sidecar is there (a dangling link counts) or is known to a
/// Lightroom catalogue opened in place: it holds another photo's edit.
pub fn check_named_output(sources: &[&Path], out: &Path) -> Result<(), String> {
    refuse_own_files(sources, out)?;
    if out.exists() {
        return Err(format!(
            "{} already exists; choose another name",
            out.display()
        ));
    }
    let sidecar = amb_engine::sidecar_path(out);
    if sidecar.symlink_metadata().is_ok()
        || !matches!(amb_presets::linked::read(&sidecar), Ok(None))
    {
        return Err(format!(
            "{} holds another photo's edit, which {} would replace or take over; choose another name",
            sidecar.display(),
            out.display()
        ));
    }
    Ok(())
}

/// The names, without extension and in ASCII lower case, of the photos in
/// `dir`. A DNG written under one of them would share that photo's sidecar
/// (`b.dng` and `b.NEF` both have `b.xmp`) or hide it as a raw's JPEG twin.
pub(crate) fn photo_stems(dir: &Path) -> std::io::Result<HashSet<OsString>> {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
        entries => entries?,
    };
    let mut stems = HashSet::new();
    for entry in entries {
        let path = entry?.path();
        if amb_library::folder::is_photo(&path)
            && let Some(stem) = path.file_stem()
        {
            stems.insert(stem.to_ascii_lowercase());
        }
    }
    Ok(stems)
}

/// The file a named `out` of a merge or a denoise is written to: its own
/// sources are refused first, then [`dng_name`], [`check_named_output`] and a
/// photo of the same name beside it.
pub(crate) fn named_dng(sources: &[&Path], out: &Path) -> Result<PathBuf, String> {
    refuse_own_files(sources, out)?;
    let out = dng_name(out)?;
    check_named_output(sources, &out)?;
    let dir = out.parent().unwrap_or(Path::new("."));
    let stems = photo_stems(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if out
        .file_stem()
        .is_some_and(|s| stems.contains(&s.to_ascii_lowercase()))
    {
        return Err(format!(
            "{} has the name of a photo beside it, and the two would share their edits; choose another name",
            out.display()
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("amb-output-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn refuses_a_source_however_it_is_spelled() {
        let d = dir("own");
        let a = d.join("a.dng");
        std::fs::write(&a, b"x").unwrap();
        let dotted = d.join(".").join("a.dng");
        let up = d.join("sub").join("..").join("a.dng");
        std::fs::create_dir(d.join("sub")).unwrap();
        for out in [&a, &dotted, &up, &d.join("a.xmp")] {
            assert!(refuse_own_files(&[&a], out).is_err(), "{}", out.display());
        }
        assert!(refuse_own_files(&[&a], &d.join("b.dng")).is_ok());
    }

    #[test]
    fn refuses_a_virtual_copys_photo() {
        let d = dir("copy");
        std::fs::write(d.join("IMG.dng"), b"x").unwrap();
        let copy = d.join("IMG.copy-2.xmp");
        std::fs::write(&copy, b"").unwrap();
        assert!(refuse_own_files(&[&copy], &d.join("IMG.dng")).is_err());
    }

    #[test]
    fn a_named_output_that_exists_is_refused() {
        let d = dir("exists");
        let (a, b) = (d.join("a.dng"), d.join("b.dng"));
        std::fs::write(&b, b"keep").unwrap();
        assert!(check_named_output(&[&a], &b).is_err());
        assert!(check_named_output(&[&a], &d.join("c.dng")).is_ok());
    }

    #[test]
    fn a_dng_named_like_a_photo_beside_it_is_refused() {
        let d = dir("namesake");
        let a = d.join("a.NEF");
        std::fs::write(d.join("B.NEF"), b"x").unwrap();
        std::fs::write(d.join("c.txt"), b"x").unwrap();
        let e = named_dng(&[&a], &d.join("b.dng")).unwrap_err();
        assert!(e.contains("name of a photo"), "{e}");
        assert!(named_dng(&[&a], &d.join("c.dng")).is_ok());
        // A folder that can't be listed is an error, not an empty one.
        assert!(photo_stems(&d.join("c.txt")).is_err());
    }
}
