// SPDX-License-Identifier: GPL-3.0-or-later
//! Keywords as a tree, as Lightroom keeps them: `Places|Europe|Rotterdam`.
//!
//! A photo's `keywords` stay the flat list (`dc:subject`) and its
//! `keyword_paths` the paths (`lr:hierarchicalSubject`). This is the one home
//! of what is done with them: reading a path someone typed, the tree with its
//! counts, renaming, moving and removing a keyword everywhere, and synonyms
//! (kept in the config folder, not in sidecars) that search expands.
//!
//! A path is written with `|` between its parts; typing `>` works too.
//! Adding a path also adds each of its parts as a keyword, as Lightroom does.

use crate::catalog::Catalog;
use crate::info::{InfoChange, change_info};
use amb_protocol::sidecar::PhotoInfo;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Between the parts of a path in a sidecar.
pub const SEP: &str = "|";
/// The synonyms' file in the config folder.
const SYNONYMS_FILE: &str = "keywords.json";

/// Most levels a keyword path may have; deeper ones are dropped. The tree
/// is built and freed one call per level, so a sidecar with a path of
/// 100,000 parts would overflow the stack. Lightroom's own limit is far
/// lower in practice.
pub const MAX_KEYWORD_DEPTH: usize = 32;

/// The parts of a keyword path: split on `|` or `>`, trimmed, none empty,
/// at most `MAX_KEYWORD_DEPTH`.
pub fn parse_path(s: &str) -> Vec<String> {
    s.split(['|', '>'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .take(MAX_KEYWORD_DEPTH)
        .map(str::to_string)
        .collect()
}

fn join(parts: &[String]) -> String {
    parts.join(SEP)
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn has(list: &[String], name: &str) -> bool {
    list.iter().any(|k| same(k, name))
}

fn starts_with(parts: &[String], prefix: &[String]) -> bool {
    parts.len() >= prefix.len() && parts.iter().zip(prefix).all(|(a, b)| same(a, b))
}

/// Add what someone typed: a name, or a path with all its parts as keywords.
pub fn add_entry(info: &mut PhotoInfo, entry: &str) {
    let parts = parse_path(entry);
    for part in &parts {
        if !has(&info.keywords, part) {
            info.keywords.push(part.clone());
        }
    }
    if parts.len() > 1 && !has(&info.keyword_paths, &join(&parts)) {
        info.keyword_paths.push(join(&parts));
    }
}

/// One keyword (or a keyword and everything under it) changed on every photo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edit {
    /// `from` becomes `to`. A path moves its subtree; a single name is
    /// renamed wherever it is (as a keyword, and as a part of any path).
    Rename { from: String, to: String },
    /// `path` goes under `under` (empty: to the top).
    Move { path: String, under: String },
    /// `path` and everything under it goes.
    Remove { path: String },
}

/// The edit as parts: what to find, what it becomes (`None`: removed), and
/// whether a single name is found at any depth.
struct Rewrite {
    from: Vec<String>,
    to: Option<Vec<String>>,
    anywhere: bool,
}

impl Edit {
    fn rewrite(&self) -> Option<Rewrite> {
        let (from, to, anywhere) = match self {
            Edit::Rename { from, to } => {
                let from = parse_path(from);
                let any = from.len() == 1;
                (from, Some(parse_path(to)), any)
            }
            Edit::Move { path, under } => {
                let from = parse_path(path);
                let mut to = parse_path(under);
                to.push(from.last()?.clone());
                (from, Some(to), false)
            }
            Edit::Remove { path } => {
                let from = parse_path(path);
                let any = from.len() == 1;
                (from, None, any)
            }
        };
        if from.is_empty() || to.as_ref().is_some_and(Vec::is_empty) {
            return None;
        }
        Some(Rewrite { from, to, anywhere })
    }
}

impl Rewrite {
    /// Where in `parts` the thing is found.
    fn find(&self, parts: &[String]) -> Option<usize> {
        if self.anywhere {
            parts.iter().position(|p| same(p, &self.from[0]))
        } else {
            starts_with(parts, &self.from).then_some(0)
        }
    }
}

/// `info` with the edit made, or `None` when the photo doesn't have the keyword.
pub fn edit_info(info: &PhotoInfo, edit: &Edit) -> Option<PhotoInfo> {
    let rw = edit.rewrite()?;
    let mut out = info.clone();
    // Paths: the affected ones become new ones (or go); `gone` are the names
    // that were under the edit, `made` the names the new paths have.
    let (mut paths, mut gone, mut made): (Vec<String>, Vec<String>, Vec<String>) =
        Default::default();
    let mut other: Vec<Vec<String>> = Vec::new();
    let mut touched = false;
    for p in &info.keyword_paths {
        let parts = parse_path(p);
        let Some(at) = rw.find(&parts) else {
            other.push(parts);
            paths.push(p.clone());
            continue;
        };
        touched = true;
        // A removal keeps what is above the keyword; a move or rename
        // takes the old path's parts unless the new one has them.
        let from_part = if rw.to.is_some() {
            at
        } else {
            at + rw.from.len() - 1
        };
        gone.extend(parts[from_part..].iter().cloned());
        if let Some(to) = &rw.to {
            let mut new = parts[..at].to_vec();
            new.extend(to.iter().cloned());
            new.extend(parts[at + rw.from.len()..].iter().cloned());
            made.extend(new.iter().cloned());
            paths.push(join(&new));
        }
    }
    // A flat keyword with no path of its own: a single name given.
    if rw.from.len() == 1 && has(&info.keywords, &rw.from[0]) {
        let covered = info
            .keyword_paths
            .iter()
            .any(|p| parse_path(p).last().is_some_and(|l| same(l, &rw.from[0])));
        if !covered {
            touched = true;
            gone.push(rw.from[0].clone());
            if let Some(to) = &rw.to {
                made.extend(to.iter().cloned());
                if to.len() > 1 {
                    paths.push(join(to));
                }
            }
        }
    }
    if !touched {
        return None;
    }
    let still: HashSet<String> = other.iter().flatten().map(|p| p.to_lowercase()).collect();
    for name in gone {
        // A rename that only changes case is a change; the same spelling is not.
        if !made.contains(&name) && !still.contains(&name.to_lowercase()) {
            out.keywords.retain(|k| !same(k, &name));
        }
    }
    for name in made {
        if !has(&out.keywords, &name) {
            out.keywords.push(name);
        }
    }
    out.keyword_paths = paths;
    Some(out.cleaned()).filter(|c| *c != info.cleaned())
}

/// What an operation did (or would do, on a dry run).
#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub dry_run: bool,
    /// The photos changed.
    pub changed: Vec<PathBuf>,
    /// A line for each photo whose sidecar couldn't be written; the rest are
    /// still changed.
    pub errors: Vec<String>,
}

/// Every photo the catalogue can reach, read again where its file changed.
pub fn current(cat: &Catalog) -> Vec<(PathBuf, PhotoInfo)> {
    let paths: Vec<PathBuf> = cat
        .all()
        .into_iter()
        .filter(|e| !e.offline)
        .map(|e| e.path)
        .collect();
    let records = cat.records(&paths);
    paths
        .into_iter()
        .zip(records)
        .map(|(p, r)| (p, r.info))
        .collect()
}

/// Make `edit` on every photo that has the keyword; sidecars are written
/// unless `dry_run`. A photo that can't be written goes in `errors`.
pub fn apply(cat: &Catalog, edit: &Edit, dry_run: bool) -> Result<Report, String> {
    let write = |path: &Path, edit: &Edit| {
        let change = InfoChange {
            keyword_edit: Some(edit.clone()),
            ..Default::default()
        };
        change_info(path, &change)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    apply_edits(cat, std::slice::from_ref(edit), dry_run, &write, &|_, _| {})
}

/// Make all of `edits`, in order, with one read of the catalogue. `write`
/// makes one edit on one photo (the editor writes the open photo through its
/// session); a photo that can't be written goes in `errors` and the rest are
/// still changed. `progress` gets (photos done, photos).
pub fn apply_edits(
    cat: &Catalog,
    edits: &[Edit],
    dry_run: bool,
    write: &dyn Fn(&Path, &Edit) -> Result<(), String>,
    progress: &dyn Fn(usize, usize),
) -> Result<Report, String> {
    let mut report = Report {
        dry_run,
        ..Default::default()
    };
    let photos = current(cat);
    let total = photos.len();
    for (n, (path, mut info)) in photos.into_iter().enumerate() {
        progress(n + 1, total);
        let mut changed = false;
        for edit in edits {
            // Each edit sees what the ones before it made.
            let Some(next) = edit_info(&info, edit) else {
                continue;
            };
            if !dry_run {
                if let Err(e) = write(&path, edit) {
                    report.errors.push(format!("{}: {e}", path.display()));
                    break;
                }
            }
            info = next;
            changed = true;
        }
        if changed {
            report.changed.push(path);
        }
    }
    Ok(report)
}

/// `from_path` becomes `to_path` on every photo (see [`Edit::Rename`]).
pub fn rename(
    cat: &Catalog,
    from_path: &str,
    to_path: &str,
    dry_run: bool,
) -> Result<Report, String> {
    let edit = Edit::Rename {
        from: from_path.into(),
        to: to_path.into(),
    };
    apply(cat, &edit, dry_run)
}

/// `path` goes under `new_parent` (empty: to the top level).
pub fn move_under(
    cat: &Catalog,
    path: &str,
    new_parent: &str,
    dry_run: bool,
) -> Result<Report, String> {
    let edit = Edit::Move {
        path: path.into(),
        under: new_parent.into(),
    };
    apply(cat, &edit, dry_run)
}

/// `path` and everything under it goes from every photo.
pub fn remove(cat: &Catalog, path: &str, dry_run: bool) -> Result<Report, String> {
    apply(cat, &Edit::Remove { path: path.into() }, dry_run)
}

/// A keyword in the tree.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Node {
    pub name: String,
    /// Its whole path, parts joined with `|`.
    pub path: String,
    /// Photos that have it (a photo counts once, for each node on its paths).
    pub count: usize,
    pub synonyms: Vec<String>,
    pub children: Vec<Node>,
}

#[derive(Default)]
struct Build {
    name: String,
    path: String,
    count: usize,
    kids: BTreeMap<String, Build>,
}

impl Build {
    fn finish(self, syn: &Synonyms) -> Node {
        Node {
            synonyms: syn.get(&self.path),
            children: self.kids.into_values().map(|k| k.finish(syn)).collect(),
            name: self.name,
            path: self.path,
            count: self.count,
        }
    }
}

/// The keywords of all `infos` as a tree: every path, and each flat keyword
/// that is in none of its photo's paths as a top-level node. A to Z.
pub fn tree<'a>(infos: impl IntoIterator<Item = &'a PhotoInfo>, syn: &Synonyms) -> Vec<Node> {
    let mut top: BTreeMap<String, Build> = BTreeMap::new();
    for info in infos {
        let mut counted: HashSet<String> = HashSet::new();
        let mut walk = |parts: &[String]| {
            let mut level = &mut top;
            for i in 0..parts.len() {
                let key = parts[i].to_lowercase();
                let node = level.entry(key).or_insert_with(|| Build {
                    name: parts[i].clone(),
                    path: join(&parts[..=i]),
                    ..Default::default()
                });
                if counted.insert(node.path.to_lowercase()) {
                    node.count += 1;
                }
                level = &mut node.kids;
            }
        };
        let mut in_paths: HashSet<String> = HashSet::new();
        for p in &info.keyword_paths {
            let parts = parse_path(p);
            in_paths.extend(parts.iter().map(|x| x.to_lowercase()));
            walk(&parts);
        }
        for k in &info.keywords {
            if !in_paths.contains(&k.to_lowercase()) {
                walk(std::slice::from_ref(k));
            }
        }
    }
    top.into_values().map(|b| b.finish(syn)).collect()
}

/// Synonyms: other words for a keyword, kept in the config folder
/// (`keywords.json`), so searching finds the keyword by them. Sidecars never
/// hold them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Synonyms {
    /// A keyword's path to its other words.
    #[serde(default)]
    pub synonyms: BTreeMap<String, Vec<String>>,
}

impl Synonyms {
    /// The editor's file, shared with `amb`.
    pub fn editor_file() -> Option<PathBuf> {
        Some(crate::editor_config_dir()?.join(SYNONYMS_FILE))
    }

    /// The file's synonyms; none when it is missing. A file we can't read
    /// or parse is an error, so the next save doesn't wipe it.
    pub fn load(file: &Path) -> Result<Synonyms, String> {
        let text = amb_presets::files::read_existing(file).map_err(|e| {
            format!(
                "Couldn't read {} ({e}), so it was left as it was.",
                file.display()
            )
        })?;
        match text {
            None => Ok(Synonyms::default()),
            Some(t) => serde_json::from_str(&t).map_err(|e| {
                format!(
                    "Couldn't read {} ({e}), so it was left as it was.",
                    file.display()
                )
            }),
        }
    }

    pub fn save(&self, file: &Path) -> Result<(), String> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        amb_presets::files::write_atomic(file, text.as_bytes())
            .map_err(|e| format!("{}: {e}", file.display()))
    }

    /// The words for the keyword at `path`.
    pub fn get(&self, path: &str) -> Vec<String> {
        let key = join(&parse_path(path)).to_lowercase();
        self.synonyms
            .iter()
            .find(|(k, _)| k.to_lowercase() == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    /// Set the words for `path` (trimmed, once each); none removes the entry.
    pub fn set(&mut self, path: &str, words: &[String]) {
        let key = join(&parse_path(path));
        self.synonyms.retain(|k, _| !same(k, &key));
        let mut seen = HashSet::new();
        let words: Vec<String> = words
            .iter()
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty() && seen.insert(w.to_lowercase()))
            .collect();
        if !key.is_empty() && !words.is_empty() {
            self.synonyms.insert(key, words);
        }
    }

    /// The keyword names `word` stands for (the last part of each path with
    /// a synonym that has `word` in it, ignoring case, as a search matches);
    /// empty when it is no one's synonym.
    pub fn expand(&self, word: &str) -> Vec<String> {
        let word = word.trim().to_lowercase();
        let mut out: Vec<String> = Vec::new();
        for (path, words) in self.synonyms.iter().filter(|_| !word.is_empty()) {
            if words.iter().any(|w| w.to_lowercase().contains(&word)) {
                if let Some(leaf) = parse_path(path).pop() {
                    if !has(&out, &leaf) {
                        out.push(leaf);
                    }
                }
            }
        }
        out
    }

    /// Carry the words along when a keyword is renamed, moved or removed.
    pub fn follow(&mut self, edit: &Edit) {
        let Some(rw) = edit.rewrite() else { return };
        let old = std::mem::take(&mut self.synonyms);
        for (key, words) in old {
            let parts = parse_path(&key);
            match (rw.find(&parts), &rw.to) {
                (Some(_), None) => {}
                (Some(at), Some(to)) => {
                    let mut new = parts[..at].to_vec();
                    new.extend(to.iter().cloned());
                    new.extend(parts[at + rw.from.len()..].iter().cloned());
                    self.synonyms.insert(join(&new), words);
                }
                (None, _) => {
                    self.synonyms.insert(key, words);
                }
            }
        }
    }
}

/// The editor's synonyms (none without a config folder).
pub fn load_synonyms() -> Synonyms {
    Synonyms::editor_file()
        .and_then(|f| Synonyms::load(&f).ok())
        .unwrap_or_default()
}

/// Set the words for `path` in the editor's file.
pub fn set_synonyms(path: &str, words: &[String]) -> Result<(), String> {
    let file = Synonyms::editor_file().ok_or("no config folder to keep synonyms in")?;
    let mut syn = Synonyms::load(&file)?;
    syn.set(path, words);
    syn.save(&file)
}

/// Move the editor's synonyms along with an edit (nothing without a config folder).
pub fn follow_synonyms(edit: &Edit) -> Result<(), String> {
    let Some(file) = Synonyms::editor_file().filter(|f| f.is_file()) else {
        return Ok(());
    };
    let mut syn = Synonyms::load(&file)?;
    syn.follow(edit);
    syn.save(&file)
}

#[cfg(test)]
mod tests;
