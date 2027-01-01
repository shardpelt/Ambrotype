// SPDX-License-Identifier: GPL-3.0-or-later
//! The `amb edit` / `amb query` workflows, kept here so they are testable
//! without spawning the binary.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::convert::display;
use crate::{DevelopState, Error, Outcome, parse_commands, parse_queries};

/// Inputs of `amb edit <sidecar> --commands <file> [--out <file>] [--dry-run]`.
#[derive(Debug, Clone)]
pub struct EditRequest<'a> {
    /// Sidecar to read. If it does not exist, editing starts from an empty
    /// state (or, through [`run_inside`], from the photo's own edit) and the
    /// file is created.
    pub sidecar: &'a Path,
    /// JSON text: one command object or an array of commands ([`run`]), or
    /// a [`crate::compact`] line ([`run_compact`]).
    pub commands: &'a str,
    /// Where to write (default: the sidecar itself). `.xmp` or `.json`.
    pub out: Option<&'a Path>,
    /// Report the diff without writing anything.
    pub dry_run: bool,
    /// The person said yes to the photo's first AI part. Without it, an edit
    /// that would put the first AI part into a photo that holds none is
    /// refused ([`Error::AiAsk`]), dry run or not.
    pub ai_ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EditReport {
    pub sidecar: PathBuf,
    /// True when the sidecar did not exist: editing started from nothing,
    /// or from the photo's own edit (`from_photo`).
    pub created: bool,
    /// True when the sidecar did not exist and editing started from the edit
    /// the photo keeps inside its own file (a DNG, a rendered image).
    pub from_photo: bool,
    pub results: Vec<Outcome>,
    /// The file written, if any.
    pub written: Option<PathBuf>,
    pub dry_run: bool,
}

/// Apply the commands as one transaction and write the result. Nothing is
/// written if any command fails.
pub fn run(req: &EditRequest) -> Result<EditReport, Error> {
    run_inside(req, false, &|| Ok(None))
}

/// [`run`] with the commands as a compact line (`exp=+0.5 con+=10`).
pub fn run_compact(req: &EditRequest) -> Result<EditReport, Error> {
    run_inside(req, true, &|| Ok(None))
}

/// [`run`], or with `compact` [`run_compact`], on the sidecar of a photo
/// that may keep an edit inside its own file (`inside` reads that XMP
/// packet). With no sidecar yet the commands change that edit, not an empty
/// one, and the new sidecar keeps it
/// ([`DevelopState::load_or_inside`]). A program reaches it through
/// `amb_library::edit::run`, which finds the photo's packet.
pub fn run_inside(
    req: &EditRequest,
    compact: bool,
    inside: &dyn Fn() -> Result<Option<String>, Error>,
) -> Result<EditReport, Error> {
    let commands = if compact {
        crate::compact::parse(req.commands)?
    } else {
        parse_commands(req.commands)?
    };
    apply(req, &commands, inside, &|| {})
}

/// How often an edit replays its commands on a sidecar another writer
/// changed under it, before giving up. Two or three writers at once is the
/// realistic case (an agent, the library, the editor); more is a loop.
const MAX_REPLAYS: usize = 3;

fn apply(
    req: &EditRequest,
    commands: &[crate::Command],
    inside: &dyn Fn() -> Result<Option<String>, Error>,
    before_write: &dyn Fn(),
) -> Result<EditReport, Error> {
    for _ in 0..MAX_REPLAYS {
        if let Some(report) = attempt(req, commands, inside, before_write)? {
            return Ok(report);
        }
    }
    Err(Error::Io(format!(
        "{}: the sidecar kept changing while this edit ran (another program is writing it); nothing was written, try again",
        req.sidecar.display()
    )))
}

/// One load, execute and write. `None`: the sidecar changed between the
/// load and the write, so nothing was written and the caller replays.
fn attempt(
    req: &EditRequest,
    commands: &[crate::Command],
    inside: &dyn Fn() -> Result<Option<String>, Error>,
    before_write: &dyn Fn(),
) -> Result<Option<EditReport>, Error> {
    let io = |e: std::io::Error| Error::Io(format!("{}: {e}", req.sidecar.display()));
    let own = !req.dry_run && req.out.is_none_or(|o| o == req.sidecar);
    let seen = if own {
        amb_presets::files::read_existing(req.sidecar).map_err(io)?
    } else {
        None
    };
    let created = !req.sidecar.exists();
    let (mut state, inside) = DevelopState::load_or_inside(req.sidecar, inside)?;
    // A packet may hold no edit: only a rating, or settings that are in the
    // pixels already (a Lightroom export, which `inside` gives without them).
    let from_photo = inside.is_some() && !state.settings().is_empty();
    let has_ai = |s: &DevelopState| !amb_presets::ai_free::ai_parts(s.settings()).is_empty();
    let had_ai = has_ai(&state);
    let snapshots_before = state.snapshots().to_vec();
    let results = state.execute_all(commands)?;
    // As `adds_first_ai_part` says, without running the commands twice:
    // nothing is written yet.
    if !req.ai_ok && !had_ai && has_ai(&state) {
        return Err(Error::AiAsk);
    }
    let dest = req.out.unwrap_or(req.sidecar);
    // A snapshot is not an edit (no diff), but it is a change to save.
    let changed =
        results.iter().any(|o| !o.diff.is_empty()) || state.snapshots() != snapshots_before;
    let needs_write = changed || created || req.out.is_some_and(|o| o != req.sidecar);
    let written = if req.dry_run || !needs_write {
        None
    } else {
        // Writing an XMP sidecar to another .xmp: the photo's own non-crs
        // metadata (rating, keywords, history) must come along, rather than
        // being dropped (new file) or taken from an unrelated existing file.
        // A new sidecar keeps what the photo's own packet holds.
        let base = if dest != req.sidecar && is_xmp(dest) && is_xmp(req.sidecar) {
            amb_presets::linked::read(req.sidecar)
                .map_err(io)?
                .or_else(|| inside.clone())
        } else {
            inside.clone()
        };
        before_write();
        // shortcut: this check and the rename are not one step, so a writer landing between them still loses; use a file lock (std::fs::File::lock, Rust 1.89) when rust-version allows.
        if own && amb_presets::files::read_existing(req.sidecar).map_err(io)? != seen {
            return Ok(None);
        }
        state.save_merged(dest, base.as_deref())?;
        Some(dest.to_path_buf())
    };
    Ok(Some(EditReport {
        sidecar: req.sidecar.to_path_buf(),
        created,
        from_photo,
        results,
        written,
        dry_run: req.dry_run,
    }))
}

/// A value for [`EditReport::to_brief`]: an unset number shows its default.
fn brief(name: &str, v: Option<&amb_presets::Value>) -> String {
    let default = amb_presets::registry::Registry::builtin().numeric_default(name);
    match (v, default) {
        (None, Some(d)) => display(name, Some(&amb_presets::Value::Number(d))),
        _ => display(name, v),
    }
}

fn is_xmp(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xmp"))
}

impl EditReport {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// Human-readable diff, one block per command.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        if self.from_photo {
            let _ = writeln!(
                out,
                "note: {} did not exist; starting from the edit kept inside the photo",
                self.sidecar.display()
            );
        } else if self.created && amb_presets::linked::get(&self.sidecar).is_some() {
            let _ = writeln!(
                out,
                "note: {} did not exist; starting from the photo's edit in the Lightroom catalogue",
                self.sidecar.display()
            );
        } else if self.created {
            let _ = writeln!(
                out,
                "note: {} did not exist; starting from an empty sidecar",
                self.sidecar.display()
            );
        }
        let mut total = 0;
        for o in &self.results {
            let _ = writeln!(out, "{}", o.command);
            for c in &o.diff {
                let _ = writeln!(
                    out,
                    "  {}: {} -> {}",
                    c.name,
                    display(&c.name, c.before.as_ref()),
                    display(&c.name, c.after.as_ref())
                );
            }
            total += o.diff.len();
            for c in &o.clamped {
                let _ = writeln!(out, "  ! clamped: {c}");
            }
            for n in &o.notes {
                let _ = writeln!(out, "  note: {n}");
            }
        }
        match (&self.written, self.dry_run) {
            (_, true) => {
                let _ = writeln!(out, "dry run: {total} change(s), nothing written");
            }
            (Some(path), _) => {
                let _ = writeln!(out, "wrote {} ({total} change(s))", path.display());
            }
            (None, _) => {
                let _ = writeln!(out, "no changes; nothing written");
            }
        }
        out
    }
}

impl EditReport {
    /// The net change per setting over all commands, one line each
    /// (`Exposure2012 0→+0.5`), then clamps, notes and what was written:
    /// the fewest words that say what happened.
    pub fn to_brief(&self) -> String {
        let mut net: Vec<(
            &str,
            Option<&amb_presets::Value>,
            Option<&amb_presets::Value>,
        )> = Vec::new();
        for c in self.results.iter().flat_map(|o| &o.diff) {
            match net.iter_mut().find(|(n, _, _)| *n == c.name) {
                Some(entry) => entry.2 = c.after.as_ref(),
                None => net.push((&c.name, c.before.as_ref(), c.after.as_ref())),
            }
        }
        let mut out = String::new();
        let mut changed = 0;
        for (name, before, after) in net {
            if before != after {
                changed += 1;
                let _ = writeln!(out, "{name} {}→{}", brief(name, before), brief(name, after));
            }
        }
        for o in &self.results {
            for c in &o.clamped {
                let _ = writeln!(out, "! {c}");
            }
            for n in &o.notes {
                let _ = writeln!(out, "note: {n}");
            }
        }
        if changed == 0 {
            let _ = writeln!(out, "no change");
        }
        if self.dry_run {
            let _ = writeln!(out, "dry run, not saved");
        } else if let Some(path) = &self.written {
            let name = path.file_name().map_or(path.as_os_str(), |n| n);
            let _ = writeln!(out, "saved {}", name.to_string_lossy());
        }
        out.trim_end().to_string()
    }
}

/// `amb query <state> --queries <json>`: answer each query against the state
/// loaded from `path` (an empty state if it does not exist).
pub fn run_queries(path: &Path, queries: &str) -> Result<serde_json::Value, Error> {
    run_queries_inside(path, queries, &|| Ok(None))
}

/// [`run_queries`] on the sidecar of a photo that may keep an edit inside
/// its own file (`inside` reads that XMP packet): with no sidecar yet, the
/// answers are about that edit, as [`run_inside`] changes it.
pub fn run_queries_inside(
    path: &Path,
    queries: &str,
    inside: &dyn Fn() -> Result<Option<String>, Error>,
) -> Result<serde_json::Value, Error> {
    let queries = parse_queries(queries)?;
    let (state, _) = DevelopState::load_or_inside(path, inside)?;
    let answers = queries
        .iter()
        .enumerate()
        .map(|(i, q)| {
            state.query(q).map_err(|e| Error::InCommand {
                index: i,
                label: serde_json::to_value(q)
                    .ok()
                    .and_then(|v| v["query"].as_str().map(String::from))
                    .unwrap_or_default(),
                source: Box::new(e),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::Value::Array(answers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const CMD: &str = r#"{"cmd": "set_param", "name": "Exposure2012", "value": 0.5}"#;

    fn sidecar(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("amb-edit-race-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.xmp");
        let mut s = DevelopState::new();
        s.execute_all(&parse_commands(CMD).unwrap()).unwrap();
        s.save(&path).unwrap();
        path
    }

    /// Another writer: sets Contrast2012 and a rating.
    fn other_writer(path: &Path, contrast: i32) {
        let mut s = DevelopState::load(path).unwrap();
        let c = format!(r#"{{"cmd": "set_param", "name": "Contrast2012", "value": {contrast}}}"#);
        s.execute_all(&parse_commands(&c).unwrap()).unwrap();
        s.save(path).unwrap();
        let info = crate::sidecar::PhotoInfo {
            rating: Some(5),
            ..Default::default()
        };
        let text = std::fs::read_to_string(path).unwrap();
        let both = crate::sidecar::with_info(Some(&text), &info).unwrap();
        crate::sidecar::write_atomic(path, &both).unwrap();
    }

    fn req(path: &Path) -> EditRequest<'_> {
        EditRequest {
            sidecar: path,
            commands: r#"{"cmd": "set_param", "name": "Shadows2012", "value": 30}"#,
            out: None,
            dry_run: false,
            ai_ok: true,
        }
    }

    #[test]
    fn an_edit_that_loses_a_race_replays_on_the_new_file() {
        let path = sidecar("replay");
        let first = Cell::new(true);
        let r = req(&path);
        let cmds = parse_commands(r.commands).unwrap();
        apply(&r, &cmds, &|| Ok(None), &|| {
            if first.replace(false) {
                other_writer(&path, 20);
            }
        })
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Contrast2012"), "{text}");
        assert!(text.contains("Shadows2012"), "{text}");
        assert_eq!(crate::sidecar::read_info(&text).rating, Some(5));
    }

    #[test]
    fn an_edit_that_keeps_losing_writes_nothing() {
        let path = sidecar("giveup");
        let n = Cell::new(0);
        let r = req(&path);
        let cmds = parse_commands(r.commands).unwrap();
        let err = apply(&r, &cmds, &|| Ok(None), &|| {
            n.set(n.get() + 1);
            // A different value each time, so the file always differs.
            other_writer(&path, 10 + n.get());
        })
        .unwrap_err();
        assert!(err.to_string().contains("kept changing"), "{err}");
        assert_eq!(n.get() as usize, MAX_REPLAYS);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("Shadows2012"), "{text}");
        assert!(text.contains("13"), "{text}");
    }
}
