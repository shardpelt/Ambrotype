// SPDX-License-Identifier: GPL-3.0-or-later
//! The app's state, shared by the commands.

use crate::*;
use std::sync::MutexGuard;

#[derive(Default)]
pub(crate) struct AppState {
    pub(crate) session: Arc<Mutex<Option<Session>>>,
    pub(crate) lens: Arc<LensCell>,
    /// The GPU for previews, once set up (`None` inside: there is none).
    pub(crate) gpu: Arc<OnceLock<Option<&'static amb_gpu::Gpu>>>,
    pub(crate) preset_dirs: Arc<Mutex<Vec<PathBuf>>>,
    /// The saved settings (settings.json), behind one lock: read them with [`AppState::prefs`], change them with [`AppState::change_prefs`].
    pub(crate) prefs: Mutex<Config>,
    /// Held while the settings file is written (`save_config`).
    pub(crate) saving: Mutex<()>,
    /// A photo given on the command line, handed to the UI once it asks.
    pub(crate) initial_path: Mutex<Option<String>>,
    /// Where `Config` is saved (the app's config folder), once known.
    pub(crate) config_path: Mutex<Option<PathBuf>>,
    /// Soft proofing (for this run): the space, and the gamut warning.
    pub(crate) proof: Mutex<Option<(amb_color::space::OutputSpace, bool)>>,
    /// Watches the folders on screen for photos added, removed or renamed.
    pub(crate) folder_watch: Mutex<Option<notify::RecommendedWatcher>>,
    /// Watches the open photo's sidecar for changes made outside the editor.
    pub(crate) sidecar_watch: Mutex<Option<notify::RecommendedWatcher>>,
    /// The assistant's key for this run, when the keychain can't keep it.
    pub(crate) assistant_key: Mutex<assistant::HeldKey>,
    /// The menu bar's items by action id, to grey them out and tick them.
    /// The agent control port (agent_control.rs), off unless the setting is on.
    pub(crate) agent: crate::agent_control::AgentControl,
    /// Set once the person chose "Quit anyway" after a failed save, so the second quit request skips the save.
    /// The sharing plan the person was last shown (share_gate.rs).
    pub(crate) share_gate: crate::share_gate::ShareGate,
    /// The PDF the print dialog last saved: the only file `print_open` opens.
    pub(crate) last_pdf: Mutex<Option<PathBuf>>,
    pub(crate) quit_anyway: std::sync::atomic::AtomicBool,
    pub(crate) menu_items: Mutex<std::collections::HashMap<String, crate::commands::menu::Handle>>,
}

/// Takes a lock even when a panic elsewhere poisoned it: the data is still there, and one failed command must not stop every later one.
pub(crate) fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    /// The open photo, if any (see [`locked`]).
    pub(crate) fn session(&self) -> MutexGuard<'_, Option<Session>> {
        locked(&self.session)
    }

    pub(crate) fn set_last_pdf(&self, path: PathBuf) {
        *self.last_pdf.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    }

    /// Whether `path` is the PDF the print dialog last saved.
    pub(crate) fn is_last_pdf(&self, path: &Path) -> bool {
        let last = self.last_pdf.lock().unwrap_or_else(|e| e.into_inner());
        last.as_deref() == Some(path)
    }

    /// Something read from the saved settings.
    pub(crate) fn prefs<T>(&self, read: impl FnOnce(&Config) -> T) -> Res<T> {
        let prefs = locked(&self.prefs);
        Ok(read(&prefs))
    }

    /// Changes the saved settings, then writes them to the settings file.
    /// Inside `change`, only read and change fields: calling anything that
    /// takes the state (`save_config`, `prefs`, `change_prefs`, a command)
    /// would wait for this same lock forever.
    pub(crate) fn change_prefs<T>(&self, change: impl FnOnce(&mut Config) -> T) -> Res<T> {
        let out = {
            let mut prefs = locked(&self.prefs);
            change(&mut prefs)
        };
        save_config(self)?;
        Ok(out)
    }
}

/// The lens database and profiles, loaded in the background at start and
/// loaded again after `amb lens fetch` (Download lens database). A
/// replaced one stays in memory until the app closes, so a render that
/// started with it can finish; that happens once per download.
#[derive(Default)]
pub(crate) struct LensCell(Mutex<Option<&'static LensSources>>);

impl LensCell {
    pub(crate) fn get(&self) -> Option<&'static LensSources> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn set(&self, sources: LensSources) -> Result<(), ()> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::leak(Box::new(sources)));
        Ok(())
    }
}

pub(crate) fn empty_lens() -> &'static LensSources {
    static EMPTY: OnceLock<LensSources> = OnceLock::new();
    EMPTY.get_or_init(LensSources::default)
}

/// Collages read each photo's edits from its sidecar: write the open photo's
/// unsaved edits there first.
pub(crate) fn save_open_edits(slot: &Mutex<Option<Session>>) -> Res<()> {
    let mut guard = locked(slot);
    if let Some(s) = guard.as_mut().filter(|s| s.has_unsaved_edits()) {
        s.save_sidecar()?;
    }
    Ok(())
}

/// Refuse an output path the page named when it is a raw or a sidecar: an
/// export or project must never overwrite an original. (Rendered formats
/// stay allowed: they are what an export writes.)
pub(crate) fn refuse_source_photo(path: &Path) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "xmp" || amb_library::folder::RAW_EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!(
            "{}: that is a photo or its edits, not a place to save to. Choose another name.",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod refuse_tests {
    use super::*;

    #[test]
    fn a_raw_or_sidecar_is_not_an_output() {
        for p in ["/a/IMG_1.NEF", "/a/x.dng", "/a/x.xmp", "/a/x.copy-2.XMP"] {
            assert!(refuse_source_photo(Path::new(p)).is_err(), "{p}");
        }
        for p in ["/a/x.jpg", "/a/x.tif", "/a/x.amc"] {
            assert!(refuse_source_photo(Path::new(p)).is_ok(), "{p}");
        }
    }
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    fn poisoned<T: Send + 'static>(v: T) -> Arc<Mutex<T>> {
        let m = Arc::new(Mutex::new(v));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let _g = m2.lock().unwrap_or_else(|e| e.into_inner());
            panic!("poison it");
        })
        .join();
        assert!(m.is_poisoned());
        m
    }

    #[test]
    fn locked_survives_a_poisoned_lock() {
        let m = poisoned(7);
        assert_eq!(*locked(&m), 7);
    }

    #[test]
    fn the_session_lock_survives_a_poisoned_lock() {
        let state = AppState {
            session: poisoned(None),
            ..AppState::default()
        };
        assert!(state.session().is_none());
    }
}
