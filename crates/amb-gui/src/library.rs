// SPDX-License-Identifier: GPL-3.0-or-later
//! The library: a folder of raws as a grid, to sort, filter, rate, label and
//! keyword many photos at once, paste one photo's edit onto others, and
//! export a selection.
//!
//! Everything here reads and writes the photos' XMP sidecars, the same files
//! the editor and Lightroom use; the catalogue (`folder::catalog`) only
//! remembers what was read from them, until they change. Edits go through
//! `amb-protocol` commands like every other edit.

use crate::folder::{self, FolderPhoto};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// A photo in the grid: its folder entry and the shot (when it was taken,
/// camera, lens, exposure) from the raw's header.
#[derive(Debug, Clone, Serialize)]
pub struct LibraryPhoto {
    #[serde(flatten)]
    pub photo: FolderPhoto,
    #[serde(flatten)]
    pub shot: amb_library::catalog::Shot,
    /// On a drive that isn't plugged in: listed from the catalogue.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub offline: bool,
}

/// The raws in `dir` and every subfolder, in name order, with their capture
/// times (read from the raw headers in parallel; no image is decoded).
pub fn list_tree(dir: &Path) -> Result<Vec<LibraryPhoto>, String> {
    Ok(with_times(folder::list_tree(dir)?))
}

/// The photos of several folders in one grid, the first folder's first, each
/// listed once. With more than one folder, names start with their folder's
/// name (`2026-07/IMG_1.nef`) so photos with the same name can be told apart.
/// A folder that can't be read goes into `unread`, as its error, and the
/// others are listed; an error only when none can be.
pub fn list_many(
    dirs: &[PathBuf],
    subfolders: bool,
    unread: &mut Vec<String>,
) -> Result<Vec<LibraryPhoto>, String> {
    let mut seen = std::collections::HashSet::new();
    let mut all = Vec::new();
    let mut offline = Vec::new();
    for dir in dirs {
        let prefix = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|_| dirs.len() > 1);
        // On a drive that isn't plugged in: the photos as last read.
        if !dir.is_dir() {
            let known = catalog_folder(dir, subfolders);
            if !known.is_empty() {
                offline.extend(known.into_iter().map(|mut p| {
                    if let Some(f) = &prefix {
                        p.photo.name = format!("{f}/{}", p.photo.name);
                    }
                    p
                }));
                continue;
            }
        }
        let photos = if subfolders {
            folder::list_tree(dir)
        } else {
            folder::list_dir(dir)
        };
        let photos = match photos {
            Ok(p) => p,
            Err(e) => {
                unread.push(e);
                continue;
            }
        };
        all.extend(
            photos
                .into_iter()
                .filter(|p| seen.insert(p.path.clone()))
                .map(|mut p| {
                    if let Some(f) = &prefix {
                        p.name = format!("{f}/{}", p.name);
                    }
                    p
                }),
        );
    }
    if !dirs.is_empty() && unread.len() == dirs.len() {
        return Err(unread.join("\n"));
    }
    let mut out = with_times(all);
    out.extend(offline);
    Ok(out)
}

/// The catalogue's photos in `dir` (and its subfolders), named as a folder
/// listing names them, each marked offline when `dir` can't be reached.
pub fn catalog_folder(dir: &Path, subfolders: bool) -> Vec<LibraryPhoto> {
    folder::catalog()
        .entries_in(dir, subfolders)
        .into_iter()
        .filter_map(|e| {
            let source =
                amb_engine::virtual_copy_of(&e.path).map_or_else(|| e.path.clone(), |(p, _)| p);
            let parent = source.parent()?.to_path_buf();
            let rel = parent.strip_prefix(dir).ok()?.to_path_buf();
            if !subfolders && !rel.as_os_str().is_empty() {
                return None;
            }
            let (mut photo, shot) = folder::from_record(&e.path, e.record);
            if !rel.as_os_str().is_empty() {
                photo.name = format!("{}/{}", rel.display(), photo.name);
            }
            Some(LibraryPhoto {
                photo,
                shot,
                offline: e.offline,
            })
        })
        .collect()
}

/// The photos under a smart collection's folders that meet its rules.
pub fn smart_photos(s: &amb_library::smart::SmartCollection) -> Vec<LibraryPhoto> {
    // Folders indexed whole are answered from the catalogue, no disk walk.
    if let Some(found) = amb_library::smart::from_catalog(folder::catalog(), s) {
        let want: std::collections::HashSet<String> =
            found.iter().map(|p| p.display().to_string()).collect();
        let mut seen = std::collections::HashSet::new();
        return s
            .folders
            .iter()
            .flat_map(|f| catalog_folder(f, true))
            .filter(|p| want.contains(&p.photo.path) && seen.insert(p.photo.path.clone()))
            .collect();
    }
    let mut seen = std::collections::HashSet::new();
    s.folders
        .iter()
        .filter_map(|f| list_tree(f).ok())
        .flatten()
        .filter(|p| seen.insert(p.photo.path.clone()))
        .filter(|p| {
            let facts = amb_library::smart::Facts {
                name: &p.photo.name,
                rating: p.photo.rating,
                label: p.photo.label.as_deref(),
                flag: p.photo.flag.map(|f| f.name()),
                keywords: &p.photo.keywords,
                edited: p.photo.edited,
                captured: p.shot.captured.as_deref(),
                camera: p.shot.camera.as_deref(),
                lens: p.shot.lens.as_deref(),
                iso: p.shot.iso,
                focal: p.shot.focal,
            };
            s.matches(&facts)
        })
        .collect()
}

/// Every photo the catalogue knows (every folder shown in the library so
/// far), newest first, each named with its folder (`2026-07/IMG_1.nef`).
pub fn all_photos() -> Vec<LibraryPhoto> {
    folder::catalog()
        .all()
        .into_iter()
        .map(|e| {
            let (mut photo, shot) = folder::from_record(&e.path, e.record);
            let parent =
                amb_engine::virtual_copy_of(&e.path).map_or_else(|| e.path.clone(), |(p, _)| p);
            if let Some(f) = parent.parent().and_then(|d| d.file_name()) {
                photo.name = format!("{}/{}", f.to_string_lossy(), photo.name);
            }
            LibraryPhoto {
                photo,
                shot,
                offline: e.offline,
            }
        })
        .collect()
}

/// The photos of a collection, in its order, and the paths no longer there.
pub fn list_paths(paths: &[PathBuf]) -> (Vec<LibraryPhoto>, Vec<String>) {
    let (here, gone): (Vec<PathBuf>, Vec<PathBuf>) =
        paths.iter().cloned().partition(|p| p.is_file());
    (
        with_times(folder::describe(here)),
        gone.iter().map(|p| p.display().to_string()).collect(),
    )
}

/// The shots from the raw headers: from the catalogue, or read in parallel.
fn with_times(photos: Vec<FolderPhoto>) -> Vec<LibraryPhoto> {
    let paths: Vec<PathBuf> = photos.iter().map(|p| PathBuf::from(&p.path)).collect();
    let records = folder::catalog().records(&paths);
    photos
        .into_iter()
        .zip(records)
        .map(|(photo, r)| LibraryPhoto {
            photo,
            shot: r.shot,
            offline: false,
        })
        .collect()
}

pub use amb_library::info::{InfoChange, change_info};

pub use amb_library::virtual_copy::create as create_virtual_copy;

/// Delete a virtual copy (its sidecar); never a photo or its own sidecar.
pub fn delete_virtual_copy(copy: &Path) -> Result<(), String> {
    if amb_engine::virtual_copy_of(copy).is_none() {
        return Err(format!("{} is not a virtual copy", copy.display()));
    }
    std::fs::remove_file(copy).map_err(|e| format!("{}: {e}", copy.display()))
}

/// The groups of settings "Paste settings" offers (not metadata).
#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub name: String,
    pub label: String,
    /// Ticked unless the user changes it: everything but crop and geometry,
    /// which rarely carry over from one photo to another.
    pub default: bool,
}

pub fn paste_groups() -> Vec<Group> {
    amb_protocol::catalog::Catalog::builtin()
        .groups()
        .iter()
        .filter(|g| !["metadata", "process"].contains(&g.name.as_str()))
        .map(|g| Group {
            name: g.name.clone(),
            label: g.label.clone(),
            default: !["crop", "transform", "local", "retouch"].contains(&g.name.as_str()),
        })
        .collect()
}

/// The commands that give a photo `source`'s settings in `groups`: those
/// groups reset, then the source applied as a preset limited to them (so a
/// setting the source leaves at its default is reset on the target too).
pub fn paste_commands(source: &Path, groups: &[String]) -> Vec<amb_protocol::Command> {
    use amb_protocol::Command;
    let mut cmds: Vec<Command> = groups
        .iter()
        .map(|g| Command::ResetGroup { group: g.clone() })
        .collect();
    if source.is_file() {
        cmds.push(Command::ApplyPreset {
            path: source.display().to_string(),
            amount: 100.0,
            include_groups: Some(groups.to_vec()),
            exclude_groups: None,
        });
    }
    cmds
}

/// Paste onto a photo that isn't open: through the protocol, into its
/// sidecar (onto the edit the photo keeps inside, when it has no sidecar).
pub fn paste_to_file(photo: &Path, commands: &[amb_protocol::Command]) -> Result<(), String> {
    // Not a sidecar for a photo that was moved or renamed meanwhile.
    if !amb_engine::source_path(photo).is_file() {
        return Err(format!(
            "{}: the photo isn't there any more",
            photo.display()
        ));
    }
    let text = serde_json::to_string(commands).map_err(|e| e.to_string())?;
    // Its callers already asked through `ask_first_ai`.
    let commands = amb_library::edit::Commands {
        text: &text,
        compact: false,
        dry_run: false,
        ai_ok: true,
    };
    amb_library::edit::run(photo, &commands)
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", photo.display()))
}

/// A batch edit that would give any photo its first AI part is refused with
/// [`session::AI_ASK`] before anything is written, unless the person already
/// said yes (`ai_ok`). `open` is the open photo's path and state (its edit may
/// be unsaved); the others are read from their sidecars. A sidecar that
/// can't be read counts as no: the real write reports why.
pub fn ask_first_ai(
    ai_ok: Option<bool>,
    open: Option<(&Path, &amb_protocol::DevelopState)>,
    jobs: &[(&Path, &[amb_protocol::Command])],
) -> Result<(), String> {
    if ai_ok == Some(true) {
        return Ok(());
    }
    let adds = |(photo, cmds): &(&Path, &[amb_protocol::Command])| match open {
        Some((p, state)) if p == *photo => state.adds_first_ai_part(cmds),
        _ => amb_library::edit::load(photo).is_ok_and(|edit| edit.state.adds_first_ai_part(cmds)),
    };
    if jobs.iter().any(adds) {
        return Err(crate::session::AI_ASK.into());
    }
    Ok(())
}

/// The open photo's path and a copy of its state, for [`ask_first_ai`].
pub fn open_state(
    slot: &std::sync::Mutex<Option<crate::session::Session>>,
) -> Option<(PathBuf, amb_protocol::DevelopState)> {
    let guard = crate::state::locked(slot);
    guard.as_ref().map(|s| (s.path.clone(), s.state.clone()))
}

/// Change the photo at `path`: `open` when it is the open one (its session,
/// so the editor stays in step), else `file` (its sidecar) with the photo's
/// lock free, so nothing waits for the disk. A photo opened while `file`
/// wrote reads the sidecar again, and `reloaded` sees it.
pub fn open_or_file<T, E: From<String>>(
    slot: &std::sync::Mutex<Option<crate::session::Session>>,
    path: &Path,
    open: impl FnOnce(&mut crate::session::Session) -> Result<T, E>,
    file: impl FnOnce() -> Result<T, E>,
    reloaded: impl FnOnce(&crate::session::Session),
) -> Result<T, E> {
    if let Some(s) = crate::state::locked(slot)
        .as_mut()
        .filter(|s| s.path == path)
    {
        return open(s);
    }
    let out = file()?;
    if let Some(s) = crate::state::locked(slot)
        .as_mut()
        .filter(|s| s.path == path)
    {
        // The change is made, so an error here is not its error.
        if let Ok(Some(_)) = s.reload_sidecar() {
            reloaded(s);
        }
    }
    Ok(out)
}

/// What a batch export did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ExportedMany {
    pub written: Vec<String>,
    pub errors: Vec<String>,
    /// Photos exported without an effect that failed, with which and why.
    pub not_rendered: Vec<String>,
}

/// Export each photo with its own edit, rating, label and keywords into
/// `dir`, with the same export `settings`. One failure doesn't stop the
/// rest. `progress(done, total, name)` is called before each photo.
pub fn export_many(
    paths: &[String],
    dir: &Path,
    name_template: Option<&str>,
    settings: &amb_export::ExportSettings,
    include_tags: bool,
    lens: &crate::LensSources,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> ExportedMany {
    let mut taken = std::collections::HashSet::new();
    let mut out = ExportedMany::default();
    for (i, path) in paths.iter().enumerate() {
        let p = Path::new(path);
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        progress(i, paths.len(), &name);
        let own = || {
            let stem = p.file_stem().unwrap_or_default().to_string_lossy();
            // Beside its raw, a JPEG of the same name is hidden as the raw's
            // pair: the name one photo's export suggests, instead.
            if p.parent() == Some(dir) {
                format!("{stem}-edited")
            } else {
                stem.into_owned()
            }
        };
        let stem = match name_template {
            Some(t) => amb_library::import::file_name(t, p, i as u32 + 1).unwrap_or_else(|_| own()),
            None => own(),
        };
        let dest = amb_ops::export_batch::unique_name(
            dir,
            &stem,
            settings.format.extension(),
            &mut taken,
            true,
            settings.small_copy.is_some(),
        );
        let o = amb_ops::render::PhotoOptions { include_tags };
        let result = amb_ops::render::photo(p, &dest, settings, lens, &o);
        match result {
            Ok(r) => {
                out.written.push(dest.display().to_string());
                for l in r.not_rendered {
                    out.not_rendered.push(format!("{name}: {l}"));
                }
            }
            Err(e) => out.errors.push(format!("{name}: {e}")),
        }
    }
    progress(paths.len(), paths.len(), "");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_protocol::sidecar;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("amb-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_copy_sidecar_without_its_photo_is_not_deleted() {
        let dir = temp("orphan-copy");
        let orphan = dir.join("gone.copy-2.xmp");
        std::fs::write(&orphan, "x").unwrap();
        assert!(delete_virtual_copy(&orphan).is_err());
        assert!(orphan.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn dng(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        amb_testkit::dng::write(
            &p,
            &amb_testkit::patterns::generate("ramp").unwrap(),
            &Default::default(),
        )
        .unwrap();
        p
    }

    #[test]
    fn applying_to_a_photo_that_is_gone_writes_no_sidecar() {
        let dir = temp("paste-gone");
        let gone = dir.join("IMG_0007.nef");
        let cmds = [amb_protocol::Command::SetParam {
            name: "Exposure2012".into(),
            value: serde_json::json!(0.5),
        }];
        let err = paste_to_file(&gone, &cmds).unwrap_err();
        assert!(err.contains("isn't there any more"), "{err}");
        assert!(
            !crate::session::sidecar_path(&gone).exists(),
            "no orphan sidecar"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_several_folders_once() {
        let root = temp("many");
        let (one, two) = (root.join("one"), root.join("two"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        dng(&one, "a.dng");
        dng(&two, "a.dng");
        dng(&two, "b.dng");
        let names = |dirs: &[PathBuf]| -> Vec<String> {
            list_many(dirs, false, &mut Vec::new())
                .unwrap()
                .into_iter()
                .map(|p| p.photo.name)
                .collect()
        };
        assert_eq!(names(std::slice::from_ref(&one)), ["a.dng"]);
        assert_eq!(
            names(&[two.clone(), one.clone(), two.clone()]),
            ["two/a.dng", "two/b.dng", "one/a.dng"]
        );
        // One that is gone is told, and the others still come.
        let gone = root.join("gone");
        let mut unread = Vec::new();
        let some = list_many(&[gone.clone(), one.clone()], false, &mut unread).unwrap();
        assert_eq!(some.len(), 1);
        assert!(
            unread.len() == 1 && unread[0].contains("gone"),
            "{unread:?}"
        );
        assert!(list_many(&[gone], false, &mut Vec::new()).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn listing_carries_file_size_and_modified_time() {
        let dir = temp("facts");
        let a = dng(&dir, "a.dng");
        let listed = list_many(std::slice::from_ref(&dir), false, &mut Vec::new()).unwrap();
        let meta = std::fs::metadata(&a).unwrap();
        assert_eq!(listed[0].photo.size, Some(meta.len()));
        let ms = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert_eq!(listed[0].photo.modified, Some(ms));
        let json = serde_json::to_value(&listed[0]).unwrap();
        assert_eq!(json["size"], meta.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn changes_many_photos_info() {
        let dir = temp("info");
        let (a, b) = (dng(&dir, "a.dng"), dng(&dir, "b.dng"));
        let tag = |add: &[&str], remove: &[&str]| InfoChange {
            add_keywords: add.iter().map(|s| s.to_string()).collect(),
            remove_keywords: remove.iter().map(|s| s.to_string()).collect(),
            ..InfoChange::default()
        };
        for p in [&a, &b] {
            change_info(
                p,
                &InfoChange {
                    rating: Some(4),
                    label: Some("Green".into()),
                    ..tag(&["beach", "sun"], &[])
                },
            )
            .unwrap();
        }
        let info = change_info(&b, &tag(&["Beach", "family"], &["sun"])).unwrap();
        assert_eq!(info.keywords, ["beach", "family"]);
        assert_eq!(
            (info.rating, info.label.as_deref()),
            (Some(4), Some("Green"))
        );
        // 0 and "" clear.
        let info = change_info(
            &a,
            &InfoChange {
                rating: Some(0),
                label: Some(String::new()),
                ..InfoChange::default()
            },
        )
        .unwrap();
        assert_eq!((info.rating, info.label), (None, None));
        let listed = list_many(std::slice::from_ref(&dir), false, &mut Vec::new()).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1].photo.keywords, ["beach", "family"]);
        assert_eq!(listed[1].photo.label.as_deref(), Some("Green"));
        // Flags: set, listed, cleared; the stars stay.
        let flag = |f: &str| InfoChange {
            flag: Some(f.into()),
            ..InfoChange::default()
        };
        let info = change_info(&b, &flag("reject")).unwrap();
        assert_eq!(
            (info.flag, info.rating),
            (Some(sidecar::Flag::Reject), Some(4))
        );
        assert_eq!(
            list_many(std::slice::from_ref(&dir), false, &mut Vec::new()).unwrap()[1]
                .photo
                .flag,
            Some(sidecar::Flag::Reject)
        );
        assert_eq!(change_info(&b, &flag("")).unwrap().flag, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn virtual_copies_are_listed_after_their_photo() {
        let dir = temp("copies");
        let (a, b) = (dng(&dir, "a.dng"), dng(&dir, "b.dng"));
        change_info(
            &a,
            &InfoChange {
                rating: Some(5),
                add_keywords: vec!["sea".into()],
                ..InfoChange::default()
            },
        )
        .unwrap();
        let mut settings = std::collections::BTreeMap::new();
        settings.insert("Exposure2012".to_string(), amb_presets::Value::Number(1.0));
        let copy = create_virtual_copy(&a, &settings, vec!["sea".into()]).unwrap();
        assert!(copy.ends_with("a.copy-2.xmp"));
        let listed = list_many(std::slice::from_ref(&dir), false, &mut Vec::new()).unwrap();
        let names: Vec<&str> = listed.iter().map(|p| p.photo.name.as_str()).collect();
        assert_eq!(names, ["a.dng", "a.dng · Copy 2", "b.dng"]);
        let c = &listed[1].photo;
        assert_eq!((c.copy, c.rating, c.edited), (Some(2), None, true));
        assert_eq!(c.keywords, ["sea"]);
        // It opens as its photo with its own edit.
        let s = crate::session::Session::open(&copy).unwrap();
        assert_eq!(
            s.state.settings().get("Exposure2012"),
            Some(&amb_presets::Value::Number(1.0))
        );
        assert!(delete_virtual_copy(&b).is_err());
        delete_virtual_copy(&copy).unwrap();
        assert_eq!(
            list_many(std::slice::from_ref(&dir), false, &mut Vec::new())
                .unwrap()
                .len(),
            2
        );
        assert!(a.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pastes_settings_by_group() {
        let dir = temp("paste");
        let (src, dst) = (dng(&dir, "src.dng"), dng(&dir, "dst.dng"));
        let src_xmp = crate::session::sidecar_path(&src);
        let set = |p: &Path, json: &str| {
            paste_to_file(p, &amb_protocol::parse_commands(json).unwrap()).unwrap()
        };
        set(
            &src,
            r#"[{"cmd":"set_param","name":"Exposure2012","value":1.5},{"cmd":"set_param","name":"Clarity2012","value":20},{"cmd":"set_param","name":"Vibrance","value":30}]"#,
        );
        // The target has its own Contrast (tone, pasted: back to default) and Vibrance.
        set(
            &dst,
            r#"[{"cmd":"set_param","name":"Contrast2012","value":40},{"cmd":"set_param","name":"Vibrance","value":-10}]"#,
        );
        let groups = vec!["tone".to_string()];
        paste_to_file(&dst, &paste_commands(&src_xmp, &groups)).unwrap();
        let state = amb_protocol::DevelopState::load(&crate::session::sidecar_path(&dst)).unwrap();
        let get = |n: &str| state.settings().get(n).and_then(|v| v.as_f64());
        assert_eq!(get("Exposure2012"), Some(1.5));
        assert_eq!(get("Contrast2012"), None, "tone was reset to the source's");
        assert_eq!(get("Vibrance"), Some(-10.0), "presence wasn't pasted");
        assert!(
            paste_groups()
                .iter()
                .any(|g| g.name == "crop" && !g.default)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_many_with_their_own_tags() {
        let dir = temp("export");
        let a = dng(&dir, "a.dng");
        change_info(
            &a,
            &InfoChange {
                rating: Some(5),
                label: Some("Blue".into()),
                ..InfoChange::default()
            },
        )
        .unwrap();
        std::fs::write(dir.join("broken.dng"), "not a raw").unwrap();
        let out_dir = dir.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();
        let paths = vec![
            a.display().to_string(),
            dir.join("broken.dng").display().to_string(),
            a.display().to_string(),
        ];
        let mut seen = Vec::new();
        let r = export_many(
            &paths,
            &out_dir,
            None,
            &amb_export::ExportSettings::new(amb_export::Format::Jpeg),
            true,
            &crate::LensSources::default(),
            &mut |d, n, name| seen.push((d, n, name.to_string())),
        );
        assert_eq!(r.written.len(), 2, "{:?}", r.errors);
        assert_eq!(r.errors.len(), 1);
        assert!(r.written[1].ends_with("a-2.jpg"), "{:?}", r.written);
        let bytes = std::fs::read(&r.written[0]).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("xmp:Rating=\"5\"") && text.contains("xmp:Label=\"Blue\""));
        assert_eq!(seen.last().unwrap().0, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_beside_their_raws_are_not_named_like_them() {
        let dir = temp("export-names");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let photos = [dng(&dir, "a.dng"), dng(&dir, "b.dng")].map(|p| p.display().to_string());
        let settings = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        let names = |dir: &Path, template: Option<&str>| -> Vec<String> {
            let lens = crate::LensSources::default();
            let r = export_many(
                &photos,
                dir,
                template,
                &settings,
                true,
                &lens,
                &mut |_, _, _| {},
            );
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            let name = |p: &String| {
                Path::new(p)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            };
            r.written.iter().map(name).collect()
        };
        assert_eq!(names(&out, None), ["a.jpg", "b.jpg"]);
        assert_eq!(names(&dir, None), ["a-edited.jpg", "b-edited.jpg"]);
        // Again: nothing is written over.
        assert_eq!(names(&dir, None), ["a-edited-2.jpg", "b-edited-2.jpg"]);
        assert_eq!(
            names(&dir, Some("trip-{seq}")),
            ["trip-0001.jpg", "trip-0002.jpg"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_batch_with_a_first_ai_part_asks_before_writing() {
        let dir = temp("ai-ask");
        let (a, b) = (dng(&dir, "a.dng"), dng(&dir, "b.dng"));
        let cmds = [amb_protocol::Command::SetParam {
            name: "EnhanceDenoiseLumaAmount".into(),
            value: serde_json::json!(40),
        }];
        let jobs: Vec<(&Path, &[amb_protocol::Command])> =
            vec![(a.as_path(), &cmds), (b.as_path(), &cmds)];
        for ai_ok in [None, Some(false)] {
            assert_eq!(ask_first_ai(ai_ok, None, &jobs), Err("ai-ask".into()));
        }
        assert!(!crate::session::sidecar_path(&a).exists());
        assert!(ask_first_ai(Some(true), None, &jobs).is_ok());
        for (p, c) in &jobs {
            paste_to_file(p, c).unwrap();
        }
        assert!(crate::session::sidecar_path(&a).exists());
        // Now both hold an AI part: nothing new to ask.
        assert!(ask_first_ai(None, None, &jobs).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
