// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking the catalogue with SQL: the full-text table (`photos_text`, FTS5
//! with the trigram tokenizer) that narrows a free-text search, the filters
//! that narrow the rest, and which folders were read whole (`indexed`), so a
//! smart collection can be answered without walking them.

use super::*;
use rusqlite::{Transaction, types::Value};

/// The trigram tokenizer indexes three-character pieces, so a search term
/// needs at least this many characters to use the table.
const MIN_FTS_TERM: usize = 3;

/// Make the full-text table; false when this SQLite has no FTS5.
pub(super) fn create_text_table(db: &Connection) -> bool {
    db.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS photos_text
         USING fts5(path UNINDEXED, text, tokenize='trigram')",
    )
    .is_ok()
}

/// Drop a photo's text row (found by the rowid its `photos` row has now,
/// which is why this runs before the row is replaced or deleted).
pub(super) fn forget_text(tx: &Transaction, path: &str) {
    let _ = tx.execute(
        "DELETE FROM photos_text WHERE rowid = (SELECT rowid FROM photos WHERE path = ?1)",
        [path],
    );
}

/// Add the text row for the photo just written (its rowid is the last one).
pub(super) fn add_text(tx: &Transaction, path: &str, text: &str) {
    let _ = tx.execute(
        "INSERT INTO photos_text (rowid, path, text) VALUES (last_insert_rowid(), ?1, ?2)",
        [path, text],
    );
}

/// `a OR b` of FTS5 strings (a quote doubled), or `None` when a term is too
/// short for the table, which then can't narrow the group.
fn fts_group(terms: &[String]) -> Option<String> {
    if terms.iter().any(|t| t.chars().count() < MIN_FTS_TERM) {
        return None;
    }
    let quoted: Vec<String> = terms
        .iter()
        .map(|t| format!("\"{}\"", t.to_lowercase().replace('"', "\"\"")))
        .collect();
    Some(quoted.join(" OR "))
}

/// A LIKE pattern for "contains `needle`", the wildcards in it escaped.
fn contains_pattern(needle: &str) -> String {
    let mut out = String::from("%");
    for c in needle.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

impl Catalog {
    /// The photos in the catalogue that match `query`, newest first, from
    /// the rows as last indexed: files aren't looked at, so a photo changed
    /// since then is judged by its old row. SQL
    /// picks the candidates (rating, camera, dates, the text table);
    /// [`Query::matches`] then decides, so SQL only ever narrows.
    pub fn find(&self, query: &Query) -> Vec<Entry> {
        let mut conds: Vec<String> = Vec::new();
        let mut args: Vec<Value> = Vec::new();
        if let Some(r) = query.rating {
            conds.push("COALESCE(rating, 0) >= ?".into());
            args.push(Value::Integer(r.into()));
        }
        // LIKE folds ASCII case only; matches() folds all of Unicode.
        for (column, needle) in [("camera", &query.camera), ("lens", &query.lens)] {
            if let Some(n) = needle.as_ref().filter(|n| n.is_ascii()) {
                conds.push(format!("{column} LIKE ? ESCAPE '\\'"));
                args.push(Value::Text(contains_pattern(n)));
            }
        }
        if let Some(f) = &query.from {
            conds.push("captured >= ?".into());
            args.push(Value::Text(f.clone()));
        }
        if let Some(u) = &query.until {
            // "2026-07" counts the whole month: compare as long as it is.
            conds.push("substr(captured, 1, ?) <= ?".into());
            args.push(Value::Integer(u.len() as i64));
            args.push(Value::Text(u.clone()));
        }
        if self.fts {
            for word in [&query.text, &query.keyword].into_iter().flatten() {
                let mut terms = vec![word.clone()];
                terms.extend(query.also.iter().cloned());
                if let Some(expr) = fts_group(&terms) {
                    conds.push(
                        "path IN (SELECT path FROM photos_text WHERE photos_text MATCH ?)".into(),
                    );
                    args.push(Value::Text(expr));
                }
            }
        }
        let candidates = if conds.is_empty() {
            None
        } else {
            self.entries(&conds.join(" AND "), args)
        };
        candidates
            .unwrap_or_else(|| self.all())
            .into_iter()
            .filter(|e| query.matches(e))
            .collect()
    }

    /// Note that `root` was read whole by [`Catalog::index`].
    pub(super) fn mark_indexed(&self, root: &Path) {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let _ = db.execute(
            "INSERT OR REPLACE INTO indexed (folder) VALUES (?1)",
            [key(root)],
        );
    }

    /// `folder` and everything under it was indexed whole (by its own index
    /// or by a folder above it), so a query can answer for it without
    /// looking at the disk.
    pub fn is_indexed(&self, folder: &Path) -> bool {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut q) = db.prepare("SELECT folder FROM indexed") else {
            return false;
        };
        q.query_map([], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().any(|r| folder.starts_with(r)))
            .unwrap_or(false)
    }

    /// `folder` is no longer known whole, nor is a folder above it.
    pub(super) fn unmark_indexed(&self, folder: &Path) {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let roots: Vec<String> = db
            .prepare("SELECT folder FROM indexed")
            .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect())
            .unwrap_or_default();
        for r in roots {
            if folder.starts_with(&r) || Path::new(&r).starts_with(folder) {
                let _ = db.execute("DELETE FROM indexed WHERE folder = ?1", [r]);
            }
        }
    }
}
