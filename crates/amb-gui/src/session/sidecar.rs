// SPDX-License-Identifier: GPL-3.0-or-later
//! The open photo's sidecar: saving its edit and its info, and taking what
//! another program wrote there.

use super::*;

impl Session {
    /// The sidecar's text as every reader sees it now: the file's, or
    /// Lightroom's of a catalogue opened in place when that is newer
    /// ([`amb_presets::linked`]). An error when either can't be read and may
    /// hold the photo's edit.
    fn read_sidecar(&self) -> Result<Option<String>, String> {
        amb_presets::linked::read(&self.sidecar).map_err(|e| {
            amb_presets::linked::unknown(&e)
                .unwrap_or_else(|| format!("{}: {e}", self.sidecar.display()))
        })
    }

    /// Write the develop settings to the photo's XMP sidecar (keeping the
    /// sidecar's other metadata, like Lightroom's "Save Metadata to File").
    /// What another program wrote since we read it is taken first, with what
    /// was changed here on top.
    pub fn save_sidecar(&mut self) -> Result<String, String> {
        self.untold = self.take_outside(true)?.or(self.untold);
        // Its rating and keywords as they are now, so another writer's change
        // isn't undone. The copy read at open is only for a first sidecar
        // (the photo's own packet must reach it).
        let now = self.read_sidecar()?;
        self.state
            .save_merged(&self.sidecar, now.as_deref().or(self.base_xmp.as_deref()))
            .map_err(|e| e.to_string())?;
        self.edit_unknown = false;
        self.saved = self.state.settings().clone();
        self.saved_snapshots = self.state.snapshots().to_vec();
        self.base_xmp = self.read_sidecar()?;
        Ok(self.sidecar.display().to_string())
    }

    /// Read the sidecar again if something else changed it since we read or
    /// wrote it (another app, or an AI agent over MCP), or Lightroom changed
    /// the photo in a catalogue opened in place: its develop settings
    /// become one undo step, its rating, keywords and snapshots are taken as
    /// they are (so the next Save keeps their snapshots). What was changed
    /// here and not saved yet stays, but not a setting both changed. `None`
    /// when it is as we left it.
    pub fn reload_sidecar(&mut self) -> Result<Option<usize>, String> {
        let untold = self.untold.take();
        Ok(self.take_outside(false)?.or(untold))
    }

    /// [`reload_sidecar`](Self::reload_sidecar), without telling the page.
    /// `ours_win`: a setting both changed stays as it is here.
    fn take_outside(&mut self, ours_win: bool) -> Result<Option<usize>, String> {
        let Some(text) = self.read_sidecar()? else {
            return Ok(None);
        };
        if self.base_xmp.as_deref() == Some(text.as_str()) {
            return Ok(None);
        }
        let theirs = DevelopState::from_xmp_str(&text).map_err(|e| e.to_string())?;
        let mut settings = theirs.settings().clone();
        // An edit that couldn't be read at open was there all along.
        let ours_win = ours_win || self.edit_unknown;
        let ours = self.state.settings();
        for name in self.saved.keys().chain(ours.keys()) {
            let (mine, before) = (ours.get(name), self.saved.get(name));
            if mine == before || (!ours_win && theirs.settings().get(name) != before) {
                continue;
            }
            match mine {
                Some(v) => drop(settings.insert(name.clone(), v.clone())),
                None => drop(settings.remove(name)),
            }
        }
        self.edit_unknown = false;
        let changes = self.state.adopt(settings, "Changed outside Ambrotype");
        // Theirs, but for those deleted or changed here since the last save;
        // then ours made since (still unsaved), with a number when theirs has
        // another of that name.
        let (ours, before) = (self.state.snapshots(), &self.saved_snapshots);
        let mut all = theirs.snapshots().to_vec();
        all.retain(|t| ours.contains(t) || !before.contains(t));
        for mine in ours.iter().filter(|m| !before.contains(m)) {
            if all.contains(mine) {
                continue;
            }
            let mut mine = mine.clone();
            let name = mine.name.clone();
            let mut n = 2;
            while all.iter().any(|s| s.name == mine.name) {
                mine.name = format!("{name} {n}");
                n += 1;
            }
            all.push(mine);
        }
        self.saved_snapshots = theirs.snapshots().to_vec();
        self.state.adopt_snapshots(all);
        self.info = amb_protocol::sidecar::read_info(&text);
        self.base_xmp = Some(text);
        self.saved = theirs.settings().clone();
        // Turned by another writer (`amb tag --rotate`): shown turned too.
        self.follow_orientation();
        Ok(Some(changes.len()))
    }

    /// The develop settings or snapshots differ from what's in the sidecar.
    pub fn has_unsaved_edits(&self) -> bool {
        self.state.settings() != &self.saved || self.state.snapshots() != self.saved_snapshots
    }

    /// Set the rating and keywords and write them to the sidecar at once:
    /// what `info` changes of [`Session::info`], on top of what is on disk.
    /// Only those change on disk: the develop settings in the file stay as
    /// they were (unsaved edits are saved with Save, as before).
    pub fn set_info(
        &mut self,
        info: &amb_protocol::sidecar::PhotoInfo,
    ) -> Result<amb_protocol::sidecar::PhotoInfo, String> {
        use amb_protocol::sidecar;
        let mut on_disk = self.read_sidecar()?;
        let mut info = info.clone();
        // Another writer's change is taken first, not written over by this
        // one, which was made without knowing it.
        if on_disk.is_some() && on_disk != self.base_xmp {
            let shown = self.info.clone();
            self.untold = self.take_outside(false)?.or(self.untold);
            info = amb_library::info::change_onto(&shown, &info, &self.info);
            on_disk = self.read_sidecar()?;
        }
        // No sidecar yet, and Lightroom doesn't know the photo: it starts
        // from the edit the photo keeps inside its own file (a DNG from
        // Lightroom), which it would hide otherwise.
        let base = match on_disk {
            Some(text) => Some(text),
            None => amb_library::info::inside_to_keep(&self.path)?,
        };
        let text = sidecar::with_info(base.as_deref(), &info).map_err(|e| e.to_string())?;
        sidecar::write_atomic(&self.sidecar, &text).map_err(|e| e.to_string())?;
        self.edit_unknown = false;
        let before = base.as_deref().map(sidecar::read_info).unwrap_or_default();
        self.info = sidecar::read_info(&text);
        amb_library::info::tag_in_finder(&self.path, &before, &self.info);
        self.base_xmp = Some(text);
        self.follow_orientation();
        Ok(self.info.clone())
    }

    /// The sidecar's turn (`info.orientation`), on what is shown and
    /// exported; the pixels don't change.
    fn follow_orientation(&mut self) {
        let Some(o) = self
            .info
            .orientation
            .filter(|&o| o != self.full.metadata.orientation)
        else {
            return;
        };
        Arc::make_mut(&mut self.full).metadata.orientation = o;
        for img in [
            self.preview_src.as_mut().map(|(_, i)| Arc::make_mut(i)),
            self.globals_src.as_mut(),
            self.draft_src.as_mut().map(|(_, i)| i),
        ]
        .into_iter()
        .flatten()
        {
            img.metadata.orientation = o;
        }
        self.forget_regions();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_presets::linked::{Linked, set_source};
    use std::sync::{Mutex, MutexGuard};

    /// What a stand-in for a Lightroom catalogue answers for one photo.
    type Answer = Result<Option<Linked>, String>;

    /// A photo in a folder of its own that a stand-in catalogue is asked
    /// about. Other photos aren't known, so tests may run beside this; two of
    /// these can't, as the source is one for the whole program.
    struct Known {
        photo: PathBuf,
        answer: Arc<Mutex<Answer>>,
        _turn: MutexGuard<'static, ()>,
    }

    impl Known {
        fn new(name: &str, answer: Answer) -> Known {
            static TURN: Mutex<()> = Mutex::new(());
            let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
            let dir =
                std::env::temp_dir().join(format!("amb-gui-linked-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let photo = dir.join("a.dng");
            amb_testkit::dng::write(
                &photo,
                &amb_testkit::patterns::generate("ramp").unwrap(),
                &Default::default(),
            )
            .unwrap();
            let answer = Arc::new(Mutex::new(answer));
            let (sidecar, said) = (sidecar_path(&photo), answer.clone());
            set_source(Some(Arc::new(move |p: &Path| {
                if p == sidecar {
                    said.lock().unwrap().clone()
                } else {
                    Ok(None)
                }
            })));
            Known {
                photo,
                answer,
                _turn: turn,
            }
        }

        fn now(&self, answer: Answer) {
            *self.answer.lock().unwrap() = answer;
        }

        /// The sidecar as it is on disk.
        fn on_disk(&self) -> Option<String> {
            std::fs::read_to_string(sidecar_path(&self.photo)).ok()
        }
    }

    impl Drop for Known {
        fn drop(&mut self) {
            set_source(None);
            let _ = std::fs::remove_dir_all(self.photo.parent().unwrap());
        }
    }

    fn away() -> Answer {
        Err("the catalogue is away".into())
    }

    fn set(name: &str, v: f64) -> Command {
        Command::SetParam {
            name: name.into(),
            value: serde_json::json!(v),
        }
    }

    /// Lightroom's copy: `exposure`, four stars and the keyword "harbour",
    /// changed there `secs` seconds from now.
    fn lightroom(exposure: f64, secs: i64) -> Answer {
        let settings = BTreeMap::from([("Exposure2012".to_string(), Value::Number(exposure))]);
        let info = amb_protocol::sidecar::PhotoInfo {
            rating: Some(4),
            keywords: vec!["harbour".into()],
            ..Default::default()
        };
        let xmp = amb_protocol::sidecar::merge_with_info("", &settings, Some(&info))
            .map_err(|_| "xmp")?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        Ok(Some(Linked {
            xmp,
            modified: now.as_nanos() as i64 + secs * 1_000_000_000,
        }))
    }

    /// Rate the photo as the page does: the info it shows, with the stars.
    fn rate(s: &mut Session, stars: u8) -> Result<(), String> {
        let info = amb_protocol::sidecar::PhotoInfo {
            rating: Some(stars),
            ..s.info.clone()
        };
        s.set_info(&info).map(|_| ())
    }

    /// What the photo has when it is opened again: exposure, rating, keywords.
    fn again(known: &Known) -> (Option<f64>, Option<u8>, Vec<String>) {
        let s = Session::open(&known.photo).unwrap();
        (
            value(&s, "Exposure2012"),
            s.info.rating,
            s.info.keywords.clone(),
        )
    }

    fn value(s: &Session, name: &str) -> Option<f64> {
        s.state.settings().get(name).and_then(Value::as_f64)
    }

    /// Z1-214 (review 28).
    #[test]
    fn a_photo_opens_while_its_catalogue_is_away_and_a_save_waits() {
        let known = Known::new("away-save", away());
        let mut s = Session::open(&known.photo).unwrap();
        s.execute(&[set("Texture", 30.0)], None).unwrap();
        assert_eq!(s.save_sidecar().unwrap_err(), "the catalogue is away");
        assert_eq!(known.on_disk(), None);
        assert!(s.has_unsaved_edits(), "what was typed stays");
        assert_eq!(value(&s, "Texture"), Some(30.0));
        // Not in the catalogue after all.
        known.now(Ok(None));
        s.save_sidecar().unwrap();
        assert!(known.on_disk().unwrap().contains("Texture"));
    }

    /// Z1-212 (review 28).
    #[test]
    fn a_first_rating_keeps_lightrooms_edit() {
        let known = Known::new("rate", lightroom(1.0, -100));
        let mut s = Session::open(&known.photo).unwrap();
        rate(&mut s, 5).unwrap();
        assert!(known.on_disk().unwrap().contains("Exposure2012"));
        assert_eq!(again(&known), (Some(1.0), Some(5), vec!["harbour".into()]));
        assert!(!s.has_unsaved_edits());
        // Ours is the newest now: nothing changed outside.
        assert_eq!(s.reload_sidecar(), Ok(None));
    }

    #[test]
    fn an_older_sidecar_does_not_come_back_over_lightrooms_edit() {
        let known = Known::new("older", Ok(None));
        let mut s = Session::open(&known.photo).unwrap();
        s.execute(&[set("Exposure2012", -2.0)], None).unwrap();
        s.save_sidecar().unwrap();
        known.now(lightroom(1.0, 100));
        let mut s = Session::open(&known.photo).unwrap();
        assert_eq!(value(&s, "Exposure2012"), Some(1.0));
        // Something touches the old sidecar.
        assert_eq!(s.reload_sidecar(), Ok(None));
        assert_eq!(value(&s, "Exposure2012"), Some(1.0));
        rate(&mut s, 5).unwrap();
        assert_eq!(value(&s, "Exposure2012"), Some(1.0));
        let written = DevelopState::from_xmp_str(&known.on_disk().unwrap()).unwrap();
        assert_eq!(
            written.settings().get("Exposure2012"),
            Some(&Value::Number(1.0))
        );
    }

    #[test]
    fn a_change_in_lightroom_meanwhile_is_taken_as_another_writers() {
        let known = Known::new("meanwhile", lightroom(1.0, -100));
        let mut s = Session::open(&known.photo).unwrap();
        s.execute(&[set("Texture", 30.0)], None).unwrap();
        s.save_sidecar().unwrap();
        known.now(lightroom(0.5, 100));
        assert_eq!(s.reload_sidecar(), Ok(Some(2)));
        assert_eq!(value(&s, "Exposure2012"), Some(0.5));
        s.execute(&[Command::Undo], None).unwrap();
        assert_eq!(value(&s, "Texture"), Some(30.0));
        // A rating takes it first, and the page is told at its next reload.
        known.now(lightroom(0.25, 200));
        rate(&mut s, 5).unwrap();
        assert_eq!(value(&s, "Exposure2012"), Some(0.25));
        known.now(Ok(None));
        assert!(s.reload_sidecar().unwrap().is_some());
        assert_eq!(s.reload_sidecar(), Ok(None));
    }

    #[test]
    fn a_rating_waits_while_the_catalogue_is_away_and_then_keeps_its_edit() {
        let known = Known::new("away-rate", away());
        let mut s = Session::open(&known.photo).unwrap();
        s.execute(&[set("Texture", 30.0)], None).unwrap();
        assert_eq!(rate(&mut s, 5).unwrap_err(), "the catalogue is away");
        assert_eq!((known.on_disk(), s.info.rating), (None, None));
        // Its drive is back: the rating goes with Lightroom's edit and
        // keyword, and what was typed is there, still unsaved.
        known.now(lightroom(1.0, -100));
        rate(&mut s, 5).unwrap();
        assert_eq!(again(&known), (Some(1.0), Some(5), vec!["harbour".into()]));
        assert_eq!(value(&s, "Texture"), Some(30.0));
        assert_eq!(value(&s, "Exposure2012"), Some(1.0));
        assert!(s.has_unsaved_edits());
    }

    #[test]
    fn a_save_goes_on_top_of_an_edit_that_could_not_be_read_at_first() {
        let known = Known::new("away-back", away());
        let mut s = Session::open(&known.photo).unwrap();
        s.execute(&[set("Texture", 30.0)], None).unwrap();
        known.now(lightroom(1.0, -100));
        s.save_sidecar().unwrap();
        assert_eq!(value(&s, "Texture"), Some(30.0));
        assert_eq!(again(&known), (Some(1.0), Some(4), vec!["harbour".into()]));
        assert!(!s.has_unsaved_edits());
        assert!(s.reload_sidecar().unwrap().is_some(), "the page is told");
    }

    #[test]
    fn a_sidecar_that_turns_unreadable_is_an_error_for_a_reload() {
        let known = Known::new("bad-bytes", Ok(None));
        let mut s = Session::open(&known.photo).unwrap();
        std::fs::write(&s.sidecar, [b'<', 0xff, 0xfe]).unwrap();
        assert!(s.reload_sidecar().is_err());
        assert!(rate(&mut s, 5).is_err());
    }

    #[test]
    fn a_save_of_a_photo_with_an_edit_inside_waits_too() {
        let known = Known::new("away-inside", away());
        let inside = BTreeMap::from([("Contrast2012".to_string(), Value::Number(20.0))]);
        let packet = amb_protocol::sidecar::merge("", &inside).unwrap();
        amb_testkit::dng::write(
            &known.photo,
            &amb_testkit::patterns::generate("ramp").unwrap(),
            &amb_testkit::dng::DngOptions {
                xmp: Some(&packet),
                ..Default::default()
            },
        )
        .unwrap();
        let mut s = Session::open(&known.photo).unwrap();
        assert_eq!(value(&s, "Contrast2012"), Some(20.0));
        s.execute(&[set("Texture", 30.0)], None).unwrap();
        assert!(s.save_sidecar().is_err());
        assert_eq!(known.on_disk(), None);
    }
}
