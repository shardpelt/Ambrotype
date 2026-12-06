// SPDX-License-Identifier: GPL-3.0-or-later
//! A photo's edit, found the one way everything finds it: its sidecar when
//! it has one, else the edit the photo keeps inside its own file, else a
//! new edit.
//!
//! Lightroom keeps a DNG's edit, and a JPEG's or TIFF's, in the file's own
//! XMP packet, not beside it. Rendering reads it there
//! (`amb_ops::render::read_edit`, through [`inside`]). Everything that
//! changes an edit must start from it too ([`load`], [`run`]): started from
//! nothing, the sidecar it writes holds only the change, and from then on
//! hides the photo's own edit. A sidecar that exists always wins.

use std::path::{Path, PathBuf};

use amb_protocol::edit::{EditReport, EditRequest};
use amb_protocol::{DevelopState, Error};

/// The file that holds `target`'s edit: a sidecar (`.xmp`) itself, or the
/// photo's sidecar.
pub fn sidecar_of(target: &Path) -> PathBuf {
    if has_extension(target, "xmp") {
        target.to_path_buf()
    } else {
        amb_engine::sidecar_path(target)
    }
}

/// The XMP packet a photo keeps inside its own file: a DNG's, or a rendered
/// image's (JPEG, TIFF, PNG, WebP). `target` is the photo, or its sidecar
/// (the photo is then the one beside it). `None` for another kind of file,
/// one without a packet, or one that can't be read.
pub fn inside(target: &Path) -> Option<String> {
    let photo = if has_extension(target, "xmp") {
        photo_beside(target)?
    } else {
        target.to_path_buf()
    };
    if !(amb_engine::raster::is_raster(&photo) || has_extension(&photo, "dng")) {
        return None;
    }
    let bytes =
        amb_presets::files::read_limited(&photo, amb_presets::limits::MAX_EMBEDDED_BYTES).ok()?;
    amb_presets::find_embedded_xmp(&bytes).map(str::to_string)
}

/// The photo whose sidecar is `sidecar`, when it is of a kind that keeps
/// its edit inside: `photo.jpg` for `photo.jpg.xmp`, the DNG of the same
/// name for `photo.xmp`. A virtual copy (`photo.copy-2.xmp`) is its own
/// edit, so it has none.
fn photo_beside(sidecar: &Path) -> Option<PathBuf> {
    if amb_engine::virtual_copy_of(sidecar).is_some() {
        return None;
    }
    // A rendered image keeps its extension in its sidecar's name.
    let direct = sidecar.with_extension("");
    if amb_engine::raster::is_raster(&direct) && direct.is_file() {
        return Some(direct);
    }
    // The DNG's name as it is on disk (`IMG.dng` or `IMG.DNG`), read from
    // the folder rather than guessed.
    let stem = sidecar.file_stem()?;
    let dir = match sidecar.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|p| p.file_stem() == Some(stem) && has_extension(p, "dng") && p.is_file())
}

fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// A photo's edit, read to be changed and saved back.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub state: DevelopState,
    /// Where it is saved: the photo's sidecar.
    pub sidecar: PathBuf,
    /// The sidecar isn't written yet.
    pub created: bool,
    /// The photo's own packet, when the edit was read from it.
    inside: Option<String>,
}

impl Loaded {
    /// The sidecar isn't written yet and the edit is the one the photo
    /// keeps inside its own file.
    pub fn from_photo(&self) -> bool {
        self.inside.is_some()
    }

    /// Save to the sidecar. A new sidecar of a photo that keeps its edit
    /// inside also keeps the rest of that packet (rating, keywords), as the
    /// editor's first save does.
    pub fn save(&self) -> Result<(), Error> {
        self.state
            .save_merged(&self.sidecar, self.inside.as_deref())
    }
}

/// The edit of `target` (a photo, or its sidecar), to change and save back.
/// A sidecar that exists and can't be read is an error, never "none".
pub fn load(target: &Path) -> Result<Loaded, Error> {
    let sidecar = sidecar_of(target);
    let created = !sidecar.exists();
    let (state, inside) = DevelopState::load_or_inside(&sidecar, || inside(target))?;
    Ok(Loaded {
        state,
        sidecar,
        created,
        inside,
    })
}

/// The commands [`run`] gives a photo's edit.
#[derive(Debug, Clone, Copy, Default)]
pub struct Commands<'a> {
    /// JSON: one command object or an array of them. With `compact`, a line
    /// such as `exp=+0.5 con+=10`.
    pub text: &'a str,
    pub compact: bool,
    /// Report the diff without writing anything.
    pub dry_run: bool,
    /// The person said yes to the photo's first AI part
    /// ([`EditRequest::ai_ok`]).
    pub ai_ok: bool,
}

/// Run `commands` on the edit of `target` (a photo, or its sidecar) as one
/// transaction and save its sidecar: [`amb_protocol::edit::run`] for a
/// photo, starting from the photo's own edit when it has no sidecar yet.
pub fn run(target: &Path, commands: &Commands) -> Result<EditReport, Error> {
    let sidecar = sidecar_of(target);
    let req = EditRequest {
        sidecar: &sidecar,
        commands: commands.text,
        out: None,
        dry_run: commands.dry_run,
        ai_ok: commands.ai_ok,
    };
    amb_protocol::edit::run_inside(&req, commands.compact, &|| inside(target))
}

/// `amb edit`: [`amb_protocol::edit::run`] on a state file as given (a
/// sidecar, a `.json` state). A sidecar that isn't written yet starts from
/// the edit inside the photo beside it.
pub fn run_file(req: &EditRequest) -> Result<EditReport, Error> {
    amb_protocol::edit::run_inside(req, false, &|| inside(req.sidecar))
}

/// Answer `queries` (JSON) about the edit of `target` (a photo, or its
/// sidecar).
pub fn query(target: &Path, queries: &str) -> Result<serde_json::Value, Error> {
    amb_protocol::edit::run_queries_inside(&sidecar_of(target), queries, &|| inside(target))
}

/// `amb query`: [`query`] on a state file as given.
pub fn query_file(file: &Path, queries: &str) -> Result<serde_json::Value, Error> {
    amb_protocol::edit::run_queries_inside(file, queries, &|| inside(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_presets::Value;
    use std::collections::BTreeMap;

    /// A folder for one test, empty.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("amb-edit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A file that holds an XMP packet with Lightroom's Level Upright and
    /// three stars among other bytes, as a DNG or a JPEG edited in
    /// Lightroom does. Nothing here decodes it.
    fn with_edit_inside(path: &Path) {
        let settings = BTreeMap::from([
            ("PerspectiveUpright".to_string(), Value::Number(3.0)),
            ("Contrast2012".to_string(), Value::Number(20.0)),
        ]);
        let packet = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag)
            .replace("<rdf:Description ", "<rdf:Description xmp:Rating=\"3\" ")
            .replace(
                "<rdf:RDF ",
                "<rdf:RDF xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" ",
            );
        let mut bytes = vec![0xffu8, 0xd8, 0x00];
        bytes.extend_from_slice(packet.as_bytes());
        bytes.extend_from_slice(&[0x00, 0xff]);
        std::fs::write(path, bytes).unwrap();
    }

    fn number(state: &DevelopState, name: &str) -> Option<f64> {
        state.settings().get(name).and_then(Value::as_f64)
    }

    const EXPOSURE: Commands = Commands {
        text: "exp=+0.25",
        compact: true,
        dry_run: false,
        ai_ok: false,
    };

    #[test]
    fn an_edit_of_a_dng_starts_from_the_edit_inside_it() {
        let dir = folder("dng");
        let photo = dir.join("IMG_0001.dng");
        with_edit_inside(&photo);
        let sidecar = dir.join("IMG_0001.xmp");

        // A dry run reads the photo's own edit and writes nothing.
        let dry = run(
            &photo,
            &Commands {
                dry_run: true,
                ..EXPOSURE
            },
        )
        .unwrap();
        assert!(dry.from_photo && dry.created && dry.written.is_none());
        assert!(!sidecar.exists());

        let report = run(&photo, &EXPOSURE).unwrap();
        assert!(report.from_photo, "{}", report.to_text());
        assert!(report.to_text().contains("inside the photo"));
        // The new sidecar holds the photo's own settings and the change,
        // and the rest of the packet (its stars).
        let saved = DevelopState::load(&sidecar).unwrap();
        assert_eq!(number(&saved, "PerspectiveUpright"), Some(3.0));
        assert_eq!(number(&saved, "Contrast2012"), Some(20.0));
        assert_eq!(number(&saved, "Exposure2012"), Some(0.25));
        let text = std::fs::read_to_string(&sidecar).unwrap();
        assert_eq!(amb_protocol::sidecar::read_info(&text).rating, Some(3));

        // From then on the sidecar is the edit: a change in it stays, and
        // the packet isn't read again.
        let again = run(
            &photo,
            &Commands {
                text: "con=5",
                ..EXPOSURE
            },
        )
        .unwrap();
        assert!(!again.from_photo && !again.created);
        let saved = DevelopState::load(&sidecar).unwrap();
        assert_eq!(number(&saved, "Contrast2012"), Some(5.0));
        assert_eq!(number(&saved, "Exposure2012"), Some(0.25));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_that_exists_wins_over_the_edit_inside() {
        let dir = folder("sidecar-wins");
        let photo = dir.join("IMG_0002.dng");
        with_edit_inside(&photo);
        let sidecar = dir.join("IMG_0002.xmp");
        let mut ours = DevelopState::new();
        ours.execute_all(&amb_protocol::compact::parse("con=-10").unwrap())
            .unwrap();
        ours.save(&sidecar).unwrap();

        let loaded = load(&photo).unwrap();
        assert!(!loaded.from_photo() && !loaded.created);
        assert_eq!(number(&loaded.state, "Contrast2012"), Some(-10.0));
        assert_eq!(number(&loaded.state, "PerspectiveUpright"), None);
        run(&photo, &EXPOSURE).unwrap();
        let saved = DevelopState::load(&sidecar).unwrap();
        assert_eq!(number(&saved, "PerspectiveUpright"), None);
        assert_eq!(number(&saved, "Exposure2012"), Some(0.25));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_named_before_it_exists_finds_its_photo() {
        // `amb edit IMG.xmp` and `amb do IMG.xmp`: the sidecar is named, the
        // photo that keeps the edit is beside it.
        let dir = folder("named");
        let (dng, jpeg) = (dir.join("IMG_0003.DNG"), dir.join("scan.jpg"));
        with_edit_inside(&dng);
        with_edit_inside(&jpeg);
        for sidecar in [dir.join("IMG_0003.xmp"), dir.join("scan.jpg.xmp")] {
            let loaded = load(&sidecar).unwrap();
            assert!(loaded.from_photo(), "{}", sidecar.display());
            assert_eq!(number(&loaded.state, "PerspectiveUpright"), Some(3.0));
            let answers = query_file(&sidecar, r#"[{"query":"list_params"}]"#).unwrap();
            assert!(answers.to_string().contains("PerspectiveUpright"));
            let commands = r#"[{"cmd":"set_param","name":"Exposure2012","value":0.25}]"#;
            let report = run_file(&EditRequest {
                sidecar: &sidecar,
                commands,
                out: None,
                dry_run: false,
                ai_ok: false,
            })
            .unwrap();
            assert!(report.from_photo);
            let saved = DevelopState::load(&sidecar).unwrap();
            assert_eq!(number(&saved, "PerspectiveUpright"), Some(3.0));
            assert_eq!(number(&saved, "Exposure2012"), Some(0.25));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_dng_or_a_rendered_image_keeps_its_edit_inside() {
        let dir = folder("kinds");
        // Another raw's packet is left alone, as rendering leaves it.
        let raw = dir.join("IMG_0004.nef");
        with_edit_inside(&raw);
        assert!(inside(&raw).is_none());
        let loaded = load(&raw).unwrap();
        assert!(loaded.created && !loaded.from_photo());
        assert!(loaded.state.settings().is_empty());
        // A virtual copy is its own edit, never the photo's.
        let photo = dir.join("IMG_0005.dng");
        with_edit_inside(&photo);
        assert!(inside(&dir.join("IMG_0005.copy-2.xmp")).is_none());
        // A file without a packet, and no file at all.
        let plain = dir.join("IMG_0006.dng");
        std::fs::write(&plain, [0u8; 64]).unwrap();
        assert!(inside(&plain).is_none());
        assert!(inside(&dir.join("IMG_0007.dng")).is_none());
        assert!(!load(&dir.join("IMG_0007.dng")).unwrap().from_photo());
        // A packet that isn't XMP we can read is left alone too.
        let broken = dir.join("IMG_0008.dng");
        std::fs::write(&broken, b"<x:xmpmeta><rdf:RDF <</x:xmpmeta>").unwrap();
        assert!(!load(&broken).unwrap().from_photo());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
