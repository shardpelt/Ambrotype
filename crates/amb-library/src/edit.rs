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
//!
//! A JPEG or TIFF that Lightroom exported is the other case: its packet
//! holds the settings it was made with, marked as already applied. They are
//! in its pixels, so they are not its edit ([`inside`] leaves them out).

use std::collections::BTreeMap;
use std::io::ErrorKind;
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
/// one without a packet, or no file at all. A photo that is there and can't
/// be read is an error: as "no edit", the next save would hide its own.
///
/// A packet whose settings are already in the pixels
/// ([`amb_presets::Preset::already_applied`], every JPEG and TIFF Lightroom
/// exports) comes back without them: read as the photo's edit they would be
/// applied a second time, and a new sidecar would keep them as one. The rest
/// of the packet stays (rating, keywords, caption), so a new sidecar starts
/// from that and an empty edit.
pub fn inside(target: &Path) -> Result<Option<String>, Error> {
    let unread = |p: &Path, e: std::io::Error| {
        Error::Io(format!(
            "couldn't read {}, which may hold the photo's edit ({e})",
            p.display()
        ))
    };
    let photo = if has_extension(target, "xmp") {
        match photo_beside(target).map_err(|e| unread(target, e))? {
            Some(photo) => photo,
            None => return Ok(None),
        }
    } else {
        target.to_path_buf()
    };
    if !(amb_engine::raster::is_raster(&photo) || has_extension(&photo, "dng")) {
        return Ok(None);
    }
    let packet = &match amb_presets::read_embedded_xmp(&photo) {
        Ok(Some(packet)) => packet,
        Ok(None) => return Ok(None),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(unread(&photo, e)),
    };
    let applied = amb_presets::Preset::parse_xmp(packet).is_ok_and(|p| p.already_applied());
    if applied {
        // The packet with no Camera Raw settings, and everything else in it.
        return Ok(amb_protocol::sidecar::merge(packet, &BTreeMap::new()).ok());
    }
    Ok(Some(packet.to_string()))
}

/// The photo whose sidecar is `sidecar`, when it is of a kind that keeps
/// its edit inside: `photo.jpg` for `photo.jpg.xmp`, the DNG of the same
/// name for `photo.xmp`. A virtual copy (`photo.copy-2.xmp`) is its own
/// edit, so it has none.
fn photo_beside(sidecar: &Path) -> std::io::Result<Option<PathBuf>> {
    if amb_engine::virtual_copy_of(sidecar).is_some() {
        return Ok(None);
    }
    // A rendered image keeps its extension in its sidecar's name.
    let direct = sidecar.with_extension("");
    if amb_engine::raster::is_raster(&direct) && direct.is_file() {
        return Ok(Some(direct));
    }
    // The DNG's name as it is on disk (`IMG.dng` or `IMG.DNG`), read from
    // the folder rather than guessed.
    let Some(stem) = sidecar.file_stem() else {
        return Ok(None);
    };
    let dir = match sidecar.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let p = entry?.path();
        if p.file_stem() == Some(stem) && has_extension(&p, "dng") && p.is_file() {
            return Ok(Some(p));
        }
    }
    Ok(None)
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
    /// The photo's own packet, when there is no sidecar yet: what the new
    /// sidecar starts from.
    inside: Option<String>,
    /// That packet held an edit (not only a rating, or settings that are in
    /// the pixels already).
    edit_inside: bool,
    /// The sidecar's bytes as read at load (`None`: there was none), to see
    /// at save whether another program wrote it since.
    seen: Option<String>,
}

impl Loaded {
    /// The sidecar isn't written yet and the edit is the one the photo
    /// keeps inside its own file.
    pub fn from_photo(&self) -> bool {
        self.edit_inside
    }

    /// Save to the sidecar. A new sidecar of a photo that keeps its edit
    /// inside also keeps the rest of that packet (rating, keywords), as the
    /// editor's first save does.
    ///
    /// Writes nothing, and says so, when the sidecar changed since [`load`]:
    /// the work in between (seconds, for a render) would otherwise wipe the
    /// other program's edit.
    pub fn save(&self) -> Result<(), Error> {
        // shortcut: this check and the rename are not one step, so a writer landing between them still loses; use a file lock (std::fs::File::lock, Rust 1.89) when rust-version allows.
        let now = amb_presets::files::read_existing(&self.sidecar)
            .map_err(|e| Error::Io(format!("{}: {e}", self.sidecar.display())))?;
        if now != self.seen {
            return Err(Error::Io(format!(
                "{}: the edit changed while this ran (another program wrote it); nothing was written, run it again",
                self.sidecar.display()
            )));
        }
        self.state
            .save_merged(&self.sidecar, self.inside.as_deref())
    }
}

/// The edit of `target` (a photo, or its sidecar), to change and save back.
/// A sidecar that exists and can't be read is an error, never "none".
pub fn load(target: &Path) -> Result<Loaded, Error> {
    let sidecar = sidecar_of(target);
    let created = !sidecar.exists();
    let seen = amb_presets::files::read_existing(&sidecar)
        .map_err(|e| Error::Io(format!("{}: {e}", sidecar.display())))?;
    let (state, inside) = DevelopState::load_or_inside(&sidecar, || inside(target))?;
    Ok(Loaded {
        edit_inside: inside.is_some() && !state.settings().is_empty(),
        state,
        sidecar,
        created,
        inside,
        seen,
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
/// the edit inside the photo beside it. Another `out` that is some photo's
/// sidecar is refused.
pub fn run_file(req: &EditRequest) -> Result<EditReport, Error> {
    if let Some(out) = req.out {
        refuse_another_sidecar(req.sidecar, out)?;
    }
    amb_protocol::edit::run_inside(req, false, &|| inside(req.sidecar))
}

/// Writing `input`'s edit to `out` would replace the whole edit of the photo
/// whose sidecar `out` is, a virtual copy included. A new sidecar would hide
/// the edit a photo keeps inside its own file, or has in a Lightroom
/// catalogue opened in place.
fn refuse_another_sidecar(input: &Path, out: &Path) -> Result<(), Error> {
    if !has_extension(out, "xmp") {
        return Ok(());
    }
    let refused = || {
        Error::Io(format!(
            "{}: it is another photo's sidecar, so nothing was written; give --out a new name",
            out.display()
        ))
    };
    if !out.exists() {
        let own = std::path::absolute(out).ok() == std::path::absolute(input).ok();
        let hidden = !own
            && (amb_presets::linked::get(out).is_some()
                || inside(out)?.is_some_and(|packet| {
                    !DevelopState::inside_or_new(Some(packet))
                        .0
                        .settings()
                        .is_empty()
                }));
        return if hidden { Err(refused()) } else { Ok(()) };
    }
    let failed = |e: std::io::Error| Error::Io(format!("{}: {e}", out.display()));
    let real = out.canonicalize().map_err(failed)?;
    if input.canonicalize().is_ok_and(|i| i == real) {
        return Ok(());
    }
    // As named and, for a link, as what it points at.
    for path in [std::path::absolute(out).map_err(failed)?, real] {
        if is_a_photos_sidecar(&path).map_err(failed)? {
            return Err(refused());
        }
    }
    Ok(())
}

/// Whether a photo in `sidecar`'s folder has it as its sidecar.
fn is_a_photos_sidecar(sidecar: &Path) -> std::io::Result<bool> {
    if amb_engine::virtual_copy_of(sidecar).is_some() {
        return Ok(true);
    }
    let (Some(dir), Some(name)) = (sidecar.parent(), sidecar.file_name()) else {
        return Ok(false);
    };
    // Letter case is left out: on many disks it doesn't count.
    let name = name.to_string_lossy().to_lowercase();
    for entry in std::fs::read_dir(dir)? {
        let photo = entry?.path();
        if crate::folder::is_photo(&photo)
            && amb_engine::sidecar_path(&photo)
                .file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase() == name)
        {
            return Ok(true);
        }
    }
    Ok(false)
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

    #[test]
    fn a_sidecar_read_error_names_the_file_once() {
        let dir = folder("named-once");
        let photo = dir.join("x.nef");
        let sidecar = dir.join("x.xmp");
        std::fs::create_dir(&sidecar).unwrap();
        let e = crate::look::photo_settings(&photo).unwrap_err();
        assert_eq!(e.matches("x.xmp").count(), 1, "{e}");
        // Save: the sidecar becomes unreadable after the load.
        std::fs::remove_dir(&sidecar).unwrap();
        let loaded = load(&photo).unwrap();
        std::fs::create_dir(&sidecar).unwrap();
        let e = loaded.save().unwrap_err().to_string();
        assert_eq!(e.matches("x.xmp").count(), 1, "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_sidecar_that_is_away_is_never_replaced() {
        let dir = folder("away");
        let (photo, sidecar) = (dir.join("x.nef"), dir.join("x.xmp"));
        std::fs::write(&photo, b"raw").unwrap();
        let target = dir.join("drive/x.xmp");
        std::os::unix::fs::symlink(&target, &sidecar).unwrap();
        let commands = Commands {
            text: "exp=+1",
            compact: true,
            ..Commands::default()
        };
        let edit = run(&photo, &commands).unwrap_err().to_string();
        let info = crate::info::update_info(&photo, |i| i.rating = Some(3)).unwrap_err();
        for e in [edit, info] {
            assert!(e.contains("can't be reached"), "{e}");
        }
        assert_eq!(std::fs::read_link(&sidecar).unwrap(), target);
        let _ = std::fs::remove_dir_all(&dir);
    }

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
        with_packet(path, &packet);
    }

    /// A file that holds `packet` among other bytes.
    fn with_packet(path: &Path, packet: &str) {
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
    fn save_refuses_when_the_sidecar_changed_since_load() {
        let dir = folder("changed");
        let photo = dir.join("IMG_0003.dng");
        with_edit_inside(&photo);
        let mut mine = load(&photo).unwrap();
        // Another program writes the sidecar while this one works.
        run(&photo, &EXPOSURE).unwrap();
        mine.state
            .execute_all(&amb_protocol::compact::parse("con=-10").unwrap())
            .unwrap();
        let err = mine.save().unwrap_err().to_string();
        assert!(
            err.contains("IMG_0003.xmp") && err.contains("changed while"),
            "{err}"
        );
        let saved = DevelopState::load(&mine.sidecar).unwrap();
        assert_eq!(number(&saved, "Exposure2012"), Some(0.25));
        assert_eq!(number(&saved, "Contrast2012"), Some(20.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_works_when_nothing_changed_since_load() {
        let dir = folder("unchanged");
        let photo = dir.join("IMG_0004.dng");
        with_edit_inside(&photo);
        // No sidecar at load, then one.
        let mut first = load(&photo).unwrap();
        first
            .state
            .execute_all(&amb_protocol::compact::parse("exp=1").unwrap())
            .unwrap();
        first.save().unwrap();
        // A sidecar at load, then a changed one.
        let mut second = load(&photo).unwrap();
        second
            .state
            .execute_all(&amb_protocol::compact::parse("con=5").unwrap())
            .unwrap();
        second.save().unwrap();
        let saved = DevelopState::load(&second.sidecar).unwrap();
        assert_eq!(number(&saved, "Exposure2012"), Some(1.0));
        assert_eq!(number(&saved, "Contrast2012"), Some(5.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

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

    /// A file with a packet as Lightroom writes one into a JPEG or TIFF:
    /// develop settings, three stars and a keyword. `applied` says whether
    /// the settings are in the pixels already (an export) or still to
    /// render (a photo edited in its library).
    fn with_lightroom_packet(path: &Path, applied: bool) {
        let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   xmp:Rating="3"
   crs:ProcessVersion="15.4"
   crs:Contrast2012="+100"
   crs:PerspectiveUpright="3"
   crs:HasSettings="True"
   crs:AlreadyApplied="APPLIED">
   <dc:subject>
    <rdf:Bag>
     <rdf:li>harbour</rdf:li>
    </rdf:Bag>
   </dc:subject>
   <crs:ToneCurvePV2012>
    <rdf:Seq>
     <rdf:li>0, 0</rdf:li>
     <rdf:li>128, 160</rdf:li>
     <rdf:li>255, 255</rdf:li>
    </rdf:Seq>
   </crs:ToneCurvePV2012>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#
            .replace("APPLIED", if applied { "True" } else { "False" });
        with_packet(path, &packet);
    }

    #[test]
    fn settings_already_in_the_pixels_are_not_the_photos_edit() {
        // A TIFF Lightroom exported: read as its edit, the settings it was
        // made with would be applied a second time.
        let dir = folder("exported");
        let photo = dir.join("harbour.tif");
        with_lightroom_packet(&photo, true);
        let sidecar = dir.join("harbour.tif.xmp");

        // Rendering reads no edit (`amb_ops::render::read_edit` does this),
        // and still the photo's stars and keyword.
        let (state, packet) = DevelopState::inside_or_new(inside(&photo).unwrap());
        assert!(state.settings().is_empty(), "{:?}", state.settings());
        let stars_and_keywords = |xmp: &str| {
            let info = amb_protocol::sidecar::read_info(xmp);
            (info.rating, info.keywords)
        };
        let in_the_file = (Some(3), vec!["harbour".to_string()]);
        assert_eq!(stars_and_keywords(&packet.unwrap()), in_the_file);

        // An edit command starts from an empty edit...
        let loaded = load(&photo).unwrap();
        assert!(loaded.created && !loaded.from_photo());
        assert!(loaded.state.settings().is_empty());
        let report = run(&photo, &EXPOSURE).unwrap();
        assert!(report.created && !report.from_photo, "{}", report.to_text());
        // ...so its sidecar holds the change and none of those settings,
        // and the stars and the keyword that were in the file.
        let saved = DevelopState::load(&sidecar).unwrap();
        assert_eq!(number(&saved, "Exposure2012"), Some(0.25));
        for applied in [
            "Contrast2012",
            "PerspectiveUpright",
            "ToneCurvePV2012",
            "HasSettings",
            "AlreadyApplied",
        ] {
            assert!(!saved.settings().contains_key(applied), "{applied}");
        }
        let text = std::fs::read_to_string(&sidecar).unwrap();
        assert_eq!(stars_and_keywords(&text), in_the_file);

        // The same settings not yet applied (the photo was edited in
        // Lightroom's library, not exported) are its edit.
        let edited = dir.join("quay.tif");
        with_lightroom_packet(&edited, false);
        let loaded = load(&edited).unwrap();
        assert!(loaded.from_photo());
        assert_eq!(number(&loaded.state, "Contrast2012"), Some(100.0));
        assert_eq!(number(&loaded.state, "PerspectiveUpright"), Some(3.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_photo_that_cant_be_read_is_an_error_and_nothing_is_written() {
        let dir = folder("unreadable");
        // Past the largest packet we take: there is an edit, and we can't
        // read it. (A drive that fails takes the same way.)
        let photo = dir.join("IMG_0009.dng");
        with_packet(&photo, "<x:xmpmeta>");
        let f = std::fs::OpenOptions::new().write(true).open(&photo);
        f.unwrap()
            .set_len(amb_presets::limits::MAX_PACKET_BYTES + 100)
            .unwrap();
        let sidecar = dir.join("IMG_0009.xmp");
        assert!(load(&photo).is_err() && load(&sidecar).is_err());
        let e = run(&photo, &EXPOSURE).unwrap_err().to_string();
        assert!(e.contains("IMG_0009.dng"), "{e}");
        assert!(crate::info::update_info(&photo, |i| i.rating = Some(3)).is_err());
        assert!(!sidecar.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_dng_or_a_rendered_image_keeps_its_edit_inside() {
        let dir = folder("kinds");
        // Another raw's packet is left alone, as rendering leaves it.
        let raw = dir.join("IMG_0004.nef");
        with_edit_inside(&raw);
        assert!(inside(&raw).unwrap().is_none());
        let loaded = load(&raw).unwrap();
        assert!(loaded.created && !loaded.from_photo());
        assert!(loaded.state.settings().is_empty());
        // A virtual copy is its own edit, never the photo's.
        let photo = dir.join("IMG_0005.dng");
        with_edit_inside(&photo);
        assert!(inside(&dir.join("IMG_0005.copy-2.xmp")).unwrap().is_none());
        // A file without a packet, and no file at all.
        let plain = dir.join("IMG_0006.dng");
        std::fs::write(&plain, [0u8; 64]).unwrap();
        assert!(inside(&plain).unwrap().is_none());
        assert!(inside(&dir.join("IMG_0007.dng")).unwrap().is_none());
        assert!(!load(&dir.join("IMG_0007.dng")).unwrap().from_photo());
        // A packet that isn't XMP we can read is left alone too.
        let broken = dir.join("IMG_0008.dng");
        std::fs::write(&broken, b"<x:xmpmeta><rdf:RDF <</x:xmpmeta>").unwrap();
        assert!(!load(&broken).unwrap().from_photo());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
