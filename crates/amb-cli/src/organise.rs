// SPDX-License-Identifier: GPL-3.0-or-later
//! The library from the command line, as the editor's library does it:
//! photo info and tagging many photos at once, places (GPX tracks),
//! duplicates and bursts, moving, renaming and deleting with companions,
//! keywords, collections, and photos moved outside the app. Everything goes
//! into the photos' XMP sidecars; the catalogue and collections follow
//! moves.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use amb_library::catalog::{self, Catalog};
use amb_library::collections;
use amb_library::files::{self, Target};
use amb_protocol::sidecar::{self, Flag};

use crate::print_json;

pub(crate) type Options<'a> = BTreeMap<&'a str, &'a str>;

/// As [`photos`], folders with all their subfolders' photos too.
pub(crate) fn photos_deep(args: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for a in args {
        let p = std::path::absolute(a).map_err(|e| format!("{a}: {e}"))?;
        if p.is_dir() {
            out.extend(
                amb_library::folder::tree_paths(&p)?
                    .into_iter()
                    .map(|(p, _)| p),
            );
        } else {
            out.extend(photos(&[a])?);
        }
    }
    Ok(out)
}

/// The photos named: files as given, folders as the photos in them.
pub(crate) fn photos(args: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for a in args {
        // Absolute, as the catalogue and collections keep them.
        let p = std::path::absolute(a).map_err(|e| format!("{a}: {e}"))?;
        if p.is_dir() {
            out.extend(amb_library::folder::photo_paths(&p)?);
        } else if p.is_file() {
            out.push(p);
        } else {
            return Err(format!("{a}: no such photo or folder"));
        }
    }
    if out.is_empty() {
        return Err("no photos".into());
    }
    Ok(out)
}

pub(crate) fn open_catalog(options: &Options) -> Result<Catalog, String> {
    let path = catalog_path(options)?;
    if options.contains_key("--dry-run") {
        return Catalog::open_copy(&path);
    }
    open_catalog_at(&path)
}

/// `--catalog FILE`, or the editor's own catalogue.
pub(crate) fn catalog_path(options: &Options) -> Result<PathBuf, String> {
    match options.get("--catalog") {
        Some(p) => Ok(PathBuf::from(p)),
        None => {
            catalog::default_path().ok_or_else(|| "no config folder: give --catalog FILE".into())
        }
    }
}

/// Open the catalogue at `path`; when it was damaged and a new one started,
/// say so. Every command opens it here, so none does it without a word.
pub(crate) fn open_catalog_at(path: &Path) -> Result<Catalog, String> {
    let cat = Catalog::open(path)?;
    if let Some(line) = cat.damaged_notice() {
        eprintln!("{line}");
    }
    Ok(cat)
}

fn collections_dir(options: &Options) -> Result<PathBuf, String> {
    match options.get("--collections") {
        Some(d) => Ok(PathBuf::from(d)),
        None => collections::editor_dir()
            .ok_or_else(|| "no config folder: give --collections DIR".into()),
    }
}

pub(crate) use amb_library::info::{read_info, read_to_change, write_info};

/// "1 photo", "2 photos".
fn photos_n(n: usize) -> String {
    format!("{n} photo{}", if n == 1 { "" } else { "s" })
}

fn list(v: &str) -> Vec<String> {
    v.split(',')
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .collect()
}

/// `amb info`: what each photo's sidecar says.
pub(crate) fn info(args: &[&str], json: bool) -> Result<(), String> {
    let photos = photos(args)?;
    if json {
        let all: Vec<serde_json::Value> = photos
            .iter()
            .map(|p| serde_json::json!({ "path": p, "info": read_info(p) }))
            .collect();
        return print_json(&serde_json::Value::Array(all));
    }
    for p in &photos {
        let i = read_info(p);
        let mut parts = Vec::new();
        if let Some(r) = i.rating {
            parts.push("*".repeat(r.into()));
        }
        if let Some(l) = &i.label {
            parts.push(l.clone());
        }
        if let Some(f) = i.flag {
            parts.push(f.name().into());
        }
        if !i.keywords.is_empty() {
            parts.push(format!("[{}]", i.keywords.join(", ")));
        }
        for (name, v) in [
            ("title", &i.title),
            ("caption", &i.caption),
            ("creator", &i.creator),
            ("©", &i.copyright),
        ] {
            if let Some(v) = v.as_deref().filter(|v| !v.is_empty()) {
                parts.push(format!("{name}: {v}"));
            }
        }
        if let Some((lat, lon)) = i.place() {
            parts.push(format!("at {lat:.5},{lon:.5}"));
        }
        if let Some(s) = &i.stack {
            parts.push(format!(
                "stack {}{}",
                s.id,
                if s.top { " (top)" } else { "" }
            ));
        }
        if let Some(o) = i.orientation {
            parts.push(format!("orientation {o}"));
        }
        println!("{}  {}", p.display(), parts.join("  "));
    }
    Ok(())
}

/// `amb tag`: one change to many photos' rating, label, flag, keywords,
/// title, caption, creator, copyright, place and orientation.
pub(crate) fn tag(
    args: &[&str],
    options: &Options,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    let photos = photos(args)?;
    let change = tag_change(options)?;
    // A turn is checked on every photo first, so a refusal changes none.
    if change.turns() {
        for p in &photos {
            if amb_engine::virtual_copy_of(p).is_some() {
                return Err(format!(
                    "{}: a virtual copy turns with its photo: turn the photo itself",
                    p.display()
                ));
            }
        }
    }
    let (mut out, mut errors) = (Vec::new(), Vec::new());
    for p in &photos {
        let written = if dry_run {
            read_to_change(p).and_then(|i| change.base(i, p).map(|base| change.apply(&base)))
        } else {
            amb_library::info::change_info(p, &change)
        };
        match written {
            Ok(info) => {
                out.push(serde_json::json!({ "path": p, "info": info, "dry_run": dry_run }))
            }
            Err(e) => errors.push(format!("{}: {e}", p.display())),
        }
    }
    if json {
        print_json(&serde_json::Value::Array(out))?;
    } else {
        eprintln!(
            "{} {}",
            if dry_run { "Would change" } else { "Changed" },
            photos_n(photos.len() - errors.len())
        );
    }
    report_errors(&errors)
}

/// The change `amb tag`'s flags ask for (one `InfoChange`, as the editor and
/// the MCP server use).
fn tag_change(options: &Options) -> Result<amb_library::info::InfoChange, String> {
    let rating = options
        .get("--rating")
        .map(|r| {
            r.parse::<u8>()
                .ok()
                .filter(|r| *r <= 5)
                .ok_or(format!("--rating {r}: 0 to 5"))
        })
        .transpose()?;
    let label = options
        .get("--label")
        .map(|l| match l.to_lowercase().as_str() {
            "none" => String::new(),
            _ => l.to_string(),
        });
    let flag = options
        .get("--flag")
        .map(|f| match *f {
            "none" | "" => Ok(String::new()),
            f => Flag::parse(f)
                .map(|_| f.to_string())
                .ok_or(format!("--flag {f}: pick, reject or none")),
        })
        .transpose()?;
    let gps = options
        .get("--place")
        .map(|p| match *p {
            "none" | "" => Ok(String::new()),
            p => sidecar::parse_place(p)
                .map(|(a, b)| format!("{a:.6},{b:.6}"))
                .ok_or(format!("--place {p}: latitude,longitude or none")),
        })
        .transpose()?;
    // Quarter turns clockwise, as the photo is seen.
    let rotate = options
        .get("--rotate")
        .map(|r| match *r {
            "left" => Ok(-1),
            "right" => Ok(1),
            "180" => Ok(2),
            r => Err(format!("--rotate {r}: left, right or 180")),
        })
        .transpose()?;
    let flip = options
        .get("--flip")
        .map(|f| match *f {
            "horizontal" => Ok(true),
            f => Err(format!("--flip {f}: horizontal")),
        })
        .transpose()?
        .unwrap_or(false);
    let text = |key: &str| options.get(key).map(|v| v.to_string());
    let change = amb_library::info::InfoChange {
        rating,
        label,
        flag,
        add_keywords: options.get("--add").map(|v| list(v)).unwrap_or_default(),
        remove_keywords: options.get("--remove").map(|v| list(v)).unwrap_or_default(),
        title: text("--title"),
        caption: text("--caption"),
        creator: text("--creator"),
        copyright: text("--copyright"),
        gps,
        rotate,
        flip,
        ..Default::default()
    };
    if change.rating.is_none()
        && change.label.is_none()
        && change.flag.is_none()
        && change.gps.is_none()
        && !change.turns()
        && change.add_keywords.is_empty()
        && change.remove_keywords.is_empty()
        && change.title.is_none()
        && change.caption.is_none()
        && change.creator.is_none()
        && change.copyright.is_none()
    {
        return Err("nothing to change: give --rating, --label, --flag, --add, --remove, --title, --caption, --creator, --copyright, --place, --rotate or --flip".into());
    }
    Ok(change)
}

/// `amb duplicates`: same files, alike pictures and bursts; best first.
pub(crate) fn duplicates(args: &[&str], options: &Options, json: bool) -> Result<(), String> {
    use amb_library::duplicates::{self, Options as Find};
    let photos = photos(args)?;
    let cat = open_catalog(options)?;
    let find = Find {
        max_bits: match options.get("--alike") {
            Some(b) => b.parse().map_err(|_| format!("--alike {b}: 0 to 20"))?,
            None => Find::default().max_bits,
        },
        burst_seconds: match options.get("--burst") {
            Some(s) => s.parse().map_err(|_| format!("--burst {s}: seconds"))?,
            None => Find::default().burst_seconds,
        },
        stop: None,
    };
    let thumb = |p: &Path| amb_library::contact::preview(p, 256);
    let groups = duplicates::find(&cat, &photos, find, &thumb, &|_, _| {});
    let (stack, reject) = (
        options.contains_key("--stack"),
        options.contains_key("--reject"),
    );
    let mut errors = Vec::new();
    for g in &groups {
        if stack {
            errors.extend(stack_group(&g.photos).err());
        }
        if reject {
            errors.extend(reject_group(&g.photos));
        }
    }
    if json {
        // What was done, so a script needn't guess from the flags it passed.
        let mut v = serde_json::to_value(&groups).map_err(|e| e.to_string())?;
        for group in v.as_array_mut().into_iter().flatten() {
            group["stacked"] = stack.into();
            group["rejected"] = reject.into();
        }
        print_json(&v)?;
        return report_errors(&errors);
    }
    for g in &groups {
        println!("{:?}:", g.kind);
        for (k, p) in g.photos.iter().enumerate() {
            println!("  {} {}", if k == 0 { "*" } else { " " }, p.display());
        }
    }
    let extra: usize = groups.iter().map(|g| g.photos.len() - 1).sum();
    eprintln!(
        "{} group{}, {} you may not need (* the best){}",
        groups.len(),
        if groups.len() == 1 { "" } else { "s" },
        photos_n(extra),
        match (stack, reject) {
            (true, true) => "; stacked, the rest rejected",
            (true, false) => "; stacked",
            (false, true) => "; the best picked, the rest rejected",
            _ => "",
        }
    );
    report_errors(&errors)
}

/// Put a group's photos in one stack, the best on top. The id is the
/// library's (`stack_with`), so two runs never share one.
fn stack_group(photos: &[PathBuf]) -> Result<(), String> {
    let Some((top, rest)) = photos.split_first() else {
        return Ok(());
    };
    let mut original = read_to_change(top)?;
    for p in rest {
        if let Some(joined) = amb_library::info::stack_with(&original, p)? {
            original = write_info(top, &joined)?;
        }
    }
    Ok(())
}

/// Pick the best of a group and reject the rest, on photos with no flag yet:
/// the user's own picks and rejects stay. Returns the errors, one per photo.
fn reject_group(photos: &[PathBuf]) -> Vec<String> {
    let mut errors = Vec::new();
    for (k, p) in photos.iter().enumerate() {
        if read_info(p).flag.is_some() {
            continue;
        }
        let change = amb_library::info::InfoChange {
            flag: Some(if k == 0 { "pick" } else { "reject" }.into()),
            ..Default::default()
        };
        if let Err(e) = amb_library::info::change_info(p, &change) {
            errors.push(format!("{}: {e}", p.display()));
        }
    }
    errors
}

/// Print each error and fail when there are any; the other photos were done.
pub(crate) fn report_errors(errors: &[String]) -> Result<(), String> {
    for e in errors {
        eprintln!("amb: {e}");
    }
    match errors.len() {
        0 => Ok(()),
        n => Err(format!("{n} photo(s) couldn't be changed; the others were")),
    }
}

/// `amb move`, `amb rename`, `amb sort`: plan, show, then move each photo
/// with its sidecar, JPEG twin and virtual copies.
pub(crate) fn relocate(
    kind: &str,
    args: &[&str],
    options: &Options,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    let photos = photos(args)?;
    let target = match kind {
        "move" => Target::Move {
            folder: PathBuf::from(options.get("--to").ok_or("move needs --to DIR")?),
        },
        "rename" => Target::Rename {
            template: options
                .get("--name")
                .ok_or("rename needs --name TEMPLATE, e.g. trip_{seq}")?
                .to_string(),
        },
        _ => Target::Dated {
            root: PathBuf::from(options.get("--into").ok_or("sort needs --into DIR")?),
            template: options
                .get("--by")
                .unwrap_or(&"{yyyy}/{yyyy}-{mm}-{dd}")
                .to_string(),
        },
    };
    let plan = files::plan(&photos, &target)?;
    let done = if dry_run {
        None
    } else {
        Some(files::apply(&plan))
    };
    if let Some(d) = &done {
        follow(&d.moves, options);
    }
    if json {
        print_json(&serde_json::json!({ "plan": plan, "done": done }))?;
        return match done {
            Some(d) if !d.errors.is_empty() => Err(format!("{} couldn't be moved", d.errors.len())),
            _ => Ok(()),
        };
    }
    for p in &plan {
        println!("{} -> {}", p.photo.display(), p.to.display());
    }
    match done {
        None => eprintln!(
            "Would move {} ({} files); without --dry-run it happens",
            photos_n(plan.len()),
            plan.iter().map(|p| p.files.len()).sum::<usize>()
        ),
        Some(d) => {
            for e in &d.errors {
                eprintln!("error: {e}");
            }
            eprintln!("Moved {} ({} files)", photos_n(d.photos), d.files);
            if !d.kept.is_empty() {
                eprintln!("{}", files::kept_line(d.kept.len()));
            }
            if !d.errors.is_empty() {
                return Err(format!("{} couldn't be moved", d.errors.len()));
            }
        }
    }
    Ok(())
}

/// The catalogue and collections follow moved files.
fn follow(moves: &[(PathBuf, PathBuf)], options: &Options) {
    if let Ok(cat) = open_catalog(options) {
        cat.forget(&moves.iter().map(|m| m.0.clone()).collect::<Vec<_>>());
    }
    if let Ok(dir) = collections_dir(options) {
        for e in collections::relink(&dir, moves).errors {
            eprintln!("amb: collection not updated: {e}");
        }
    }
}

/// `amb trash`: photos with all their files to the system's trash.
pub(crate) fn trash(
    args: &[&str],
    options: &Options,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    let photos = photos(args)?;
    let files: Vec<PathBuf> = photos.iter().flat_map(|p| files::companions(p)).collect();
    if dry_run {
        if json {
            return print_json(&serde_json::json!({
                "dry_run": true, "photos": photos.len(), "files": files,
            }));
        }
        for f in &files {
            println!("{}", f.display());
        }
        eprintln!("Would move these to the trash");
        return Ok(());
    }
    let n = files::trash(&photos)?;
    if let Ok(cat) = open_catalog(options) {
        cat.forget(&photos);
    }
    eprintln!("Moved {} ({n} files) to the trash", photos_n(photos.len()));
    if json {
        return print_json(&serde_json::json!({
            "dry_run": false, "photos": photos.len(), "files": files, "trashed": n,
        }));
    }
    Ok(())
}

/// `amb catalog missing` and `amb catalog relink <DIR>`.
pub(crate) fn missing(relink: Option<&str>, options: &Options, json: bool) -> Result<(), String> {
    let cat = open_catalog(options)?;
    let missing = cat.missing();
    let Some(dir) = relink else {
        if json {
            return print_json(
                &serde_json::to_value(missing.iter().map(|m| &m.0).collect::<Vec<_>>())
                    .map_err(|e| e.to_string())?,
            );
        }
        for (p, _) in &missing {
            println!("{}", p.display());
        }
        eprintln!(
            "{} not where the catalogue last saw them",
            photos_n(missing.len())
        );
        return Ok(());
    };
    // Absolute, as the catalogue and collections keep them.
    let dir = std::path::absolute(dir).map_err(|e| format!("{dir}: {e}"))?;
    let found = files::find_moved(&missing, &dir);
    follow(&found, options);
    cat.records(&found.iter().map(|f| f.1.clone()).collect::<Vec<_>>());
    if json {
        return print_json(&serde_json::to_value(&found).map_err(|e| e.to_string())?);
    }
    for (a, b) in &found {
        println!("{} -> {}", a.display(), b.display());
    }
    eprintln!(
        "Found {} of {} missing",
        found.len(),
        photos_n(missing.len())
    );
    Ok(())
}

/// `amb collection`: the editor's collections.
pub(crate) fn collection(args: &[&str], options: &Options, json: bool) -> Result<(), String> {
    let dir = collections_dir(options)?;
    match args {
        [] | ["list"] => {
            let all = collections::list(&dir);
            if json {
                return print_json(&serde_json::to_value(&all).map_err(|e| e.to_string())?);
            }
            for c in all {
                println!("{:>5}  {}{}", c.count, c.set.map(|s| format!("{s} / ")).unwrap_or_default(), c.name);
            }
            Ok(())
        }
        ["show", name] => {
            let (_, c) = collections::find(&dir, name)?.ok_or(format!("no collection {name:?}"))?;
            if json {
                return print_json(&serde_json::to_value(&c.photos).map_err(|e| e.to_string())?);
            }
            for p in &c.photos {
                println!("{}{}", p.display(), if p.exists() { "" } else { "  (missing)" });
            }
            Ok(())
        }
        ["add", name, rest @ ..] if !rest.is_empty() => {
            let c = collections::add(&dir, name, &photos(rest)?)?;
            if json {
                return print_json(&serde_json::json!({ "name": c.name, "photos": c.photos.len() }));
            }
            eprintln!("{} in {:?}", photos_n(c.photos.len()), c.name);
            Ok(())
        }
        ["remove", name, rest @ ..] if !rest.is_empty() => {
            // Gone files can be taken out too, so they aren't checked.
            let paths: Vec<PathBuf> = rest
                .iter()
                .map(|p| std::path::absolute(p).unwrap_or_else(|_| PathBuf::from(p)))
                .collect();
            let c = collections::remove(&dir, name, &paths)?;
            if json {
                return print_json(&serde_json::json!({ "name": c.name, "photos": c.photos.len() }));
            }
            eprintln!("{} in {:?}", photos_n(c.photos.len()), c.name);
            Ok(())
        }
        ["delete", name] => {
            collections::delete(&dir, name)?;
            if json {
                return print_json(&serde_json::json!({ "deleted": name }));
            }
            Ok(())
        }
        _ => Err("collection [list] | show <NAME> | add <NAME> <PHOTO>... | remove <NAME> <PHOTO>... | delete <NAME>".into()),
    }
}

/// The change effects a slideshow knows (the editor's `ui/library/slideshow.js`).
pub(crate) const SLIDE_EFFECTS: [&str; 6] = ["none", "fade", "slide", "zoom", "black", "random"];

/// `amb slideshow`: opens the editor straight into a slideshow of the photos
/// (folders as the photos in them), with the slideshow dialog's options.
pub(crate) fn slideshow(args: &[&str], options: &Options, dry_run: bool) -> Result<(), String> {
    let deep = options.contains_key("--subfolders");
    let photos = if deep {
        photos_deep(args)?
    } else {
        photos(args)?
    };
    if photos.is_empty() {
        return Err("no photos to show".into());
    }
    let seconds = options.get("--seconds").copied().unwrap_or("4");
    if !seconds.parse::<u32>().is_ok_and(|s| (1..=600).contains(&s)) {
        return Err(format!("--seconds {seconds}: a whole number from 1 to 600"));
    }
    let effect = options.get("--effect").copied().unwrap_or("fade");
    if !SLIDE_EFFECTS.contains(&effect) {
        return Err(format!(
            "--effect {effect}: one of {}",
            SLIDE_EFFECTS.join(", ")
        ));
    }
    let mut gui_args = vec![
        "--slideshow".to_string(),
        "--seconds".into(),
        seconds.into(),
        "--effect".into(),
        effect.into(),
    ];
    for flag in ["--shuffle", "--window", "--subfolders"] {
        if options.contains_key(flag) {
            gui_args.push(flag.into());
        }
    }
    // Folders stay folders, so the command line stays short.
    for a in args {
        let p = std::path::absolute(a).map_err(|e| format!("{a}: {e}"))?;
        gui_args.push(p.to_string_lossy().into_owned());
    }
    let editor = editor_path();
    if dry_run {
        println!("{} {}", editor.display(), gui_args.join(" "));
        eprintln!("Would show {}", photos_n(photos.len()));
        return Ok(());
    }
    std::process::Command::new(&editor)
        .args(&gui_args)
        .spawn()
        .map_err(|e| {
            format!(
                "couldn't start the editor ({}): {e}; set AMB_EDITOR to its path",
                editor.display()
            )
        })?;
    eprintln!("Showing {}", photos_n(photos.len()));
    Ok(())
}

/// The editor: AMB_EDITOR, else next to `amb` (where the installers put
/// both), else `ambrotype` on the PATH.
fn editor_path() -> PathBuf {
    if let Some(p) = std::env::var_os("AMB_EDITOR") {
        return PathBuf::from(p);
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        for name in ["ambrotype", "Ambrotype"] {
            let p = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            if p.is_file() {
                return p;
            }
        }
    }
    PathBuf::from("ambrotype")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photos_in(name: &str, n: usize) -> (PathBuf, Vec<PathBuf>) {
        let dir = std::env::temp_dir().join(format!("amb-organise-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let photos = (0..n)
            .map(|i| {
                let p = dir.join(format!("IMG_{i}.dng"));
                std::fs::write(&p, b"x").unwrap();
                p
            })
            .collect();
        (dir, photos)
    }

    #[test]
    fn reject_keeps_a_flag_the_user_set() {
        let (dir, p) = photos_in("reject", 3);
        let mut info = read_info(&p[1]);
        info.flag = Some(Flag::Pick);
        write_info(&p[1], &info).unwrap();
        let mut info = read_info(&p[0]);
        info.flag = Some(Flag::Reject);
        write_info(&p[0], &info).unwrap();
        assert!(reject_group(&p).is_empty());
        let flags: Vec<_> = p.iter().map(|p| read_info(p).flag).collect();
        // The user's Reject on the best and Pick on the second stay.
        assert_eq!(
            flags,
            [Some(Flag::Reject), Some(Flag::Pick), Some(Flag::Reject)]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_groups_never_share_a_stack() {
        let (dir, p) = photos_in("stack", 4);
        stack_group(&p[..2]).unwrap();
        stack_group(&p[2..]).unwrap();
        let stack = |i: usize| read_info(&p[i]).stack.unwrap();
        assert_eq!(stack(0).id, stack(1).id);
        assert_eq!(stack(2).id, stack(3).id);
        assert_ne!(stack(0).id, stack(2).id);
        assert!(stack(0).top && !stack(1).top);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
