// SPDX-License-Identifier: GPL-3.0-or-later
//! The throwaway copy of the catalogue a dry run reads, so it writes nothing
//! of the person's.

use super::*;

impl Drop for Catalog {
    fn drop(&mut self) {
        let Some(dir) = self.scratch.take() else {
            return;
        };
        // Closed first: Windows keeps an open file.
        if let Ok(none) = Connection::open_in_memory() {
            *self.db.get_mut().unwrap_or_else(|e| e.into_inner()) = none;
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

impl Catalog {
    /// The catalogue for a dry run: a throwaway copy of the one at `path`, so
    /// nothing of the person's changes. Empty when there is none.
    pub fn open_copy(path: &Path) -> Result<Catalog, String> {
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if !path.is_file() {
            return Ok(Catalog::in_memory());
        }
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("amb-catalog-dry-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        #[cfg(not(unix))]
        let made = std::fs::create_dir(&dir);
        // Its owner's only: the catalogue says what photos a person has.
        #[cfg(unix)]
        let made = {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&dir)
        };
        made.map_err(|e| format!("{}: {e}", dir.display()))?;
        let copy = dir.join("catalog.sqlite");
        std::fs::copy(path, &copy).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        // Absent when no other program has the catalogue open.
        let _ = std::fs::copy(wal, dir.join("catalog.sqlite-wal"));
        // A damaged copy is a dry run without the cache, never a repair.
        let mut cat = match Connection::open(&copy).and_then(Self::setup) {
            Ok(cat) => cat,
            Err(_) => Catalog::in_memory(),
        };
        cat.scratch = Some(dir);
        Ok(cat)
    }
}
