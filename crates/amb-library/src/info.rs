// SPDX-License-Identifier: GPL-3.0-or-later
//! A photo's rating, label, flag, keywords and text, read from and written to its sidecar.
//!
//! The sidecar is read where it is: the `.xmp` beside the photo, or a
//! Lightroom catalogue opened in place when it knows the photo
//! (`amb_engine::sidecar_text`). Writing keeps everything else in it.
//!
//! A photo with no sidecar may keep an edit, a rating and keywords inside
//! its own file, as Lightroom writes a DNG's or a JPEG's. Its first sidecar
//! starts from that packet ([`inside_to_keep`]): made from nothing it would
//! hold only the info, and a sidecar always wins, so the photo's own edit
//! would be hidden from then on. So a change starts from
//! [`read_to_change`], not from [`read_info`].

use amb_protocol::sidecar::{self, PhotoInfo};
use serde::Deserialize;
use std::path::Path;

/// A photo's info as its sidecar says (the default when it has none). It is
/// for showing and doesn't open the photo; to change the info, start from
/// [`read_to_change`].
pub fn read_info(photo: &Path) -> PhotoInfo {
    amb_engine::sidecar_text(photo)
        .as_deref()
        .map(sidecar::read_info)
        .unwrap_or_default()
}

/// The XMP packet `photo` keeps inside its own file
/// ([`crate::edit::inside`]: a DNG's, a rendered image's), for its first
/// sidecar to start from, so the edit in it stays. `None` when it has none,
/// or one we can't write back: that one is left alone, as an edit command
/// leaves a packet it can't read. An error when the photo can't be read.
pub fn inside_to_keep(photo: &Path) -> Result<Option<String>, String> {
    let packet = crate::edit::inside(photo).map_err(|e| e.to_string())?;
    Ok(packet
        .filter(|packet| sidecar::with_info(Some(packet.as_str()), &PhotoInfo::default()).is_ok()))
}

/// What a write of the photo's sidecar starts from, so the rest of it
/// stays: the sidecar's text, or without a sidecar the packet inside the
/// photo ([`inside_to_keep`]). `None` when there is neither; an error
/// naming the file when there is a sidecar (or a photo that may hold an
/// edit) we can't read, so it is left as it was, or a Lightroom catalogue
/// opened in place that may have its edit. Splitting a scan into frames
/// (`amb_ops::frames`) starts from it too.
pub fn read_for_write(photo: &Path) -> Result<Option<String>, String> {
    let beside = amb_engine::sidecar_read(photo).map_err(|e| {
        amb_presets::linked::unknown(&e).unwrap_or_else(|| {
            format!(
                "Couldn't read {} ({e}), so it was left as it was.",
                amb_engine::sidecar_path(photo).display()
            )
        })
    })?;
    match beside {
        Some(text) => Ok(Some(text)),
        None => inside_to_keep(photo),
    }
}

/// A photo's info, to change and give to [`write_info`]: the info in what
/// the write starts from. With a sidecar that is [`read_info`]. Without
/// one it is the rating, label and keywords the photo keeps inside its own
/// file: they reach the new sidecar with the edit, so a change is made to
/// them (a keyword is added to those inside, a rating of none clears the
/// one inside) and what comes back from the write shows them.
pub fn read_to_change(photo: &Path) -> Result<PhotoInfo, String> {
    Ok(info_in(read_for_write(photo)?.as_deref()))
}

/// The info in a sidecar's text (the default for none).
fn info_in(text: Option<&str>) -> PhotoInfo {
    text.map(sidecar::read_info).unwrap_or_default()
}

/// Write `info` into the photo's sidecar, keeping everything else in it, and return what was written.
/// `info` is the whole info: start it from [`read_to_change`].
pub fn write_info(photo: &Path, info: &PhotoInfo) -> Result<PhotoInfo, String> {
    // From a Lightroom catalogue opened in place, when it knows the photo.
    let on_disk = read_for_write(photo)?;
    write_over(photo, on_disk.as_deref(), info)
}

/// Change a photo's info and write it to its sidecar: `change` is made to
/// the info of [`read_to_change`]. Returns what was written.
pub fn update_info(photo: &Path, change: impl FnOnce(&mut PhotoInfo)) -> Result<PhotoInfo, String> {
    // Read once: a photo with no sidecar is read whole for its packet.
    let on_disk = read_for_write(photo)?;
    let mut info = info_in(on_disk.as_deref());
    change(&mut info);
    write_over(photo, on_disk.as_deref(), &info)
}

/// [`write_info`] over `on_disk`, what [`read_for_write`] gave.
fn write_over(photo: &Path, on_disk: Option<&str>, info: &PhotoInfo) -> Result<PhotoInfo, String> {
    let text = sidecar::with_info(on_disk, info).map_err(|e| e.to_string())?;
    sidecar::write_atomic(&amb_engine::sidecar_path(photo), &text).map_err(|e| e.to_string())?;
    let written = sidecar::read_info(&text);
    tag_in_finder(photo, &info_in(on_disk), &written);
    Ok(written)
}

/// On a Mac, the photo's file gets its keywords as Finder tags when they
/// changed (`amb_presets::finder_tags`). A virtual copy has no file of its own.
pub fn tag_in_finder(photo: &Path, before: &PhotoInfo, after: &PhotoInfo) {
    if amb_engine::virtual_copy_of(photo).is_none() {
        amb_presets::finder_tags::follow(photo, &before.keywords, &after.keywords);
    }
}

/// `theirs` with what changed from `before` to `after`: a field that
/// differs, and in a list (keywords) only what was added or removed. For a
/// change made to a photo's info before the info it really has was known.
pub fn change_onto(before: &PhotoInfo, after: &PhotoInfo, theirs: &PhotoInfo) -> PhotoInfo {
    use serde_json::Value;
    let fields = |info: &PhotoInfo| serde_json::to_value(info).unwrap_or_default();
    let (before, after, mut out) = (fields(before), fields(after), fields(theirs));
    for (name, new) in after.as_object().into_iter().flatten() {
        let old = &before[name];
        if new == old {
            continue;
        }
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        out[name] = if new.is_array() {
            let (old, new) = (list(old), list(new));
            let mut kept = list(&out[name]);
            kept.retain(|k| !old.contains(k) || new.contains(k));
            kept.extend(new.into_iter().filter(|k| !old.contains(k)));
            kept.into()
        } else {
            new.clone()
        };
    }
    serde_json::from_value(out).unwrap_or_else(|_| theirs.clone())
}

/// A change to many photos' rating, label and keywords. Fields left out
/// stay as they are.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct InfoChange {
    /// 1–5, or 0 to clear.
    #[serde(default)]
    pub rating: Option<u8>,
    /// A colour label, or "" to clear.
    #[serde(default)]
    pub label: Option<String>,
    /// "pick", "reject", or "" to clear.
    #[serde(default)]
    pub flag: Option<String>,
    #[serde(default)]
    pub add_keywords: Vec<String>,
    #[serde(default)]
    pub remove_keywords: Vec<String>,
    /// Keyword paths to add (`Places|Europe|Rotterdam`; `>` works too),
    /// each with all its parts as keywords. A name in `add_keywords` that
    /// has a `|` or `>` in it is a path too.
    #[serde(default)]
    pub add_paths: Vec<String>,
    /// Rename, move or remove a keyword and what is under it.
    #[serde(default)]
    pub keyword_edit: Option<crate::keywords::Edit>,
    /// Title, caption, creator and copyright: the text, or "" to clear.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub creator: Option<String>,
    #[serde(default)]
    pub copyright: Option<String>,
    /// Put in a stack, or out of one (an empty id).
    #[serde(default)]
    pub stack: Option<sidecar::StackRef>,
    /// Set where it was taken ("latitude,longitude"), or "" to clear it.
    #[serde(default)]
    pub gps: Option<String>,
    /// Turn it this many quarter turns clockwise (negative: anticlockwise),
    /// as it is seen.
    #[serde(default)]
    pub rotate: Option<i32>,
    /// Mirror it left to right, as it is seen.
    #[serde(default)]
    pub flip: bool,
}

impl InfoChange {
    /// Whether it turns or mirrors the photo.
    pub fn turns(&self) -> bool {
        self.rotate.is_some_and(|r| r.rem_euclid(4) != 0) || self.flip
    }

    /// `info` ready for [`InfoChange::apply`]: for a turn, with the
    /// camera's orientation filled in when the sidecar doesn't say. A
    /// virtual copy turns with its photo, so it can't turn alone.
    pub fn base(&self, mut info: PhotoInfo, photo: &Path) -> Result<PhotoInfo, String> {
        if self.turns() {
            if amb_engine::virtual_copy_of(photo).is_some() {
                return Err("A virtual copy turns with its photo: turn the photo itself.".into());
            }
            info.orientation
                .get_or_insert_with(|| amb_engine::orientation::camera(photo));
        }
        Ok(info)
    }

    pub fn apply(&self, info: &PhotoInfo) -> PhotoInfo {
        let mut out = info.clone();
        if self.turns() {
            out.orientation = Some(amb_engine::orientation::turned(
                out.orientation.unwrap_or(1),
                self.rotate.unwrap_or(0),
                self.flip,
            ));
        }
        if let Some(r) = self.rating {
            out.rating = (1..=5).contains(&r).then_some(r);
        }
        if let Some(l) = &self.label {
            out.label = Some(l.clone()).filter(|l| !l.trim().is_empty());
        }
        if let Some(f) = &self.flag {
            out.flag = sidecar::Flag::parse(f);
        }
        if let Some(g) = &self.gps {
            out.gps = Some(g.clone());
        }
        for (field, change) in [
            (&mut out.title, &self.title),
            (&mut out.caption, &self.caption),
            (&mut out.creator, &self.creator),
            (&mut out.copyright, &self.copyright),
        ] {
            if let Some(v) = change {
                *field = Some(v.clone());
            }
        }
        if let Some(s) = &self.stack {
            out.stack = Some(s.clone());
        }
        let remove: Vec<String> = self
            .remove_keywords
            .iter()
            .map(|k| k.trim().to_lowercase())
            .collect();
        out.keywords
            .retain(|k| !remove.contains(&k.trim().to_lowercase()));
        if let Some(edit) = &self.keyword_edit {
            if let Some(changed) = crate::keywords::edit_info(&out, edit) {
                out = changed;
            }
        }
        for k in self.add_keywords.iter().chain(&self.add_paths) {
            crate::keywords::add_entry(&mut out, k);
        }
        out.cleaned()
    }
}

/// Write a change to one photo's sidecar (not the open photo: the session
/// owns that one). Returns the new info.
pub fn change_info(photo: &Path, change: &InfoChange) -> Result<PhotoInfo, String> {
    // Read once: a photo with no sidecar is read whole for its packet.
    let on_disk = read_for_write(photo)?;
    let info = change.apply(&change.base(info_in(on_disk.as_deref()), photo)?);
    write_over(photo, on_disk.as_deref(), &info)
}

/// A stack id from the time in milliseconds, never the same twice in one
/// process (two stacks made within a millisecond would otherwise join).
fn new_stack_id() -> String {
    // A lock, not an atomic's fetch_update: that is deprecated on new Rust,
    // and its replacement is newer than the crate's rust-version.
    static LAST: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    *last = now.max(*last + 1);
    format!("s{:x}", *last)
}

/// Put `other` in the stack `original` is in (top of a new one when it is in
/// none, with `other` under it). `original`'s info is the caller's, for a
/// photo a session owns: it gets back the info to save when the stack is new.
pub fn stack_with(original: &PhotoInfo, other: &Path) -> Result<Option<PhotoInfo>, String> {
    let (id, joined) = match &original.stack {
        Some(s) if !s.id.is_empty() => (s.id.clone(), None),
        _ => {
            let id = new_stack_id();
            let top = sidecar::StackRef {
                id: id.clone(),
                top: true,
            };
            let info = PhotoInfo {
                stack: Some(top),
                ..original.clone()
            };
            (id, Some(info))
        }
    };
    update_info(other, |info| {
        info.stack = Some(sidecar::StackRef { id, top: false });
    })?;
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_presets::Value;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    /// A folder for one test, empty.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("amb-info-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The XMP packet Lightroom keeps inside a photo it edited: Level
    /// Upright and some contrast, four stars, a red label, two keywords.
    fn lightroom_packet() -> String {
        let settings = BTreeMap::from([
            ("PerspectiveUpright".to_string(), Value::Number(3.0)),
            ("Contrast2012".to_string(), Value::Number(20.0)),
        ]);
        let info = PhotoInfo {
            rating: Some(4),
            label: Some("Red".into()),
            keywords: vec!["holiday".into(), "beach".into()],
            ..Default::default()
        };
        sidecar::merge_with_info("", &settings, Some(&info)).unwrap()
    }

    /// A file that holds [`lightroom_packet`] among other bytes, as a DNG or
    /// a JPEG edited in Lightroom does. Nothing here decodes it.
    fn with_edit_inside(path: &Path) {
        let mut bytes = vec![0xffu8, 0xd8, 0x00];
        bytes.extend_from_slice(lightroom_packet().as_bytes());
        bytes.extend_from_slice(&[0x00, 0xff]);
        std::fs::write(path, bytes).unwrap();
    }

    /// The develop setting `name` in the sidecar `file`.
    fn setting(file: &Path, name: &str) -> Option<f64> {
        let text = std::fs::read_to_string(file).unwrap();
        let settings = amb_presets::xmp::parse_crs(&text).unwrap();
        settings.get(name).and_then(Value::as_f64)
    }

    fn add(keyword: &str) -> InfoChange {
        InfoChange {
            add_keywords: vec![keyword.into()],
            ..InfoChange::default()
        }
    }

    #[test]
    fn a_change_goes_onto_info_it_was_not_made_from() {
        let info = |rating, keywords: &[&str]| PhotoInfo {
            rating,
            keywords: keywords.iter().map(|k| k.to_string()).collect(),
            ..PhotoInfo::default()
        };
        let theirs = PhotoInfo {
            label: Some("Red".into()),
            title: Some("Harbour".into()),
            ..info(Some(4), &["sea", "old"])
        };
        let shown = info(None, &["old"]);
        let change = |after| change_onto(&shown, &after, &theirs);
        // A rating: only that. A keyword more, one less: only those.
        let rated = change(info(Some(2), &["old"]));
        assert_eq!(
            rated,
            PhotoInfo {
                rating: Some(2),
                ..theirs.clone()
            }
        );
        let tagged = change(info(None, &["new"]));
        assert_eq!(tagged.rating, Some(4));
        assert_eq!(tagged.keywords, ["sea", "new"]);
    }

    #[test]
    fn a_first_change_of_a_dng_keeps_the_edit_and_the_info_inside_it() {
        let dir = folder("inside");
        // A real DNG, its packet where a DNG names it (TIFF tag 700).
        let photo = dir.join("IMG_0001.dng");
        let packet = lightroom_packet();
        amb_testkit::dng::write(
            &photo,
            &amb_testkit::patterns::generate("ramp").unwrap(),
            &amb_testkit::dng::DngOptions {
                xmp: Some(&packet),
                ..Default::default()
            },
        )
        .unwrap();
        let sidecar = dir.join("IMG_0001.xmp");
        // Shown, it is as before: the sidecar only, and there is none.
        assert_eq!(read_info(&photo), PhotoInfo::default());

        let written = change_info(&photo, &add("sunset")).unwrap();
        // The new sidecar holds the photo's own edit, so it doesn't hide it,
        assert_eq!(setting(&sidecar, "PerspectiveUpright"), Some(3.0));
        assert_eq!(setting(&sidecar, "Contrast2012"), Some(20.0));
        // and its own info with the change made to it. What was written
        // comes back, so nothing is dropped or added unseen.
        assert_eq!(written.rating, Some(4));
        assert_eq!(written.label.as_deref(), Some("Red"));
        assert_eq!(written.keywords, ["holiday", "beach", "sunset"]);
        assert_eq!(read_info(&photo), written);

        // From then on the sidecar is the photo's info and its edit.
        let clear = InfoChange {
            rating: Some(0),
            ..InfoChange::default()
        };
        assert_eq!(change_info(&photo, &clear).unwrap().rating, None);
        assert_eq!(read_info(&photo).keywords.len(), 3);
        assert_eq!(setting(&sidecar, "PerspectiveUpright"), Some(3.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_first_change_is_made_to_the_info_inside() {
        let dir = folder("inside-change");
        // Clearing the rating and removing a keyword act on those inside.
        let a = dir.join("a.dng");
        with_edit_inside(&a);
        let clear = InfoChange {
            rating: Some(0),
            remove_keywords: vec!["Holiday".into()],
            ..InfoChange::default()
        };
        let written = change_info(&a, &clear).unwrap();
        assert_eq!(written.rating, None);
        assert_eq!(written.keywords, ["beach"]);
        assert_eq!(setting(&dir.join("a.xmp"), "Contrast2012"), Some(20.0));

        // The whole info, read to change and written back: a JPEG's too.
        let b = dir.join("b.jpg");
        with_edit_inside(&b);
        let mut info = read_to_change(&b).unwrap();
        assert_eq!(info.rating, Some(4));
        info.rating = Some(1);
        let written = write_info(&b, &info).unwrap();
        assert_eq!(written.rating, Some(1));
        assert_eq!(written.keywords, ["holiday", "beach"]);
        assert_eq!(
            setting(&dir.join("b.jpg.xmp"), "PerspectiveUpright"),
            Some(3.0)
        );

        // A change by a function, and a photo put under another in a stack.
        let c = dir.join("c.dng");
        with_edit_inside(&c);
        let written = update_info(&c, |info| info.label = None).unwrap();
        assert_eq!((written.rating, written.label), (Some(4), None));
        let d = dir.join("d.dng");
        with_edit_inside(&d);
        stack_with(&PhotoInfo::default(), &d).unwrap();
        assert!(read_info(&d).stack.is_some());
        for sidecar in ["c.xmp", "d.xmp"] {
            assert_eq!(setting(&dir.join(sidecar), "Contrast2012"), Some(20.0));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_that_exists_is_changed_as_before() {
        let dir = folder("sidecar-wins");
        let photo = dir.join("IMG_0002.dng");
        with_edit_inside(&photo);
        // Its own sidecar: another contrast, two stars, no Upright.
        let sidecar = dir.join("IMG_0002.xmp");
        let ours = BTreeMap::from([("Contrast2012".to_string(), Value::Number(-10.0))]);
        let two_stars = PhotoInfo {
            rating: Some(2),
            ..Default::default()
        };
        let text = sidecar::merge_with_info("", &ours, Some(&two_stars)).unwrap();
        std::fs::write(&sidecar, text).unwrap();

        assert_eq!(read_to_change(&photo).unwrap(), read_info(&photo));
        let written = change_info(&photo, &add("sunset")).unwrap();
        assert_eq!((written.rating, written.label), (Some(2), None));
        assert_eq!(written.keywords, ["sunset"]);
        assert_eq!(setting(&sidecar, "Contrast2012"), Some(-10.0));
        assert_eq!(setting(&sidecar, "PerspectiveUpright"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_packet_rendering_reads_starts_a_sidecar() {
        let dir = folder("kinds");
        // Another raw's packet is left alone, as rendering leaves it.
        let raw = dir.join("IMG_0003.nef");
        with_edit_inside(&raw);
        let written = change_info(&raw, &add("sunset")).unwrap();
        assert_eq!((written.rating, written.keywords.len()), (None, 1));
        assert_eq!(setting(&dir.join("IMG_0003.xmp"), "Contrast2012"), None);
        // One that isn't XMP we can read is left alone too: the change is
        // still written.
        let broken = dir.join("IMG_0004.dng");
        std::fs::write(&broken, b"<x:xmpmeta><rdf:RDF <</x:xmpmeta>").unwrap();
        assert!(inside_to_keep(&broken).unwrap().is_none());
        assert_eq!(
            change_info(&broken, &add("sunset")).unwrap().keywords,
            ["sunset"]
        );
        // A photo with none, and a virtual copy (its own edit, never the
        // photo's).
        let plain = dir.join("IMG_0005.dng");
        std::fs::write(&plain, [0u8; 64]).unwrap();
        assert!(inside_to_keep(&plain).unwrap().is_none());
        let photo = dir.join("IMG_0006.dng");
        with_edit_inside(&photo);
        assert!(
            inside_to_keep(&dir.join("IMG_0006.copy-2.xmp"))
                .unwrap()
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stack_ids_are_never_the_same_twice() {
        let ids: std::collections::HashSet<String> = (0..50).map(|_| new_stack_id()).collect();
        assert_eq!(ids.len(), 50);
    }

    #[test]
    fn an_unreadable_sidecar_is_never_written_over() {
        let dir = std::env::temp_dir().join(format!("amb-badside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("a.dng");
        let side = dir.join("a.xmp");
        std::fs::write(&side, [b'<', 0xFF, 0xFE]).unwrap();
        let info = PhotoInfo {
            rating: Some(3),
            ..Default::default()
        };
        let e = write_info(&photo, &info).unwrap_err();
        assert!(e.contains("a.xmp") && e.contains("left as it was"), "{e}");
        let change = InfoChange {
            add_keywords: vec!["x".into()],
            ..Default::default()
        };
        assert!(change_info(&photo, &change).is_err());
        assert_eq!(std::fs::read(&side).unwrap(), [b'<', 0xFF, 0xFE]);
    }

    #[test]
    fn a_photo_is_stacked_with_another_and_joins_an_existing_stack() {
        let dir = std::env::temp_dir().join(format!("amb-stack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("a.dng"), dir.join("b.dng"), dir.join("c.dng"));
        let ramp = amb_testkit::patterns::generate("ramp").unwrap();
        for p in [&a, &b, &c] {
            amb_testkit::dng::write(p, &ramp, &Default::default()).unwrap();
        }
        let new = stack_with(&read_info(&a), &b)
            .unwrap()
            .expect("a new stack");
        let top = new.stack.clone().unwrap();
        assert!(top.top && !top.id.is_empty());
        let under = read_info(&b).stack.unwrap();
        assert_eq!((under.id.as_str(), under.top), (top.id.as_str(), false));
        // The original is in the stack now: the next photo joins it.
        assert!(stack_with(&new, &c).unwrap().is_none());
        assert_eq!(read_info(&c).stack.unwrap().id, top.id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_is_written_and_read_back() {
        let dir = std::env::temp_dir().join(format!("amb-info-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("photo.dng");
        amb_testkit::dng::write(
            &photo,
            &amb_testkit::patterns::generate("ramp").unwrap(),
            &Default::default(),
        )
        .unwrap();
        let add = InfoChange {
            rating: Some(4),
            add_keywords: vec!["beach".into()],
            ..InfoChange::default()
        };
        change_info(&photo, &add).unwrap();
        let back = read_info(&photo);
        assert_eq!(back.rating, Some(4));
        assert_eq!(back.keywords, vec!["beach".to_string()]);
        let remove = InfoChange {
            remove_keywords: vec!["Beach".into()],
            ..InfoChange::default()
        };
        change_info(&photo, &remove).unwrap();
        assert!(read_info(&photo).keywords.is_empty());
        assert_eq!(read_info(&photo).rating, Some(4));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
