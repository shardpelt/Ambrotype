// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb keywords`: the catalogue's keywords as a list or a tree; rename,
//! merge, move and remove them in every sidecar; synonyms for search.
//! The work is `amb_library::keywords`.

use std::collections::BTreeMap;

use amb_library::keywords::{self as kw, Edit, Node, Report};

use crate::organise::{Options, open_catalog, report_errors};
use crate::print_json;

const USAGE: &str = "keywords [list | tree] | rename <PATH>... --to <NEWPATH> | move <PATH> --under <PARENT> | remove <PATH>... | synonyms <PATH> [--set \"a, b\"]";

/// `amb keywords`.
pub(crate) fn keywords(
    args: &[&str],
    options: &Options,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    match args {
        [] | ["list"] => list(options, json),
        ["tree"] => tree(options, json),
        ["rename", from @ ..] if !from.is_empty() => {
            let to = options
                .get("--to")
                .ok_or("keywords rename needs --to NEWPATH")?;
            let edits = from.iter().map(|f| Edit::Rename {
                from: f.to_string(),
                to: to.to_string(),
            });
            run(options, edits, dry_run, json)
        }
        ["move", path] => {
            let under = options
                .get("--under")
                .ok_or("keywords move needs --under PARENT (\"\" for the top)")?;
            let edit = Edit::Move {
                path: path.to_string(),
                under: under.to_string(),
            };
            run(options, [edit], dry_run, json)
        }
        ["remove", from @ ..] if !from.is_empty() => {
            let edits = from.iter().map(|f| Edit::Remove {
                path: f.to_string(),
            });
            run(options, edits, dry_run, json)
        }
        ["synonyms", path] => synonyms(path, options.get("--set").copied(), dry_run, json),
        _ => Err(USAGE.into()),
    }
}

/// The flat keywords with their counts, as before.
fn list(options: &Options, json: bool) -> Result<(), String> {
    let cat = open_catalog(options)?;
    let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for (_, info) in kw::current(&cat) {
        for k in &info.keywords {
            counts
                .entry(k.to_lowercase())
                .or_insert_with(|| (k.clone(), 0))
                .1 += 1;
        }
    }
    if json {
        let list: Vec<_> = counts.values().collect();
        return print_json(&serde_json::to_value(list).map_err(|e| e.to_string())?);
    }
    for (k, n) in counts.values() {
        println!("{n:>6}  {k}");
    }
    Ok(())
}

fn tree(options: &Options, json: bool) -> Result<(), String> {
    let cat = open_catalog(options)?;
    let infos = kw::current(&cat);
    let nodes = kw::tree(infos.iter().map(|(_, i)| i), &kw::load_synonyms());
    if json {
        return print_json(&serde_json::to_value(&nodes).map_err(|e| e.to_string())?);
    }
    fn show(nodes: &[Node], depth: usize) {
        for n in nodes {
            let syn = if n.synonyms.is_empty() {
                String::new()
            } else {
                format!("  (also: {})", n.synonyms.join(", "))
            };
            println!("{:>6}  {}{}{syn}", n.count, "  ".repeat(depth), n.name);
            show(&n.children, depth + 1);
        }
    }
    show(&nodes, 0);
    Ok(())
}

/// Make each edit on every photo, then carry the synonyms along.
fn run(
    options: &Options,
    edits: impl IntoIterator<Item = Edit>,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    let cat = open_catalog(options)?;
    let mut changed = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut errors = Vec::new();
    for edit in edits {
        // An edit that fails is reported with the rest: the ones before it are written.
        match kw::apply(&cat, &edit, dry_run) {
            Ok(Report {
                changed: done,
                errors: failed,
                ..
            }) => {
                errors.extend(failed);
                for p in done {
                    if seen.insert(p.clone()) {
                        changed.push(p);
                    }
                }
            }
            Err(e) => {
                errors.push(e);
                continue;
            }
        }
        if !dry_run {
            if let Err(e) = kw::follow_synonyms(&edit) {
                errors.push(e);
            }
        }
    }
    if json {
        print_json(&serde_json::json!({ "changed": changed, "errors": errors }))?;
        return report_errors(&errors);
    }
    eprintln!(
        "{} {} photo{}",
        if dry_run { "Would change" } else { "Changed" },
        changed.len(),
        if changed.len() == 1 { "" } else { "s" }
    );
    report_errors(&errors)
}

fn synonyms(path: &str, set: Option<&str>, dry_run: bool, json: bool) -> Result<(), String> {
    let set = set.map(|w| {
        w.split(',')
            .map(|w| w.trim().to_string())
            .collect::<Vec<_>>()
    });
    let words = match &set {
        Some(words) if dry_run => {
            let file = kw::Synonyms::editor_file().ok_or("no config folder to keep synonyms in")?;
            let mut syn = kw::Synonyms::load(&file)?;
            syn.set(path, words);
            syn.get(path)
        }
        _ => {
            if let Some(words) = &set {
                kw::set_synonyms(path, words)?;
            }
            kw::load_synonyms().get(path)
        }
    };
    let dry = dry_run && set.is_some();
    if json {
        return print_json(&serde_json::json!({ "path": path, "synonyms": words, "dry_run": dry }));
    }
    if dry {
        println!("Would set the synonyms of {path} to:");
    }
    println!("{}", words.join(", "));
    Ok(())
}
