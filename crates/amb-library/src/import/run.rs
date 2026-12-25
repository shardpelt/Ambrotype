// SPDX-License-Identifier: GPL-3.0-or-later
//! Import's run: the safe copy, then keywords, preset and backup copies.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::*;
use crate::safety::Proof;

/// What a hidden temporary copy's name ends with: `.IMG_1.NEF.amb-import`.
const TEMP_SUFFIX: &str = ".amb-import";

/// Tells apart the temporary copies of one process's threads.
static TEMP_COUNT: AtomicU64 = AtomicU64::new(0);

/// A temporary copy younger than this may belong to an import running
/// now (the editor and `amb` at once), so it is left alone (seconds; one
/// hour is longer than any single file takes to copy).
const LEFTOVER_MIN_AGE_SECS: u64 = 3600;

/// Whether a file name is the temporary copy of an import that was cut off.
pub(super) fn is_leftover(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(TEMP_SUFFIX)
}

/// The name a temporary copy was going to get: `.IMG_1.NEF.4711.amb-import`
/// (or without the number, as older versions wrote it) is `IMG_1.NEF`.
fn copy_of(temp: &str) -> Option<&str> {
    let name = temp.strip_prefix('.')?.strip_suffix(TEMP_SUFFIX)?;
    Some(match name.rsplit_once('.') {
        Some((n, pid)) if pid.bytes().all(|b| b.is_ascii_digit()) => n,
        _ => name,
    })
}

/// Whether `part` holds the start of `whole`, or all of it. A file that
/// can't be read through is not proven.
fn cut_off_of(part: &Path, whole: &Path) -> bool {
    let same = || -> std::io::Result<bool> {
        let (mut a, mut b) = (std::fs::File::open(part)?, std::fs::File::open(whole)?);
        let (mut x, mut y) = (vec![0; 1 << 16], vec![0; 1 << 16]);
        loop {
            let n = a.read(&mut x)?;
            if n == 0 {
                return Ok(true);
            }
            b.read_exact(&mut y[..n])?;
            if x[..n] != y[..n] {
                return Ok(false);
            }
        }
    };
    same().unwrap_or(false)
}

/// Delete the temporary copies an earlier, stopped import left in the
/// folders `plan` writes to (only those older than `LEFTOVER_MIN_AGE_SECS`,
/// and only one proven to be of an original in this plan: another one may
/// be all that is left of a photo). How many.
fn clear_leftovers(plan: &[Planned]) -> usize {
    // Per folder, each target name and the originals that go to it.
    let mut dirs: BTreeMap<&Path, BTreeMap<String, Vec<&Path>>> = BTreeMap::new();
    for (from, to) in plan.iter().flat_map(|p| &p.files) {
        if let (Some(dir), Some(name)) = (to.parent(), to.file_name()) {
            let names = dirs.entry(dir).or_default();
            let name = name.to_string_lossy().into_owned();
            names.entry(name).or_default().push(from);
        }
    }
    let mut cleared = 0;
    for (dir, names) in dirs {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let old = |m: &std::fs::Metadata| {
                m.modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age.as_secs() >= LEFTOVER_MIN_AGE_SECS)
            };
            let name = e.file_name().to_string_lossy().into_owned();
            let leftover = is_leftover(&name)
                && e.metadata().is_ok_and(|m| m.is_file() && old(&m))
                && copy_of(&name)
                    .and_then(|n| names.get(n))
                    .is_some_and(|froms| froms.iter().any(|f| cut_off_of(&e.path(), f)));
            if leftover && std::fs::remove_file(e.path()).is_ok() {
                cleared += 1;
            }
        }
    }
    cleared
}

/// Copy `from` to `to` through a hidden temporary file (named with this
/// process's id and a count, so two imports don't share one), keeping the
/// modified time. Never over a file that is there.
pub(crate) fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", to.display());
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let taken = || format!("{}: already exists", to.display());
    if to.exists() {
        return Err(taken());
    }
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    // All digits: `copy_of` takes them off again.
    let tmp = to.with_file_name(format!(
        ".{name}.{}{:04}{TEMP_SUFFIX}",
        std::process::id(),
        TEMP_COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    // A fresh file, not `fs::copy`: that gives the temp the source's
    // read-only bit, and a protected original could then not be imported.
    let copied = copy_into(from, &tmp);
    let (copied, len, modified) = match copied {
        Ok(v) => v,
        Err(e) => {
            // A file of that name that we didn't make is not ours to delete.
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                let _ = std::fs::remove_file(&tmp);
            }
            return Err(err(e));
        }
    };
    if copied != len {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{}: copied {copied} of {len} bytes", to.display()));
    }
    // Another import may have put a file here since the check above.
    crate::files::rename_new(&tmp, to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            taken()
        } else {
            err(e)
        }
    })?;
    // Only now: a temporary copy with the photo's old time would look like a
    // leftover to an import running beside this one.
    if let Some(modified) = modified
        && let Ok(copy) = std::fs::File::options().write(true).open(to)
    {
        let _ = copy.set_modified(modified);
    }
    Ok(())
}

/// Write `from`'s bytes to a new file `tmp`, on disk before the original may
/// go (a Move deletes it next). The bytes copied, the source's size and its
/// modified time.
pub(super) fn copy_into(
    from: &Path,
    tmp: &Path,
) -> std::io::Result<(u64, u64, Option<std::time::SystemTime>)> {
    let mut src = std::fs::File::open(from)?;
    let meta = src.metadata()?;
    let mut dst = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(tmp)?;
    let copied = std::io::copy(&mut src, &mut dst)?;
    dst.sync_all()?;
    Ok((copied, meta.len(), meta.modified().ok()))
}

/// Whether `to` is already `from`'s copy: the same bytes, or a sidecar
/// (which keywords, a preset or an edit change after import).
pub(super) fn in_place(from: &Path, to: &Path) -> bool {
    let sidecar = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xmp"));
    to.is_file()
        && (sidecar(to) && sidecar(from) && !cut_off_empty(from, to) || same_file(from, to))
}

/// Whether `to` is an empty file where `from` has something: a move that the
/// power cut off after reserving the name. Nothing is lost by replacing it.
fn cut_off_empty(from: &Path, to: &Path) -> bool {
    let empty = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == 0);
    empty(to) && !empty(from)
}

/// Add `keywords` to the sidecar of `photo` (making one if needed, from the
/// edit and keywords a DNG edited in Lightroom keeps inside).
fn add_keywords(photo: &Path, keywords: &[String]) -> Result<(), String> {
    crate::info::update_info(photo, |info| info.keywords.extend(keywords.iter().cloned()))
        .map(|_| ())
}

/// Apply `preset` to `photo`'s edit, unless its sidecar, or without one
/// the photo itself (a DNG edited in Lightroom), already has develop
/// settings (an edit made before import).
fn apply_preset(photo: &Path, preset: &Path) -> Result<bool, String> {
    let path = amb_engine::sidecar_path(photo);
    let beside = amb_presets::files::read_existing(&path)
        .map_err(|e| format!("couldn't read {} ({e})", path.display()))?;
    let own = match beside {
        Some(text) => Some(text),
        None => crate::edit::inside(photo).map_err(|e| e.to_string())?,
    };
    if let Some(text) = own {
        let settings = amb_presets::xmp::parse_crs(&text).unwrap_or_default();
        if settings
            .keys()
            .any(|k| !matches!(k.as_str(), "Version" | "ProcessVersion"))
        {
            return Ok(false);
        }
    }
    let command = serde_json::json!({ "cmd": "apply_preset", "path": preset });
    let commands = crate::edit::Commands {
        text: &command.to_string(),
        compact: false,
        dry_run: false,
        ai_ok: true,
    };
    crate::edit::run(photo, &commands).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Where today's backup copies go: `<backup>/Imported on YYYY-MM-DD`.
fn backup_folder(backup: &Path) -> PathBuf {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let w = When::from_unix(secs);
    backup.join(format!("Imported on {:04}-{:02}-{:02}", w.y, w.mo, w.d))
}

/// Copy `from` into `dir` under its own name; a file with the same bytes
/// already there is left, another one gets `-2`, `-3`, …. Where the copy is.
fn back_up(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    let (stem, ext) = split_name(from);
    for n in 1.. {
        let name = if n == 1 {
            format!("{stem}{ext}")
        } else {
            format!("{stem}-{n}{ext}")
        };
        let to = dir.join(name);
        // Importing out of the backup folder: there would be no second copy.
        if one_file(from, &to) {
            return Err(format!(
                "{}: the backup would be the original itself",
                from.display()
            ));
        }
        if !to.exists() {
            return copy_file(from, &to).map(|()| to);
        }
        if same_file(from, &to) {
            return Ok(to);
        }
    }
    unreachable!("some name is free")
}

/// Get a file's name onto the disk (its bytes are synced already): after a
/// power cut a renamed copy could otherwise still have its temporary name.
/// Windows writes names by itself and has no way to ask.
fn sync_name(file: &Path) -> std::io::Result<()> {
    use std::io::ErrorKind;
    let Some(dir) = file.parent().filter(|_| cfg!(unix)) else {
        return Ok(());
    };
    match std::fs::File::open(dir)?.sync_all() {
        // A file system without it (some network drives).
        Err(e) if matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => Ok(()),
        done => done,
    }
}

/// Prove `to` is a true copy of `from`: both files are hashed as they are on
/// the disk and the hashes must match. Run before a Move deletes an
/// original; the size check in `copy_file` alone misses a copy whose bytes
/// went wrong. `copy_file` has already synced the copy's bytes; they aren't
/// flushed again here, because Windows refuses to flush a file opened only
/// for reading. `FromMemory` when they match but the copy's bytes may not have
/// come from the disk: the original is then not to be deleted.
pub(crate) fn verify_copy(from: &Path, to: &Path) -> Result<Proof, String> {
    let err = |e: std::io::Error| format!("{}: {e}", to.display());
    sync_name(to).map_err(err)?;
    // Only the copy has to be proven: the original is what is kept.
    let (a, _) =
        crate::safety::sha256_on_disk(from).map_err(|e| format!("{}: {e}", from.display()))?;
    let (b, proof) = crate::safety::sha256_on_disk(to).map_err(err)?;
    if a != b {
        return Err(format!(
            "{}: the copy doesn't match the original",
            to.display()
        ));
    }
    Ok(proof)
}

/// Verify each copy of a photo's files before a Move. `None` (with the
/// reasons in the report) when any copy doesn't match; `FromMemory` when
/// they all match but not all are proven.
pub(super) fn copies_verified(p: &Planned, name: &str, report: &mut Report) -> Option<Proof> {
    let (mut ok, mut all) = (true, Proof::Proven);
    for (from, to) in &p.files {
        match verify_copy(from, to) {
            Ok(Proof::Proven) => {}
            Ok(Proof::FromMemory) => all = Proof::FromMemory,
            Err(e) => {
                ok = false;
                report
                    .errors
                    .push(format!("{name}: {} left where it was: {e}", from.display()));
            }
        }
    }
    ok.then_some(all)
}

/// Delete a moved photo's originals, each only if its copy is in place (it
/// was verified right after it was copied; a sidecar may have grown since,
/// with keywords or a preset). A file that can't be deleted is reported,
/// not fatal. One that is its own copy stays. When the copies aren't proven,
/// all stay and are listed as kept; when one of them was saved again since it
/// was copied (`before`), all stay too.
fn remove_originals(
    p: &Planned,
    proof: Proof,
    before: &crate::files::Stamps,
    name: &str,
    report: &mut Report,
) {
    if let Some(file) = crate::files::changed_since(before) {
        report.errors.push(format!(
            "{name}: {} changed during the import, so the originals stay; the copy may not have that change",
            file.display()
        ));
        return;
    }
    for (from, to) in &p.files {
        if one_file(from, to) {
            continue;
        }
        if !to.is_file() {
            report.errors.push(format!(
                "{name}: {} left where it was, its copy isn't there",
                from.display()
            ));
        } else if proof == Proof::FromMemory {
            report.kept.push(from.clone());
        } else if let Err(e) = crate::files::remove_original(from) {
            report
                .errors
                .push(format!("{name}: could not delete {}: {e}", from.display()));
            // Nobody can say what happened: the rest stays.
            if !crate::files::surely_not_done(&e, false) {
                break;
            }
        }
    }
}

/// Carry out a plan. One failed photo doesn't stop the rest. With `stop`
/// set it ends after the photo under way (`stopped` in the report): run
/// the import again and the photos already in place are skipped.
/// `progress(done, total, name)` is called before each photo.
pub fn run(
    plan: &[Planned],
    options: &ImportOptions,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> Report {
    let mut report = Report {
        cleared: clear_leftovers(plan),
        ..Report::default()
    };
    let keywords: Vec<String> = options
        .keywords
        .iter()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .collect();
    let backup = options.backup.as_deref().map(backup_folder);
    if let Some(dir) = &backup
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        report.errors.push(format!("{}: {e}", dir.display()));
        return report;
    }
    for (i, p) in plan.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            report.stopped = true;
            break;
        }
        let Some((main_src, main_dest)) = p.files.first() else {
            continue;
        };
        let name = main_src
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        progress(i, plan.len(), &name);
        if p.skip.is_some() {
            report.skipped += 1;
            continue;
        }
        let before = crate::files::stamps(&p.files);
        match p.files.iter().try_for_each(|(from, to)| {
            // A cut-off import may have left some of the photo's files.
            if in_place(from, to) {
                return Ok(());
            }
            let sidecar = to
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("xmp"));
            if sidecar && cut_off_empty(from, to) {
                // If it stays, the copy says "already exists".
                let _ = std::fs::remove_file(to);
            }
            copy_file(from, to)
        }) {
            Ok(()) => {
                report.imported += 1;
                // Before keywords or a preset change the copied sidecar.
                let mut proof = match options.mode {
                    ImportMode::Move => copies_verified(p, &name, &mut report),
                    ImportMode::Copy => Some(Proof::Proven),
                };
                if let Some(dir) = main_dest.parent() {
                    if !report.folders.iter().any(|f| f == dir) {
                        report.folders.push(dir.to_path_buf());
                    }
                }
                // The photo is in; a sidecar that won't take keywords is
                // reported but doesn't undo that.
                if let Some(preset) = &options.preset {
                    if let Err(e) = apply_preset(main_dest, preset) {
                        report
                            .errors
                            .push(format!("{name}: preset not applied: {e}"));
                    }
                }
                if !keywords.is_empty() {
                    if let Err(e) = add_keywords(main_dest, &keywords) {
                        report
                            .errors
                            .push(format!("{name}: keywords not added: {e}"));
                    }
                }
                #[cfg(test)]
                for (from, _) in &p.files {
                    crate::safety::bad_disk::save_meanwhile(from);
                }
                let mut backed_up = true;
                if let Some(dir) = &backup {
                    for (from, _) in &p.files {
                        // Before a Move the backup is read back too.
                        let done = back_up(from, dir).and_then(|to| match options.mode {
                            ImportMode::Move => verify_copy(from, &to),
                            ImportMode::Copy => Ok(Proof::Proven),
                        });
                        match done {
                            Ok(Proof::Proven) => {}
                            Ok(Proof::FromMemory) => proof = proof.and(Some(Proof::FromMemory)),
                            Err(e) => {
                                backed_up = false;
                                report.errors.push(format!("{name}: no backup copy: {e}"));
                            }
                        }
                    }
                }
                if options.mode == ImportMode::Move {
                    let Some(proof) = proof else {
                        // Its errors are in the report already.
                        continue;
                    };
                    if backed_up {
                        remove_originals(p, proof, &before, &name, &mut report);
                    } else {
                        report.errors.push(format!(
                            "{name}: not moved, the originals stay where they are"
                        ));
                    }
                }
            }
            Err(e) => report.errors.push(format!("{name}: {e}")),
        }
    }
    if !report.stopped {
        progress(plan.len(), plan.len(), "");
    }
    report
}
