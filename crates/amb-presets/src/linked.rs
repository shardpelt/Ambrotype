// SPDX-License-Identifier: GPL-3.0-or-later
//! Edits kept somewhere other than the photo's sidecar: a Lightroom Classic
//! catalogue opened in place (`amb_library::lightroom`). The program that
//! opens one sets the [`Source`], asked by sidecar path; everything that
//! reads a sidecar reads it through [`text`] (`amb_engine::sidecar_text`
//! for a photo, `amb_protocol::DevelopState::load` for edits).
//!
//! The last change wins: a sidecar written after the photo's own last
//! change in the catalogue (by Ambrotype, or Lightroom itself) is read;
//! else the catalogue's copy. So editing a photo here writes its sidecar as
//! usual, and editing it in Lightroom again brings the catalogue's back.
//!
//! A source that can't be read now (the catalogue's drive is away) can't
//! say whether it has the photo's edit. For display that looks like none
//! ([`text`], [`get`], [`stamp`]). For code that writes a sidecar, or makes
//! something from the edit, it is an error ([`read`], [`unknown`]) unless
//! the photo has a sidecar of its own: a first sidecar would hide the edit.

use std::path::Path;
use std::sync::{Arc, RwLock};

/// What a linked source knows of a photo.
#[derive(Clone, Debug)]
pub struct Linked {
    /// The photo's edits and library state as sidecar XMP.
    pub xmp: String,
    /// When the source last changed (nanoseconds since 1970).
    pub modified: i64,
}

/// Asked for each sidecar read (by its path, whether or not it exists).
/// An error, in words for the person, when it can't say now whether it
/// knows the photo.
pub type Source = dyn Fn(&Path) -> Result<Option<Linked>, String> + Send + Sync;

/// A source's error, inside the `std::io::Error` of [`read`].
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Unknown(String);

/// The source's own words when [`read`] failed because the source can't say
/// whether it has the photo's edit; `None` for an error of the sidecar file.
pub fn unknown(e: &std::io::Error) -> Option<String> {
    let unknown = e.get_ref()?.downcast_ref::<Unknown>()?;
    Some(unknown.0.clone())
}

static SOURCE: RwLock<Option<Arc<Source>>> = RwLock::new(None);

/// Set (or with `None` clear) where photos' edits are found besides their
/// sidecars.
pub fn set_source(source: Option<Arc<Source>>) {
    *SOURCE.write().unwrap_or_else(|e| e.into_inner()) = source;
}

fn ask(sidecar: &Path) -> Result<Option<Linked>, String> {
    let source = SOURCE.read().unwrap_or_else(|e| e.into_inner()).clone();
    source.map_or(Ok(None), |source| source(sidecar))
}

/// What the linked source knows of the photo whose sidecar is `sidecar`,
/// for display: nothing when it can't say.
pub fn get(sidecar: &Path) -> Option<Linked> {
    ask(sidecar).ok().flatten()
}

/// A sidecar's text: the file (an empty one counts as none), or the linked
/// source's when that changed after the file. For display and rendering;
/// a file or a source that can't be read looks like none. Code that writes back uses
/// [`read`].
pub fn text(sidecar: &Path) -> Option<String> {
    read(sidecar).ok().flatten()
}

/// [`text`], but a sidecar that exists and can't be read (bad bytes, no
/// permission) is an error, so nothing writes over it. So is a source that
/// can't say now whether it has the edit ([`unknown`]), when the photo has
/// no sidecar of its own.
pub fn read(sidecar: &Path) -> std::io::Result<Option<String>> {
    let own = || crate::files::read_existing(sidecar).map(|t| t.filter(|t| !t.trim().is_empty()));
    Ok(match ask(sidecar) {
        Err(why) => Some(own()?.ok_or_else(|| std::io::Error::other(Unknown(why)))?),
        Ok(None) => own()?,
        Ok(Some(l)) => match file_stamp(sidecar) {
            Some((_, modified)) if modified >= l.modified => own()?.or(Some(l.xmp)),
            _ => Some(l.xmp),
        },
    })
}

/// The size and modified time (nanoseconds) of what [`text`] reads, to
/// tell when it changed; `None` when there's nothing.
pub fn stamp(sidecar: &Path) -> Option<(i64, i64)> {
    let own = file_stamp(sidecar);
    match (get(sidecar), own) {
        (Some(l), Some((_, modified))) if modified < l.modified => {
            Some((l.xmp.len() as i64, l.modified))
        }
        (Some(l), None) => Some((l.xmp.len() as i64, l.modified)),
        (_, own) => own,
    }
}

/// A file's size and modified time (nanoseconds).
pub fn file_stamp(path: &Path) -> Option<(i64, i64)> {
    let m = std::fs::metadata(path).ok()?;
    let modified = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((m.len() as i64, modified as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newer_of_sidecar_and_catalogue_is_read() {
        let dir = std::env::temp_dir().join(format!("amb-linked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (known, other) = (dir.join("a.xmp"), dir.join("b.xmp"));
        let k = known.clone();
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(100);
        let at = |t: std::time::SystemTime| {
            t.duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as i64
        };
        let changed = at(then);
        set_source(Some(Arc::new(move |p: &Path| {
            Ok((p == k).then(|| Linked {
                xmp: "<lightroom/>".into(),
                modified: changed,
            }))
        })));
        // No sidecar: the catalogue's.
        assert_eq!(text(&known).as_deref(), Some("<lightroom/>"));
        assert_eq!(text(&other), None);
        // A sidecar written since: it wins.
        std::fs::write(&known, "<ours/>").unwrap();
        assert_eq!(text(&known).as_deref(), Some("<ours/>"));
        // One older than the catalogue's last change: the catalogue's.
        let f = std::fs::File::options().append(true).open(&known).unwrap();
        f.set_modified(then - std::time::Duration::from_secs(10))
            .unwrap();
        assert_eq!(text(&known).as_deref(), Some("<lightroom/>"));
        assert_eq!(stamp(&known), Some((12, changed)));
        // The source can't be read: the photo's own sidecar goes on; without
        // one, nothing to show and an error for a writer.
        set_source(Some(Arc::new(|_: &Path| Err("the drive is away".into()))));
        assert_eq!(read(&known).unwrap().as_deref(), Some("<ours/>"));
        assert_eq!(text(&other), None);
        let e = read(&other).unwrap_err();
        assert_eq!(unknown(&e).as_deref(), Some("the drive is away"));
        std::fs::write(&other, " ").unwrap();
        assert!(read(&other).is_err(), "an empty sidecar counts as none");
        set_source(None);
        assert_eq!(text(&known).as_deref(), Some("<ours/>"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
