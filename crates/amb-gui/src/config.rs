// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings kept between runs, and how they are read and saved.

use crate::*;

/// What the person is told when the settings file couldn't be read.
pub(crate) const BAD_SETTINGS_NOTICE: &str = "Your settings file couldn't be read, so Ambrotype started with its default settings. The old file is kept as settings.json.bad.";

/// Besides the first bad settings file, how many of the newest are kept.
const NEWEST_BAD: usize = 3;

/// Where a settings file that can't be read goes (`.bad`, then `.bad-2`, …),
/// and the older copies to delete once it is there.
fn bad_copy(path: &Path) -> (PathBuf, Vec<PathBuf>) {
    let named = |end: String| {
        let mut p = path.as_os_str().to_owned();
        p.push(end);
        PathBuf::from(p)
    };
    let first = named(".bad".into());
    let prefix = format!(
        "{}.bad-",
        path.file_name().unwrap_or_default().to_string_lossy()
    );
    let mut numbers: Vec<u64> = path
        .parent()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_prefix(&prefix)?.parse().ok())
        .collect();
    numbers.sort_unstable_by(|a, b| b.cmp(a));
    if numbers.is_empty() && !first.exists() {
        return (first, Vec::new());
    }
    let next = numbers.first().map_or(2, |n| n.saturating_add(1));
    let older = numbers
        .into_iter()
        .skip(NEWEST_BAD - 1)
        .map(|n| named(format!(".bad-{n}")))
        .collect();
    (named(format!(".bad-{next}")), older)
}

/// How many of the bad shortcuts the notice names.
const NAMED_SHORTCUTS: usize = 10;

/// The saved settings at `path`, or the defaults. No file means defaults;
/// a file that can't be read or parsed is moved to `<name>.bad` (so the next
/// save can't overwrite it), and the notice to show comes back with defaults.
/// A file that can't be moved either is never written over in this run.
pub(crate) fn read_config(path: &Path) -> (Config, Option<String>) {
    read_config_moving(path, |from, to| std::fs::rename(from, to))
}

/// [`read_config`] with the move to `.bad` given, so a test can fail it.
fn read_config_moving(
    path: &Path,
    rename: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> (Config, Option<String>) {
    let parsed = amb_presets::files::read_existing(path)
        .map_err(|e| e.to_string())
        .and_then(|t| {
            t.map(|t| serde_json::from_str::<Config>(&t).map_err(|e| e.to_string()))
                .transpose()
        });
    match parsed {
        Ok(config) => {
            let config = config.unwrap_or_default();
            let (_, bad) = keys::keep_good(&config.keybindings);
            let notice = (!bad.is_empty()).then(|| {
                let names = bad[..bad.len().min(NAMED_SHORTCUTS)].join(", ");
                format!(
                    "Some keyboard shortcuts in your settings file aren't allowed and were left out: {names}. The others are kept."
                )
            });
            (config, notice)
        }
        Err(_) => {
            let (bad, older) = bad_copy(path);
            match rename(path, &bad) {
                Ok(()) => {
                    for old in older {
                        let _ = std::fs::remove_file(old);
                    }
                    let name = bad.file_name().unwrap_or_default().to_string_lossy();
                    let notice = BAD_SETTINGS_NOTICE.replace("settings.json.bad", &name);
                    (Config::default(), Some(notice))
                }
                Err(e) => (
                    Config {
                        keep_file: true,
                        ..Config::default()
                    },
                    Some(format!(
                        "Your settings file couldn't be read, so Ambrotype started with its default settings. It couldn't be moved aside either ({e}), so it is left as it is and settings changed now aren't saved: {}",
                        path.display()
                    )),
                ),
            }
        }
    }
}

/// Puts the saved settings into the app's state, and gives back the
/// custom interface's folder, which `main` opens.
pub(crate) fn apply_config(state: &AppState, mut config: Config) -> Option<PathBuf> {
    {
        let mut dirs = locked(&state.preset_dirs);
        for d in &config.preset_dirs {
            // Kept even while its drive is away: only the scan skips it.
            if !dirs.contains(d) {
                dirs.push(d.clone());
            }
        }
    }
    config.keybindings = keys::keep_good(&config.keybindings).0;
    // A folder that is away stays in the settings, for when it is back.
    let interface = config.interface.clone();
    let interface = interface.filter(|d| interface::is_interface(d));
    *state.prefs.lock().expect("fresh mutex") = config;
    interface
}

/// The import dialog's last destination and choices.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ImportChoice {
    pub(crate) dest: String,
    pub(crate) options: amb_library::import::ImportOptions,
}

/// Settings kept between runs.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Config {
    /// The file at the settings path couldn't be read or moved aside: it is
    /// not written over in this run.
    #[serde(skip)]
    pub(crate) keep_file: bool,
    #[serde(default)]
    pub(crate) preset_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub(crate) size_presets: Vec<SizePreset>,
    /// The active layout and theme (look ids).
    #[serde(default)]
    pub(crate) layout: Option<String>,
    #[serde(default)]
    pub(crate) theme: Option<String>,
    /// Keyboard shortcuts the user changed (action id -> keys).
    #[serde(default)]
    pub(crate) keybindings: keys::Bindings,
    /// Another hub than the default (an index.json address).
    #[serde(default)]
    pub(crate) hub_url: Option<String>,
    /// The user's border presets (the built-ins are added when listing).
    #[serde(default)]
    pub(crate) border_presets: Vec<borders::BorderPreset>,
    /// Keywords used lately, newest first (for suggestions).
    #[serde(default)]
    pub(crate) recent_keywords: Vec<String>,
    /// The user's collage templates (the built-ins are added when listing).
    #[serde(default)]
    pub(crate) collage_templates: Vec<collages::TemplateEntry>,
    /// Plugins whose permissions the user allowed: id -> the fingerprint allowed.
    #[serde(default)]
    pub(crate) plugin_approvals: plugins::Approvals,
    /// Plugin recipes the user saved (plugin id -> recipes).
    #[serde(default)]
    pub(crate) plugin_recipes: PluginRecipes,
    /// The import dialog's last destination and choices.
    #[serde(default)]
    pub(crate) import: Option<ImportChoice>,
    /// The assistant's provider and model (its key is in the keychain).
    #[serde(default)]
    pub(crate) assistant: assistant::Provider,
    #[serde(default)]
    pub(crate) export_presets: Vec<ExportPreset>,
    #[serde(default)]
    pub(crate) preset_favourites: Vec<String>,
    /// Presets the user hid (paths); nothing is deleted.
    #[serde(default)]
    pub(crate) preset_hidden: Vec<String>,
    /// Preset groups the user hid (the names the Presets tab groups by).
    #[serde(default)]
    pub(crate) preset_hidden_groups: Vec<String>,
    /// The user's own mask effects (the built-ins are added when listing).
    #[serde(default)]
    pub(crate) mask_effects: Vec<MaskEffect>,
    /// Edit in another app: which app and what file.
    #[serde(default)]
    pub(crate) edit_in: EditIn,
    #[serde(default)]
    pub(crate) metadata_templates: Vec<commands::files::MetadataTemplate>,
    /// Which monitor profile the preview is shown in.
    #[serde(default)]
    pub(crate) monitor: monitor::Choice,
    /// Let AI agents drive the editor's actions over a local port (off by default).
    #[serde(default)]
    pub(crate) agent_control: bool,
    /// A custom interface folder shown instead of the built-in one.
    #[serde(default)]
    pub(crate) interface: Option<PathBuf>,
    /// Indexing and thumbnails made in the background (background.rs).
    #[serde(default)]
    pub(crate) background: Background,
}

/// What the editor does by itself while it runs; both on until turned off.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Background {
    /// Keep the library's folders indexed.
    #[serde(default = "yes")]
    pub(crate) auto_index: bool,
    /// Make the grid's thumbnails ahead of time.
    #[serde(default = "yes")]
    pub(crate) prefetch_thumbnails: bool,
}

impl Default for Background {
    fn default() -> Background {
        Background {
            auto_index: true,
            prefetch_thumbnails: true,
        }
    }
}

/// Lightroom's "Edit in": the photo, as edited, goes to another app (an
/// image editor) as a TIFF next to it, `IMG_0001-Edit.tif`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EditIn {
    /// The app (a program, or a `.app` on macOS); none: the system's
    /// default for TIFFs.
    #[serde(default)]
    pub(crate) app: Option<String>,
    #[serde(default = "prophoto")]
    pub(crate) color_space: String,
    #[serde(default = "sixteen")]
    pub(crate) bits: u32,
    /// Put the TIFF in a stack with its photo.
    #[serde(default = "yes")]
    pub(crate) stack: bool,
}

fn yes() -> bool {
    true
}

fn prophoto() -> String {
    "prophoto".into()
}

fn sixteen() -> u32 {
    16
}

impl Default for EditIn {
    fn default() -> EditIn {
        EditIn {
            app: None,
            color_space: prophoto(),
            bits: sixteen(),
            stack: true,
        }
    }
}

/// A mask's sliders saved by name (the Masks panel's Effect menu), in the
/// panel's units: Exposure in stops, the rest -100..100.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MaskEffect {
    pub(crate) name: String,
    pub(crate) values: BTreeMap<String, f64>,
}

pub(crate) const BUILTIN_MASK_EFFECTS: &str = include_str!("../data/mask-effects.json");

pub(crate) fn save_config(state: &AppState) -> Res<()> {
    // One save at a time, so the file is written in the order of the changes:
    // without it an older text could be written last. The one place two of
    // the state's locks are held: this one is taken first, only here, so no
    // holder of another can be waiting for it.
    let _order = locked(&state.saving);
    let path = state
        .config_path
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(path) = path else {
        return Ok(());
    };
    if state.prefs(|p| p.keep_file)? {
        return Err(format!(
            "{}: not saved. This file couldn't be read when Ambrotype started, so it is left as it is.",
            path.display()
        )
        .into());
    }
    let dirs = state
        .preset_dirs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    // Lightroom's own folders are found automatically; store only added ones.
    let defaults = preset_files::default_preset_dirs();
    let dirs: Vec<PathBuf> = dirs.into_iter().filter(|d| !defaults.contains(d)).collect();
    let text = {
        let mut prefs = state.prefs.lock().unwrap_or_else(|e| e.into_inner());
        prefs.preset_dirs = dirs;
        serde_json::to_string_pretty(&*prefs)?
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    amb_presets::files::write_atomic(&path, text.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A settings file from before presets could be hidden still loads.
    #[test]
    fn an_old_settings_file_has_nothing_hidden() {
        let c: Config = serde_json::from_str(r#"{"preset_favourites":["a.xmp"]}"#).unwrap();
        assert_eq!(c.preset_favourites, ["a.xmp"]);
        assert!(c.preset_hidden.is_empty() && c.preset_hidden_groups.is_empty());
    }

    /// Settings from before the background work load with it on.
    #[test]
    fn an_old_settings_file_has_the_background_work_on() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert!(c.background.auto_index && c.background.prefetch_thumbnails);
        let c: Config = serde_json::from_str(r#"{"background":{"auto_index":false}}"#).unwrap();
        assert!(!c.background.auto_index && c.background.prefetch_thumbnails);
    }

    /// Edit in settings from before stacking load with it on.
    #[test]
    fn an_old_edit_in_stacks_with_the_original() {
        let e: EditIn = serde_json::from_str(r#"{"bits":8}"#).unwrap();
        assert!(e.stack && e.bits == 8);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("amb-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A cut-off settings file is kept as `.bad`, not written over.
    #[test]
    fn a_cut_off_settings_file_is_kept_and_defaults_start() {
        let d = temp("bad");
        let f = d.join("settings.json");
        std::fs::write(&f, br#"{"layout":"user:mi"#).unwrap();
        let (c, notice) = read_config(&f);
        assert!(c.layout.is_none());
        assert_eq!(notice.as_deref(), Some(BAD_SETTINGS_NOTICE));
        assert!(!f.exists());
        assert_eq!(
            std::fs::read(d.join("settings.json.bad")).unwrap(),
            br#"{"layout":"user:mi"#
        );
        // No file at all is just defaults, no notice.
        assert!(read_config(&f).1.is_none());
    }

    /// The state with `config` applied, saving to `dir`'s settings file.
    fn applied(dir: &Path, config: Config) -> AppState {
        let state = AppState::default();
        *locked(&state.config_path) = Some(dir.join("settings.json"));
        apply_config(&state, config);
        state
    }

    #[test]
    fn saving_keeps_an_interface_that_is_away_now() {
        let d = temp("interface");
        let away = d.join("unplugged");
        let config = Config {
            interface: Some(away.clone()),
            ..Config::default()
        };
        let state = AppState::default();
        *locked(&state.config_path) = Some(d.join("settings.json"));
        assert_eq!(apply_config(&state, config), None, "the built-in one now");
        save_config(&state).unwrap_or_else(|e| panic!("{}", e.text()));
        let (back, _) = read_config(&d.join("settings.json"));
        assert_eq!(back.interface, Some(away));
    }

    #[test]
    fn one_bad_shortcut_drops_only_itself_and_is_named() {
        let d = temp("shortcut");
        let f = d.join("settings.json");
        std::fs::write(&f, r#"{"keybindings":{"crop":["C"],"Bad Name":["A"]}}"#).unwrap();
        let (config, notice) = read_config(&f);
        assert!(notice.expect("a notice").contains("Bad Name"));
        let state = applied(&d, config);
        save_config(&state).unwrap_or_else(|e| panic!("{}", e.text()));
        let (back, notice) = read_config(&f);
        assert!(notice.is_none());
        assert_eq!(back.keybindings.keys().collect::<Vec<_>>(), ["crop"]);
    }

    #[test]
    fn a_bad_file_that_cant_be_moved_aside_is_not_written_over() {
        let d = temp("stuck");
        let f = d.join("settings.json");
        std::fs::write(&f, b"{cut").unwrap();
        let (config, notice) =
            read_config_moving(&f, |_, _| Err(std::io::ErrorKind::PermissionDenied.into()));
        assert!(
            notice
                .expect("a notice")
                .contains("couldn't be moved aside")
        );
        let state = applied(&d, config);
        let e = save_config(&state).expect_err("not saved");
        assert!(e.text().contains(&f.display().to_string()), "{}", e.text());
        assert_eq!(std::fs::read(&f).unwrap(), b"{cut");
    }

    #[test]
    fn later_bad_files_keep_the_first_and_the_newest() {
        let d = temp("bads");
        let f = d.join("settings.json");
        for i in 1..=6 {
            std::fs::write(&f, format!("bad {i}")).unwrap();
            let notice = read_config(&f).1.expect("a notice");
            let name = if i == 1 {
                "settings.json.bad.".into()
            } else {
                format!("settings.json.bad-{i}.")
            };
            assert!(notice.ends_with(&name), "{notice}");
        }
        let mut kept: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect();
        kept.sort();
        assert_eq!(kept, ["bad 1", "bad 4", "bad 5", "bad 6"]);
    }

    /// Of two changes at once, the older text is never written last.
    #[test]
    fn two_changes_at_once_are_both_in_the_file() {
        let d = temp("both");
        let state = applied(&d, Config::default());
        let add = |word: String| {
            state
                .change_prefs(|p| p.recent_keywords.push(word))
                .unwrap_or_else(|e| panic!("{}", e.text()));
        };
        for round in 0..200 {
            std::thread::scope(|s| {
                s.spawn(|| add(format!("a{round}")));
                s.spawn(|| add(format!("b{round}")));
            });
            let (back, _) = read_config(&d.join("settings.json"));
            assert_eq!(back.recent_keywords.len(), 2 * (round + 1), "round {round}");
        }
    }

    /// A preset folder on a drive that isn't plugged in stays in the settings.
    #[test]
    fn saving_keeps_a_preset_folder_that_is_missing_now() {
        let d = temp("away");
        let away = d.join("unplugged");
        let state = AppState::default();
        *state.config_path.lock().unwrap() = Some(d.join("settings.json"));
        let config = Config {
            preset_dirs: vec![away.clone()],
            ..Config::default()
        };
        apply_config(&state, config);
        save_config(&state).unwrap_or_else(|e| panic!("{}", e.text()));
        let (back, notice) = read_config(&d.join("settings.json"));
        assert!(notice.is_none());
        assert_eq!(back.preset_dirs, [away]);
    }
}
