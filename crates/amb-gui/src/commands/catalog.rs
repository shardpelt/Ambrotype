// SPDX-License-Identifier: GPL-3.0-or-later
//! Collections, smart collections, the catalogue, import and moving from Lightroom.

use crate::*;

/// Where collections are kept: the app's config folder.
pub(crate) fn collections_dir(app: &tauri::AppHandle) -> Res<PathBuf> {
    app.path()
        .app_config_dir()
        .map(|d| d.join("collections"))
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) fn collections_list(
    app: tauri::AppHandle,
) -> Res<Vec<amb_library::collections::Summary>> {
    Ok(amb_library::collections::list(&collections_dir(&app)?))
}

#[derive(Serialize)]
pub(crate) struct CollectionView {
    pub(crate) name: String,
    pub(crate) photos: Vec<library::LibraryPhoto>,
    /// Photos moved or deleted since they were added.
    pub(crate) missing: Vec<String>,
}

/// A collection's photos for the library.
#[tauri::command]
pub(crate) async fn collection_photos(app: tauri::AppHandle, name: String) -> Res<CollectionView> {
    let dir = collections_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (_, c) = amb_library::collections::find(&dir, &name)?
            .ok_or_else(|| format!("no collection {name:?}"))?;
        let (photos, missing) = library::list_paths(&c.photos);
        Ok(CollectionView {
            name: c.name,
            photos,
            missing,
        })
    })
    .await?
}

pub(crate) fn summary(
    c: amb_library::collections::Collection,
) -> amb_library::collections::Summary {
    c.into()
}

/// Put a collection in a collection set ("" for none).
#[tauri::command]
pub(crate) fn collection_set(
    app: tauri::AppHandle,
    name: String,
    set: String,
) -> Res<amb_library::collections::Summary> {
    amb_library::collections::move_to_set(&collections_dir(&app)?, &name, &set)
        .map(summary)
        .map_err(Into::into)
}

/// Add photos to a collection (made if it doesn't exist).
#[tauri::command]
pub(crate) fn collection_add(
    app: tauri::AppHandle,
    name: String,
    paths: Vec<String>,
) -> Res<amb_library::collections::Summary> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    amb_library::collections::add(&collections_dir(&app)?, &name, &paths)
        .map(summary)
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) fn collection_remove(
    app: tauri::AppHandle,
    name: String,
    paths: Vec<String>,
) -> Res<amb_library::collections::Summary> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    amb_library::collections::remove(&collections_dir(&app)?, &name, &paths)
        .map(summary)
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) fn collection_rename(
    app: tauri::AppHandle,
    from: String,
    to: String,
) -> Res<amb_library::collections::Summary> {
    amb_library::collections::rename(&collections_dir(&app)?, &from, &to)
        .map(summary)
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) fn collection_delete(app: tauri::AppHandle, name: String) -> Res<()> {
    amb_library::collections::delete(&collections_dir(&app)?, &name).map_err(Into::into)
}

#[tauri::command]
pub(crate) fn smart_list(app: tauri::AppHandle) -> Res<Vec<amb_library::smart::SmartCollection>> {
    Ok(amb_library::smart::all(&collections_dir(&app)?))
}

/// Save a smart collection (replacing `previous`, when renamed).
#[tauri::command]
pub(crate) fn smart_save(
    app: tauri::AppHandle,
    collection: amb_library::smart::SmartCollection,
    previous: Option<String>,
) -> Res<()> {
    let mut c = collection;
    c.format = amb_library::smart::FORMAT.into();
    c.name = c.name.trim().to_string();
    amb_library::smart::save(&collections_dir(&app)?, &c, previous.as_deref()).map_err(Into::into)
}

#[tauri::command]
pub(crate) fn smart_delete(app: tauri::AppHandle, name: String) -> Res<()> {
    amb_library::smart::delete(&collections_dir(&app)?, &name).map_err(Into::into)
}

/// A smart collection's photos, worked out now.
#[tauri::command]
pub(crate) async fn smart_photos(app: tauri::AppHandle, name: String) -> Res<CollectionView> {
    let dir = collections_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (_, s) = amb_library::smart::find(&dir, &name)
            .ok_or_else(|| format!("no smart collection {name:?}"))?;
        Ok(CollectionView {
            photos: library::smart_photos(&s),
            name: s.name,
            missing: Vec::new(),
        })
    })
    .await?
}

/// Every photo the catalogue knows, newest first.
#[tauri::command]
pub(crate) async fn catalog_photos() -> Res<CollectionView> {
    tauri::async_runtime::spawn_blocking(|| CollectionView {
        name: "All photos".into(),
        photos: library::all_photos(),
        missing: Vec::new(),
    })
    .await
    .map_err(Into::into)
}

/// The Insights view's buckets (the last bucket's `max` is null: no end).
#[tauri::command]
pub(crate) fn insights_fields() -> Vec<amb_library::insights::Field> {
    amb_library::insights::fields()
}

/// A photo as the Insights view sends it: the shot and its rating and flag.
#[derive(Deserialize)]
pub(crate) struct InsightPhoto {
    #[serde(flatten)]
    shot: amb_library::catalog::Shot,
    rating: Option<u8>,
    flag: Option<amb_protocol::sidecar::Flag>,
}

/// What the Insights view's numbers suggest, and challenges to try.
#[tauri::command]
pub(crate) async fn insights_advice(
    photos: Vec<InsightPhoto>,
) -> Res<amb_library::insights::Notes> {
    tauri::async_runtime::spawn_blocking(move || {
        let records: Vec<amb_library::catalog::Record> = photos
            .into_iter()
            .map(|p| {
                let mut r = amb_library::catalog::Record {
                    shot: p.shot,
                    ..Default::default()
                };
                r.info.rating = p.rating;
                r.info.flag = p.flag;
                r
            })
            .collect();
        amb_library::insights::notes(&records)
    })
    .await
    .map_err(Into::into)
}

/// Forget the catalogue's photos in `folder` (the files stay). They come
/// back when the folder is shown again.
#[tauri::command]
pub(crate) fn catalog_forget(folder: String) -> usize {
    folder::catalog().forget_folder(Path::new(&folder))
}

#[derive(Serialize)]
pub(crate) struct ImportDefaults {
    pub(crate) dest: Option<String>,
    pub(crate) options: amb_library::import::ImportOptions,
    /// Template tokens and what they stand for.
    pub(crate) tokens: Vec<(String, String)>,
}

/// The import dialog's starting choices: the last ones used.
#[tauri::command]
pub(crate) fn import_defaults(state: tauri::State<'_, AppState>) -> ImportDefaults {
    let last = state.prefs(|p| p.import.clone()).ok().flatten();
    ImportDefaults {
        dest: last.as_ref().map(|c| c.dest.clone()),
        options: last.map(|c| c.options).unwrap_or_default(),
        tokens: amb_library::import::TOKENS
            .iter()
            .map(|(t, d)| (t.to_string(), d.to_string()))
            .collect(),
    }
}

/// Pick a Lightroom Classic catalogue.
#[tauri::command]
pub(crate) async fn pick_lrcat(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Move from Lightroom Classic: choose its catalogue")
        .add_filter("Lightroom Classic catalogues", &["lrcat"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

pub(crate) fn lrcat_options(from: &str, to: &str) -> amb_library::lrcat::Options {
    let mut options = amb_library::lrcat::Options::default();
    if !from.trim().is_empty() && !to.trim().is_empty() {
        options
            .remap
            .push((from.trim().to_string(), to.trim().to_string()));
    }
    options
}

/// How many of a Lightroom plan's photos the page gets, in rows (it shows the first few hundred).
const LRCAT_PLAN_ROWS: usize = 200;

/// Cut a serialized Lightroom plan to what the page shows: the first rows of
/// photos (with `photos_total`), and each collection as a count.
fn page_plan(v: &mut serde_json::Value) {
    let total = v["photos"].as_array().map_or(0, Vec::len);
    if let Some(rows) = v["photos"].as_array_mut() {
        rows.truncate(LRCAT_PLAN_ROWS);
    }
    v["photos_total"] = total.into();
    for c in v["collections"].as_array_mut().into_iter().flatten() {
        let n = c["photos"].as_array().map_or(0, Vec::len);
        c["photos"] = serde_json::json!([]);
        c["photo_count"] = n.into();
    }
}

/// What moving from a Lightroom catalogue would do, nothing written.
#[tauri::command]
pub(crate) async fn lrcat_plan(
    catalog: String,
    from: String,
    to: String,
) -> Res<serde_json::Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let plan = amb_library::lrcat::plan(Path::new(&catalog), &lrcat_options(&from, &to))?;
        let mut v = serde_json::to_value(&plan)?;
        page_plan(&mut v);
        v["counts"] = serde_json::json!({
            "write": plan.count("write"),
            "keep": plan.count("keep"),
            "missing": plan.count("missing"),
        });
        Ok(v)
    })
    .await?
}

/// Move from a Lightroom catalogue: sidecars next to the photos, and its
/// collections as ours.
#[tauri::command]
pub(crate) async fn lrcat_apply(
    app: tauri::AppHandle,
    catalog: String,
    from: String,
    to: String,
) -> Res<amb_library::lrcat::Report> {
    let dir = collections_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let plan = amb_library::lrcat::plan(Path::new(&catalog), &lrcat_options(&from, &to))?;
        Ok(amb_library::lrcat::apply(&plan, &dir))
    })
    .await?
}

#[derive(Serialize)]
pub(crate) struct ImportRow {
    pub(crate) source: String,
    pub(crate) dest: String,
    /// Companion files (JPEG, sidecar) that go with it.
    pub(crate) extra: usize,
    pub(crate) captured: String,
    pub(crate) skip: Option<String>,
}

/// What an import would do, nothing copied.
#[tauri::command]
pub(crate) async fn import_plan(
    source: String,
    dest: String,
    options: amb_library::import::ImportOptions,
) -> Res<Vec<ImportRow>> {
    tauri::async_runtime::spawn_blocking(move || {
        let plan = amb_library::import::plan(Path::new(&source), Path::new(&dest), &options)?;
        Ok(plan
            .into_iter()
            .map(|p| ImportRow {
                source: p.files[0].0.display().to_string(),
                dest: p.files[0].1.display().to_string(),
                extra: p.files.len() - 1,
                captured: p.captured,
                skip: p.skip,
            })
            .collect())
    })
    .await?
}

/// Set by Stop in the Import dialog; read between photos.
static IMPORT_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Import: plan again (the card may have changed) and copy, with
/// "import-progress" events. The choices are remembered, except which photos
/// were picked. `import_stop` ends it after the photo under way.
#[tauri::command]
pub(crate) async fn import_run(
    app: tauri::AppHandle,
    source: String,
    dest: String,
    options: amb_library::import::ImportOptions,
    state: tauri::State<'_, AppState>,
) -> Res<amb_library::import::Report> {
    let run = jobs::IMPORT.start()?;
    let _ = state.change_prefs(|p| {
        p.import = Some(ImportChoice {
            dest: dest.clone(),
            options: amb_library::import::ImportOptions {
                only: Vec::new(),
                ..options.clone()
            },
        });
    });
    IMPORT_STOP.store(false, std::sync::atomic::Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        let plan = amb_library::import::plan(Path::new(&source), Path::new(&dest), &options)?;
        Ok(amb_library::import::run(
            &plan,
            &options,
            &IMPORT_STOP,
            &mut crate::progress::throttled_named(&app, "import-progress"),
        ))
    })
    .await?
}

#[tauri::command]
pub(crate) fn import_stop() {
    IMPORT_STOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Eject the card `source` is on, after an import the person asked to eject.
#[tauri::command]
pub(crate) async fn import_eject(source: String) -> Res<()> {
    tauri::async_runtime::spawn_blocking(move || {
        amb_library::import::eject(Path::new(&source)).map_err(Into::into)
    })
    .await?
}

// ---------------------------------------------------------------- library folders

/// The library folders' list (`amb_library::roots`), next to the settings.
pub(crate) fn roots_file(app: &tauri::AppHandle) -> Res<PathBuf> {
    app.path()
        .app_config_dir()
        .map(|d| d.join("library-folders.json"))
        .map_err(Into::into)
}

#[derive(Serialize)]
pub(crate) struct LibraryRoot {
    pub(crate) path: PathBuf,
    /// Can't be reached now (a drive not plugged in).
    pub(crate) offline: bool,
}

/// What the Folders panel shows.
#[derive(Serialize)]
pub(crate) struct LibraryFolders {
    pub(crate) roots: Vec<LibraryRoot>,
    /// Every catalogued folder inside them, with its count.
    pub(crate) folders: Vec<amb_library::catalog::FolderCount>,
    /// An index is running.
    pub(crate) indexing: bool,
}

#[tauri::command]
pub(crate) async fn library_folders(app: tauri::AppHandle) -> Res<LibraryFolders> {
    let file = roots_file(&app)?;
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let roots = amb_library::roots::load(&file)?;
        let folders = folder::catalog()
            .folders()
            .into_iter()
            .filter(|f| roots.iter().any(|r| f.folder.starts_with(r)))
            .collect();
        Ok::<_, String>(LibraryFolders {
            roots: roots
                .into_iter()
                .map(|path| LibraryRoot {
                    offline: !path.is_dir(),
                    path,
                })
                .collect(),
            folders,
            indexing: background::indexing(),
        })
    })
    .await
    .map_err(crate::error::CmdError::from)??)
}

/// Add a library folder (a whole drive is fine) and start indexing it.
#[tauri::command]
pub(crate) fn add_library_folder(app: tauri::AppHandle, path: String) -> Res<()> {
    amb_library::roots::add(&roots_file(&app)?, Path::new(&path))?;
    index_library(app, None)?;
    Ok(())
}

/// Stop keeping a library folder indexed; `forget` also drops its photos
/// from the catalogue (the files stay).
#[tauri::command]
pub(crate) fn remove_library_folder(app: tauri::AppHandle, path: String, forget: bool) -> Res<()> {
    amb_library::roots::remove(&roots_file(&app)?, Path::new(&path))?;
    if forget {
        folder::catalog().forget_folder(Path::new(&path));
    }
    Ok(())
}

/// Bring every library folder up to date in the background: progress as
/// `index-progress`, each folder's result as `index-done`, and
/// `index-finished` at the end. False when a run is already going. `quiet`
/// marks the run as the background's (the page shows it as a quiet line, as
/// for the loop in `background.rs`), for a re-index nobody asked for.
#[tauri::command]
pub(crate) fn index_library(app: tauri::AppHandle, quiet: Option<bool>) -> Res<bool> {
    let file = roots_file(&app)?;
    let roots = amb_library::roots::load(&file)?;
    let Some(claim) = background::try_claim() else {
        return Ok(false);
    };
    std::thread::spawn(move || background::run_index(&app, roots, quiet.unwrap_or(false), claim));
    Ok(true)
}

/// The two background settings: keep the library indexed, make thumbnails ahead.
#[tauri::command]
pub(crate) fn library_background(state: tauri::State<'_, AppState>) -> Res<config::Background> {
    state.prefs(|p| p.background.clone())
}

#[tauri::command]
pub(crate) fn set_library_background(
    settings: config::Background,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    state.change_prefs(|p| p.background = settings)
}

// Lightroom Classic catalogues opened in place (amb_library::lightroom):
// shown in the Folders panel, read, never written.

static LIGHTROOM: std::sync::OnceLock<std::sync::Arc<amb_library::lightroom::Catalogues>> =
    std::sync::OnceLock::new();

/// The catalogues opened in place, listed in `config_dir`; made the source
/// every sidecar read asks, on first use.
pub(crate) fn lightroom_at(config_dir: &Path) -> &'static amb_library::lightroom::Catalogues {
    LIGHTROOM.get_or_init(|| {
        let c =
            amb_library::lightroom::Catalogues::new(config_dir.join("lightroom-catalogues.json"));
        c.install();
        c
    })
}

fn lightroom(app: &tauri::AppHandle) -> Res<&'static amb_library::lightroom::Catalogues> {
    let dir = app.path().app_config_dir()?;
    Ok(lightroom_at(&dir))
}

/// A collection of a catalogue's, by how many photos it has.
#[derive(Serialize)]
pub(crate) struct LrCollectionView {
    name: String,
    set: Option<String>,
    photos: usize,
}

/// A catalogue opened in place, for the Folders panel.
#[derive(Serialize)]
pub(crate) struct LrCatalogueView {
    catalogue: PathBuf,
    name: String,
    /// Why it can't be read now (moved, or not a catalogue).
    error: Option<String>,
    photos: usize,
    missing: usize,
    folders: Vec<amb_library::lightroom::Folder>,
    collections: Vec<LrCollectionView>,
    smart_collections: Vec<String>,
    warnings: Vec<String>,
}

fn lr_view(
    catalogue: PathBuf,
    opened: Result<std::sync::Arc<amb_library::lightroom::Opened>, String>,
) -> LrCatalogueView {
    let name = catalogue
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match opened {
        Ok(o) => LrCatalogueView {
            catalogue,
            name,
            error: None,
            photos: o.photos,
            missing: o.missing,
            folders: o.folders.clone(),
            collections: o
                .collections
                .iter()
                .map(|c| LrCollectionView {
                    name: c.name.clone(),
                    set: c.set.clone(),
                    photos: c.photos.len(),
                })
                .collect(),
            smart_collections: o.smart_collections.clone(),
            warnings: o.warnings.clone(),
        },
        Err(e) => LrCatalogueView {
            catalogue,
            name,
            error: Some(e),
            photos: 0,
            missing: 0,
            folders: Vec::new(),
            collections: Vec::new(),
            smart_collections: Vec::new(),
            warnings: Vec::new(),
        },
    }
}

#[tauri::command]
pub(crate) async fn lightroom_catalogues(app: tauri::AppHandle) -> Res<Vec<LrCatalogueView>> {
    let c = lightroom(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        c.all()
            .into_iter()
            .map(|(path, opened)| lr_view(path, opened))
            .collect()
    })
    .await
    .map_err(Into::into)
}

/// Open a catalogue in place: nothing is imported or written.
#[tauri::command]
pub(crate) async fn lightroom_open(app: tauri::AppHandle, path: String) -> Res<LrCatalogueView> {
    let c = lightroom(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let opened = c.add(Path::new(&path))?;
        Ok(lr_view(opened.catalogue.clone(), Ok(opened)))
    })
    .await?
}

/// Stop showing a catalogue; sidecars written meanwhile stay.
#[tauri::command]
pub(crate) fn lightroom_close(app: tauri::AppHandle, path: String) -> Res<()> {
    lightroom(&app)?
        .remove(Path::new(&path))
        .map_err(Into::into)
}

/// A catalogue's collection, shown like one of ours.
#[tauri::command]
pub(crate) async fn lightroom_collection(
    app: tauri::AppHandle,
    catalogue: String,
    name: String,
) -> Res<CollectionView> {
    let c = lightroom(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let opened = c.get(Path::new(&catalogue))?;
        let found = opened
            .collections
            .iter()
            .find(|x| x.name == name)
            .ok_or_else(|| format!("no collection {name:?} in {catalogue}"))?;
        let (photos, missing) = library::list_paths(&found.photos);
        Ok(CollectionView {
            name: found.name.clone(),
            photos,
            missing,
        })
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_lightroom_plan_reaches_the_page_as_counts_and_a_first_page() {
        let rows: Vec<_> = (0..1000)
            .map(|i| serde_json::json!({ "photo": i }))
            .collect();
        let mut v = serde_json::json!({
            "photos": rows,
            "collections": [{ "name": "a", "photos": [1, 2, 3] }],
        });
        page_plan(&mut v);
        assert_eq!(v["photos"].as_array().unwrap().len(), LRCAT_PLAN_ROWS);
        assert_eq!(v["photos_total"], 1000);
        assert_eq!(v["collections"][0]["photo_count"], 3);
        assert!(v["collections"][0]["photos"].as_array().unwrap().is_empty());
    }
}
