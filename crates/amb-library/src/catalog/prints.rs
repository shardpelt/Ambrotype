// SPDX-License-Identifier: GPL-3.0-or-later
//! Fingerprints and search vectors kept in the catalogue.

use super::{Catalog, key};
use amb_presets::linked::file_stamp;
use rayon::prelude::*;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What finding duplicates measured of a photo's file (`crate::duplicates`),
/// kept while the file's size and modified time stay the same.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Print {
    /// SHA-256 of the file's first and last `QUICK_HASH_BYTES` (hex); measured
    /// only when another file is as big. Only files whose size and quick
    /// hash both match another's are hashed in full.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quick: Option<String>,
    /// The file's SHA-256, hex; measured only when another file is as big
    /// and has the same quick hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// A 64-bit difference hash of the picture: alike pictures differ in few bits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dhash: Option<u64>,
    /// How sharp the picture looks (higher is sharper; only for comparing
    /// photos of one scene).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharpness: Option<f32>,
    /// The spread of the picture's grey values (0 to 1): near 0 is a blank
    /// frame, which looks "alike" to every other blank frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variance: Option<f32>,
}

/// The size and modified time of each photo's file, read in parallel and
/// before the catalogue lock is taken: on a slow drive a stat costs
/// milliseconds, and the editor's other catalogue calls wait for the lock.
fn stamps(photos: &[PathBuf]) -> Vec<Option<(i64, i64)>> {
    stamps_of(photos.iter())
}

fn stamps_of<'a>(photos: impl Iterator<Item = &'a PathBuf>) -> Vec<Option<(i64, i64)>> {
    let photos: Vec<&PathBuf> = photos.collect();
    photos
        .par_iter()
        .map(|p| file_stamp(&amb_engine::source_path(p)))
        .collect()
}

impl Catalog {
    /// The prints kept for `photos` (`None` where none is, or the file changed).
    pub fn prints(&self, photos: &[PathBuf]) -> Vec<Option<Print>> {
        let stamps = stamps(photos);
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut q) =
            db.prepare_cached("SELECT size, modified, print FROM prints WHERE path = ?1")
        else {
            return vec![None; photos.len()];
        };
        photos
            .iter()
            .zip(stamps)
            .map(|(p, stamp)| {
                let (size, modified) = stamp?;
                let (s, m, json) = q
                    .query_row([key(p)], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    })
                    .optional()
                    .ok()??;
                ((s, m) == (size, modified))
                    .then(|| serde_json::from_str(&json).ok())
                    .flatten()
            })
            .collect()
    }

    /// Keep `prints` for their photos' files as they are now.
    pub(crate) fn store_prints(&self, prints: &[(PathBuf, Print)]) {
        let stamps = stamps_of(prints.iter().map(|(p, _)| p));
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(tx) = db.transaction() else { return };
        {
            let Ok(mut q) = tx.prepare_cached(
                "INSERT OR REPLACE INTO prints (path, size, modified, print) VALUES (?1, ?2, ?3, ?4)",
            ) else {
                return;
            };
            for ((p, print), stamp) in prints.iter().zip(stamps) {
                let Some((size, modified)) = stamp else {
                    continue;
                };
                if let Ok(json) = serde_json::to_string(print) {
                    let _ = q.execute(params![key(p), size, modified, json]);
                }
            }
        }
        let _ = tx.commit();
    }
}

impl Catalog {
    /// The smart search vectors of `photos` from search model `model`
    /// (`None` where there is none yet, or the file changed).
    pub fn vectors(&self, model: &str, photos: &[PathBuf]) -> Vec<Option<Vec<f32>>> {
        let stamps = stamps(photos);
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut q) = db.prepare_cached(
            "SELECT size, modified, vector FROM vectors WHERE path = ?1 AND model = ?2",
        ) else {
            return vec![None; photos.len()];
        };
        photos
            .iter()
            .zip(stamps)
            .map(|(p, stamp)| {
                let (size, modified) = stamp?;
                let (s, m, blob) = q
                    .query_row(params![key(p), model], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, Vec<u8>>(2)?,
                        ))
                    })
                    .optional()
                    .ok()??;
                ((s, m) == (size, modified)).then(|| {
                    blob.chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .collect()
                })
            })
            .collect()
    }

    /// Keep the vectors of photos from search model `model`.
    pub(crate) fn store_vectors(&self, model: &str, vectors: &[(PathBuf, Vec<f32>)]) {
        let stamps = stamps_of(vectors.iter().map(|(p, _)| p));
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(tx) = db.transaction() else { return };
        {
            let Ok(mut q) = tx.prepare_cached(
                "INSERT OR REPLACE INTO vectors (path, model, size, modified, vector) VALUES (?1, ?2, ?3, ?4, ?5)",
            ) else {
                return;
            };
            for ((p, v), stamp) in vectors.iter().zip(stamps) {
                let Some((size, modified)) = stamp else {
                    continue;
                };
                let blob: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
                let _ = q.execute(params![key(p), model, size, modified, blob]);
            }
        }
        let _ = tx.commit();
    }
}
