// SPDX-License-Identifier: GPL-3.0-or-later
//! The open photo's sidecar: saving its edit and its info, and taking what
//! another program wrote there.

use super::*;

impl Session {
    /// Write the develop settings to the photo's XMP sidecar (keeping the
    /// sidecar's other metadata, like Lightroom's "Save Metadata to File").
    pub fn save_sidecar(&mut self) -> Result<String, String> {
        // The copy read at open is only for a first sidecar (the photo's own
        // packet must reach it); once the file exists its rating and keywords
        // are read from disk, so another writer's change isn't undone.
        let base = if self.sidecar.exists() {
            None
        } else {
            self.base_xmp.as_deref()
        };
        self.state
            .save_merged(&self.sidecar, base)
            .map_err(|e| e.to_string())?;
        self.base_xmp = std::fs::read_to_string(&self.sidecar).ok();
        self.saved = self.state.settings().clone();
        self.saved_snapshots = self.state.snapshots().to_vec();
        Ok(self.sidecar.display().to_string())
    }

    /// Read the sidecar again if something else changed it since we read or
    /// wrote it (another app, or an AI agent over MCP): its develop settings
    /// become one undo step, its rating, keywords and snapshots are taken as
    /// they are (so the next Save keeps their snapshots), plus ours not yet saved. `None` when the file is as we left it.
    pub fn reload_sidecar(&mut self) -> Result<Option<usize>, String> {
        let Ok(text) = std::fs::read_to_string(&self.sidecar) else {
            return Ok(None);
        };
        if self.base_xmp.as_deref() == Some(text.as_str()) {
            return Ok(None);
        }
        let theirs = DevelopState::from_xmp_str(&text).map_err(|e| e.to_string())?;
        let changes = self
            .state
            .adopt(theirs.settings().clone(), "Changed outside Ambrotype");
        // Ours made since the last save stay (still unsaved) unless theirs
        // has one of that name; the rest are theirs as they are.
        let mine: Vec<_> = self
            .state
            .snapshots()
            .iter()
            .filter(|m| !self.saved_snapshots.contains(m))
            .filter(|m| !theirs.snapshots().iter().any(|t| t.name == m.name))
            .cloned()
            .collect();
        self.saved_snapshots = theirs.snapshots().to_vec();
        self.state
            .adopt_snapshots([theirs.snapshots(), &mine].concat());
        self.info = amb_protocol::sidecar::read_info(&text);
        self.base_xmp = Some(text);
        self.saved = self.state.settings().clone();
        // Turned by another writer (`amb tag --rotate`): shown turned too.
        self.follow_orientation();
        Ok(Some(changes.len()))
    }

    /// The develop settings or snapshots differ from what's in the sidecar.
    pub fn has_unsaved_edits(&self) -> bool {
        self.state.settings() != &self.saved || self.state.snapshots() != self.saved_snapshots
    }

    /// Set the rating and keywords and write them to the sidecar at once.
    /// Only those change on disk: the develop settings in the file stay as
    /// they were (unsaved edits are saved with Save, as before).
    pub fn set_info(
        &mut self,
        info: &amb_protocol::sidecar::PhotoInfo,
    ) -> Result<amb_protocol::sidecar::PhotoInfo, String> {
        use amb_protocol::sidecar;
        let read = |path: &Path| {
            amb_presets::files::read_existing(path).map_err(|e| format!("{}: {e}", path.display()))
        };
        let mut on_disk = read(&self.sidecar)?;
        // Another writer's develop change is adopted first, not written over
        // by this save of the rating.
        if self.develop_changed_on_disk(on_disk.as_deref()) {
            self.reload_sidecar()?;
            on_disk = read(&self.sidecar)?;
        }
        // No sidecar yet: it starts from the edit the photo keeps inside its
        // own file (a DNG from Lightroom), which it would hide otherwise.
        let base = match on_disk.filter(|text| !text.trim().is_empty()) {
            Some(text) => Some(text),
            None => amb_library::info::inside_to_keep(&self.path)?,
        };
        let text = sidecar::with_info(base.as_deref(), info).map_err(|e| e.to_string())?;
        sidecar::write_atomic(&self.sidecar, &text).map_err(|e| e.to_string())?;
        self.info = sidecar::read_info(&text);
        self.base_xmp = Some(text);
        self.follow_orientation();
        Ok(self.info.clone())
    }

    /// Whether `disk` (the sidecar's text) holds develop settings or snapshots
    /// other than those this session last read or wrote.
    fn develop_changed_on_disk(&self, disk: Option<&str>) -> bool {
        let Some(disk) = disk else {
            return false;
        };
        if self.base_xmp.as_deref() == Some(disk) {
            return false;
        }
        // No sidecar when we opened the photo: what we last saw is `saved`.
        match DevelopState::from_xmp_str(disk) {
            Ok(d) => d.settings() != &self.saved || d.snapshots() != self.saved_snapshots,
            Err(_) => false,
        }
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
