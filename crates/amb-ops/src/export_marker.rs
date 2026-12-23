// SPDX-License-Identifier: GPL-3.0-or-later
//! `.amb-export.json`: what a batch export made in a folder, and from what.
//! "Skip existing" trusts a file only when this says it came from the same
//! source with the same export settings; a file that is there for any other
//! reason is never written over (the new export takes another name).
//! [`OutFolder`] names the files of Convert and of `amb render --out-dir`
//! by the same record.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use amb_export::{ExportSettings, small_path};

use crate::export_batch::{file_name, full_path};

/// File name of the marker, in each folder the export writes into.
pub(crate) const MARKER: &str = ".amb-export.json";
/// The most a marker is read at: a folder of 100k outputs is about 20 MB of
/// JSON; a larger file is not ours, and counts as no marker.
const MAX_MARKER_BYTES: u64 = 64 * 1024 * 1024;

/// How one output was made.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Made {
    /// The photo, as its full path.
    pub source: String,
    /// [`settings_hash`] of the export.
    pub settings: String,
    /// The file as it was written ([`stamp`]), where it may be replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<(u64, u64)>,
    /// The photo's own edit that was developed into it (Convert).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<Edit>,
}

/// A photo's edit as Convert noted it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Edit {
    /// A hash of the settings, masks and spots that were developed.
    pub hash: String,
    /// The same without what the look's own solver writes (Like, Style).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<String>,
    /// The file the edit was read from ([`exact_stamp`]): with this stamp
    /// still, it isn't read again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<(u64, u64)>,
}

/// Modified times this close (seconds) are the same: some drives keep them
/// only to two seconds.
const SAME_TIME_SECS: u64 = 2;

/// A file's length and modified time (seconds since 1970).
pub(crate) fn stamp(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
    Some((m.len(), t.ok()?.as_secs()))
}

/// A file's length and modified time (nanoseconds since 1970), to tell
/// whether it was written since.
pub(crate) fn exact_stamp(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
    Some((m.len(), u64::try_from(t.ok()?.as_nanos()).ok()?))
}

/// The records of one folder, by output file name.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Marker {
    files: BTreeMap<String, Made>,
}

impl Marker {
    /// The folder's marker; none, or one that can't be read, records nothing
    /// (so nothing is skipped: the safe side).
    pub fn load(dir: &Path) -> Marker {
        amb_presets::files::read_limited(&dir.join(MARKER), MAX_MARKER_BYTES)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        amb_presets::files::write_atomic(&dir.join(MARKER), &text)
            .map_err(|e| format!("{}: {e}", dir.join(MARKER).display()))
    }

    /// Whether `file` was made from `source` with these settings.
    pub fn knows(&self, file: &str, source: &str, settings: &str) -> bool {
        self.files
            .get(file)
            .is_some_and(|m| m.source == source && m.settings == settings)
    }

    pub fn record(&mut self, file: String, made: Made) {
        self.files.insert(file, made);
    }

    /// The files among `stem.ext`, `stem-2.ext`, … made from `source` (with
    /// `settings`, if given), the lowest number first.
    pub fn made_from(
        &self,
        source: &str,
        stem: &str,
        ext: &str,
        settings: Option<&str>,
    ) -> Vec<&String> {
        let mut own: Vec<(u64, &String)> = (self.files.iter())
            .filter(|(_, m)| m.source == source && settings.is_none_or(|s| m.settings == s))
            .filter_map(|(name, _)| Some((number(name, stem, ext)?, name)))
            .collect();
        own.sort();
        own.into_iter().map(|(_, name)| name).collect()
    }

    /// `out`, in this marker's folder, is still the file it noted: not one
    /// put there since, or changed in another program.
    pub fn unchanged(&self, out: &Path) -> bool {
        let noted = self.files.get(&file_name(out)).and_then(|m| m.file);
        noted
            .zip(stamp(out))
            .is_some_and(|((len, t), (now_len, now_t))| {
                len == now_len && t.abs_diff(now_t) <= SAME_TIME_SECS
            })
    }
}

/// The marker is saved at most this often during a run: a killed run loses
/// little, and a run of 10,000 photos doesn't write it 10,000 times.
const SAVE_EVERY: Duration = Duration::from_secs(2);

/// Where [`OutFolder::place`] puts a photo's file.
#[derive(Debug, PartialEq)]
pub enum Place {
    /// This photo made the file there with these settings.
    Done(PathBuf),
    Write(PathBuf),
}

/// Whether a noted edit is still the photo's; `None` where the photo's own
/// file is written over instead.
pub(crate) type DoneIf<'a, E> = Option<&'a dyn Fn(&Edit) -> Result<bool, E>>;

/// One output folder during a run: its marker and the names in use.
pub struct OutFolder {
    dir: PathBuf,
    marker: Marker,
    /// Names given out in this run, lower-cased, so no new name differs
    /// from one of them only in letter case.
    taken: HashSet<String>,
    /// The same names as written: a photo's own noted file is its own also
    /// beside one that differs only in letter case.
    given: HashSet<PathBuf>,
    /// The run's own photos, which no output may replace.
    sources: HashSet<String>,
    saved: Option<Instant>,
    dirty: bool,
}

impl OutFolder {
    pub fn open<'a>(dir: &Path, sources: impl IntoIterator<Item = &'a Path>) -> OutFolder {
        OutFolder {
            dir: dir.to_path_buf(),
            marker: Marker::load(dir),
            taken: HashSet::new(),
            given: HashSet::new(),
            // A virtual copy's photo is a source too.
            sources: (sources.into_iter())
                .flat_map(|p| [full_path(p), full_path(&amb_engine::source_path(p))])
                .collect(),
            saved: None,
            dirty: false,
        }
    }

    /// The file for `source`: its own earlier one (with `replace_own`, to be
    /// written over, whatever its settings, unless it changed since; else
    /// done, if the settings are these), or the first of `stem`, `stem-2`, … that nothing is on. A
    /// file this photo didn't make is never written over. With `small`, the
    /// smaller copy beside it ([`small_path`]) has to be as free.
    pub fn place(
        &mut self,
        source: &Path,
        stem: &str,
        ext: &str,
        settings: &str,
        replace_own: bool,
        small: bool,
    ) -> Place {
        let any = |_: &Edit| Ok::<_, std::convert::Infallible>(true);
        let done_if: DoneIf<_> = (!replace_own).then_some(&any);
        self.place_where(source, stem, ext, settings, small, done_if)
            .unwrap_or_else(|never| match never {})
    }

    /// [`Self::place`] with `done_if` for `replace_own` off: the photo's own
    /// file is done only if it says the edit noted with it is still the
    /// photo's. A file noted with no edit counts as current.
    pub(crate) fn place_where<E>(
        &mut self,
        source: &Path,
        stem: &str,
        ext: &str,
        settings: &str,
        small: bool,
        done_if: DoneIf<E>,
    ) -> Result<Place, E> {
        let replace_own = done_if.is_none();
        let source = full_path(source);
        // Its own file first: a name before it may have become free.
        let settings = (!replace_own).then_some(settings);
        let mut own = None;
        for name in self.marker.made_from(&source, stem, ext, settings) {
            let p = self.dir.join(name);
            let there = p.exists()
                && self.not_given(&p)
                && (!replace_own || self.marker.unchanged(&p))
                && (!small || self.small_free(&p, &source, replace_own));
            if !there {
                continue;
            }
            let noted = self.marker.files.get(name).and_then(|m| m.edit.as_ref());
            if let (Some(done_if), Some(noted)) = (done_if, noted)
                && !done_if(noted)?
            {
                continue;
            }
            own = Some(p);
            break;
        }
        if let Some(out) = own {
            self.take(&out, small);
            return Ok(if replace_own {
                Place::Write(out)
            } else {
                Place::Done(out)
            });
        }
        let mut n = 1;
        loop {
            let out = self.dir.join(match n {
                1 => format!("{stem}.{ext}"),
                _ => format!("{stem}-{n}.{ext}"),
            });
            if !out.exists() && self.free(&out) && (!small || self.small_free(&out, &source, true))
            {
                self.take(&out, small);
                return Ok(Place::Write(out));
            }
            n += 1;
        }
    }

    /// Not taken in this run, and not one of the run's photos.
    fn free(&self, out: &Path) -> bool {
        !self.taken.contains(&key(out)) && !self.sources.contains(&full_path(out))
    }

    /// [`Self::free`] for a file that is there and is the photo's own.
    fn not_given(&self, out: &Path) -> bool {
        !self.given.contains(out) && !self.sources.contains(&full_path(out))
    }

    /// The smaller copy beside `out` is free too: nothing there, or this
    /// photo's own, and unchanged if it will be written over.
    fn small_free(&self, out: &Path, source: &str, over: bool) -> bool {
        let small = small_path(out);
        let own = || {
            (self.marker.files.get(&file_name(&small))).is_some_and(|m| m.source == source)
                && (!over || self.marker.unchanged(&small))
        };
        if small.exists() {
            self.not_given(&small) && own()
        } else {
            self.free(&small)
        }
    }

    fn take(&mut self, out: &Path, small: bool) {
        let copy = small.then(|| small_path(out));
        for p in std::iter::once(out.to_path_buf()).chain(copy) {
            self.taken.insert(key(&p));
            self.given.insert(p);
        }
    }

    /// Note that `out`, and with `small` its smaller copy, was written from
    /// `source`.
    pub fn made(&mut self, out: &Path, source: &Path, settings: &str, small: bool) {
        self.made_with(out, source, settings, small, None);
    }

    /// [`Self::made`], noting the photo's own edit too.
    pub(crate) fn made_with(
        &mut self,
        out: &Path,
        source: &Path,
        settings: &str,
        small: bool,
        edit: Option<Edit>,
    ) {
        let made = |p: &Path| Made {
            source: full_path(source),
            settings: settings.into(),
            file: stamp(p),
            edit: edit.clone(),
        };
        if small {
            let copy = small_path(out);
            self.marker.record(file_name(&copy), made(&copy));
        }
        self.marker.record(file_name(out), made(out));
        self.dirty = true;
        if self.saved.is_none_or(|t| t.elapsed() >= SAVE_EVERY) {
            // A failure leaves it dirty: `save` tries again and says it.
            let _ = self.save();
        }
    }

    /// Write the marker if it changed.
    pub fn save(&mut self) -> Result<(), String> {
        if self.dirty {
            self.saved = Some(Instant::now());
            (self.marker.save(&self.dir))
                .map_err(|e| format!("could not note what was exported: {e}"))?;
            self.dirty = false;
        }
        Ok(())
    }
}

fn key(out: &Path) -> String {
    out.to_string_lossy().to_lowercase()
}

/// Which of `stem.ext` (1), `stem-2.ext`, … `name` is.
fn number(name: &str, stem: &str, ext: &str) -> Option<u64> {
    let rest = name
        .strip_prefix(stem)?
        .strip_suffix(ext)?
        .strip_suffix('.')?;
    match rest.strip_prefix('-') {
        Some(n) => n.parse().ok(),
        None => rest.is_empty().then_some(1),
    }
}

/// FNV-1a over `text`, 64 bits as 16 hex digits: the same on every machine
/// and version (std's hashers promise neither). Not for security.
pub(crate) fn fnv_hex(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// A hash of everything an export is made with.
pub(crate) fn settings_hash(export: &ExportSettings) -> String {
    fnv_hex(&format!("{export:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_tells_settings_apart() {
        assert_eq!(fnv_hex("a"), "af63dc4c8601ec8c");
        let mut a = ExportSettings::new(amb_export::Format::Jpeg);
        let h = settings_hash(&a);
        assert_eq!(h, settings_hash(&a.clone()));
        a.quality = 50;
        assert_ne!(h, settings_hash(&a));
    }

    #[test]
    fn names_that_differ_only_in_case_make_no_more_copies() {
        let dir = std::env::temp_dir().join(format!("amb-marker-case-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (big, little) = (("/a/X.dng", "X"), ("/b/x.dng", "x"));
        // What each run wrote, with and without the smaller copy.
        for small in [false, true] {
            let out_dir = dir.join(small.to_string());
            std::fs::create_dir_all(&out_dir).unwrap();
            let run = |photos: &[(&str, &str)]| {
                let mut folder = OutFolder::open(&out_dir, []);
                let mut wrote = Vec::new();
                for (source, stem) in photos {
                    let source = Path::new(source);
                    let place = folder.place(source, stem, "jpg", "s", false, small);
                    if let Place::Write(out) = place {
                        std::fs::write(&out, b"jpg").unwrap();
                        if small {
                            std::fs::write(small_path(&out), b"small").unwrap();
                        }
                        folder.made(&out, source, "s", small);
                        wrote.push(out);
                    }
                }
                folder.save().unwrap();
                wrote
            };
            assert_eq!(run(&[big]).len(), 1);
            assert_eq!(run(&[little]).len(), 1);
            assert_eq!(run(&[big, little]), Vec::<PathBuf>::new());
            assert_eq!(run(&[little, big]), Vec::<PathBuf>::new());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_marker_round_trips_and_a_bad_one_is_empty() {
        let dir = std::env::temp_dir().join(format!("amb-marker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = Marker::default();
        m.record(
            "a.jpg".into(),
            Made {
                source: "/x/a.nef".into(),
                settings: "1".into(),
                file: None,
                edit: None,
            },
        );
        m.save(&dir).unwrap();
        let back = Marker::load(&dir);
        assert!(back.knows("a.jpg", "/x/a.nef", "1"));
        assert!(!back.knows("a.jpg", "/x/a.nef", "2"));
        std::fs::write(dir.join(MARKER), b"{not json").unwrap();
        assert!(!Marker::load(&dir).knows("a.jpg", "/x/a.nef", "1"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
