// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding photos that are the same, alike, or one burst, so all but the
//! best can be stacked or rejected.
//!
//! - **Same:** files with identical bytes (a copy imported twice). Only
//!   files of equal size are looked at, by a quick hash of their first and
//!   last 64 KiB; only those that still match are read whole and hashed
//!   (SHA-256).
//! - **Similar:** pictures whose difference hashes (a 64-bit fingerprint of
//!   a small greyscale copy, from the camera's embedded preview) differ in
//!   at most `Options::max_bits` bits: the same shot resized or re-saved, or
//!   frames of one scene. Blank frames (almost no contrast) are left out,
//!   and two photos must be a day apart at most or in one folder.
//! - **Burst:** photos from one camera each taken within
//!   `Options::burst_seconds` of the one before.
//!
//! What's measured is kept in the catalogue while the file is unchanged, so
//! a second look is quick. Virtual copies are left out (they share their
//! photo's file). In each group the best photo comes first: a pick before
//! others and a reject last, then the highest rating, edited, the sharpest
//! picture, and the largest file.

use crate::catalog::{Catalog, Print, Record};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy)]
pub struct Options<'a> {
    /// Photos this close in time (seconds) are a burst; 0 leaves bursts out.
    pub burst_seconds: f64,
    /// Pictures whose fingerprints differ in at most this many of 64 bits
    /// are alike; 0 finds only identical files.
    pub max_bits: u32,
    /// Set from outside to give up: `find` then returns no groups.
    pub stop: Option<&'a AtomicBool>,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Options {
            burst_seconds: 2.0,
            max_bits: 6,
            stop: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Same,
    Similar,
    Burst,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub kind: Kind,
    /// Best first.
    pub photos: Vec<PathBuf>,
}

/// A small upright picture of a photo (any size; 256 pixels is plenty).
pub type Thumb<'a> = &'a (dyn Fn(&Path) -> Option<image::RgbImage> + Sync);

/// Above this many photos, alike pictures are looked for only among
/// neighbours in time, not across every pair.
const ALL_PAIRS: usize = 20_000;
const NEIGHBOURS: usize = 200;
/// A picture whose grey values spread (variance, 0 to 1) less than this is
/// blank (lens cap, white wall, blown sky): its fingerprint says nothing,
/// so it is never "similar". About 6 of 255 grey levels of standard
/// deviation; the ColorChecker test chart is around 0.05, flat grey 0.
const MIN_SIMILAR_VARIANCE: f32 = 0.0005;
/// Alike pictures further apart in time than this (seconds) must be in the
/// same folder to be grouped.
const SIMILAR_WITHIN: i64 = 24 * 3600;
/// A fingerprint whose rows differ by at most this many of its 64 bits is a
/// smooth gradient's (see [`plain`]).
const PLAIN_BITS: u32 = 4;
/// Two plain frames whose grey values spread within this share of each other
/// may be one picture saved twice; a smaller copy moves it by about 1 %.
const SAME_SPREAD: f32 = 0.05;

/// The groups among `photos`, in time order. `progress(done, total)` is
/// called as files are measured.
pub fn find(
    catalog: &Catalog,
    photos: &[PathBuf],
    options: Options,
    thumb: Thumb,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Vec<Group> {
    let photos: Vec<PathBuf> = photos
        .iter()
        .filter(|p| amb_engine::virtual_copy_of(p).is_none())
        .cloned()
        .collect();
    let records = catalog.records(&photos);
    let sizes: Vec<u64> = photos
        .par_iter()
        .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .collect();
    let mut by_size: HashMap<u64, usize> = HashMap::new();
    for &s in sizes.iter().filter(|&&s| s > 0) {
        *by_size.entry(s).or_default() += 1;
    }
    let need_quick: Vec<bool> = sizes.iter().map(|s| by_size.get(s) > Some(&1)).collect();
    // Measure what isn't kept yet: the picture and quick hash first.
    let mut prints: Vec<Print> = catalog
        .prints(&photos)
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect();
    let todo: Vec<usize> = (0..photos.len())
        .filter(|&i| {
            let p = &prints[i];
            p.dhash.is_none() || p.variance.is_none() || (need_quick[i] && p.quick.is_none())
        })
        .collect();
    let stopped = || options.stop.is_some_and(|s| s.load(Ordering::Relaxed));
    let measure =
        |todo: &[usize], prints: &mut Vec<Print>, one: &(dyn Fn(usize, &mut Print) + Sync)| {
            let done = AtomicUsize::new(0);
            progress(0, todo.len());
            let measured: Vec<(usize, Print)> = todo
                .par_iter()
                .map(|&i| {
                    let mut p = prints[i].clone();
                    if !stopped() {
                        one(i, &mut p);
                    }
                    progress(done.fetch_add(1, Ordering::Relaxed) + 1, todo.len());
                    (i, p)
                })
                .collect();
            catalog.store_prints(
                &measured
                    .iter()
                    .map(|(i, p)| (photos[*i].clone(), p.clone()))
                    .collect::<Vec<_>>(),
            );
            for (i, p) in measured {
                prints[i] = p;
            }
        };
    measure(&todo, &mut prints, &|i, p| {
        if p.dhash.is_none() || p.variance.is_none() {
            if let Some(img) = thumb(&photos[i]) {
                let grey = image::imageops::grayscale(&img);
                p.dhash = Some(dhash(&grey));
                p.sharpness = Some(sharpness(&grey));
                p.variance = Some(grey_variance(&grey));
            }
        }
        if need_quick[i] && p.quick.is_none() {
            p.quick = quick_hash(&amb_engine::source_path(&photos[i]));
        }
    });
    // Same size and same ends: only those can be the same file.
    let mut by_quick: HashMap<(u64, &str), usize> = HashMap::new();
    for (i, p) in prints.iter().enumerate() {
        if let Some(q) = p.quick.as_deref().filter(|_| need_quick[i]) {
            *by_quick.entry((sizes[i], q)).or_default() += 1;
        }
    }
    let todo: Vec<usize> = (0..photos.len())
        .filter(|&i| {
            let p = &prints[i];
            p.sha256.is_none()
                && p.quick
                    .as_deref()
                    .is_some_and(|q| by_quick.get(&(sizes[i], q)) > Some(&1))
        })
        .collect();
    measure(&todo, &mut prints, &|i, p| {
        p.sha256 = file_sha256(&amb_engine::source_path(&photos[i]));
    });
    if options.stop.is_some_and(|s| s.load(Ordering::Relaxed)) {
        return Vec::new();
    }
    group(&photos, &records, &prints, &sizes, options)
}

/// Group photos from what was measured (the part that needs no files).
fn group(
    photos: &[PathBuf],
    records: &[Record],
    prints: &[Print],
    sizes: &[u64],
    options: Options,
) -> Vec<Group> {
    let n = photos.len();
    // Same bytes: their own groups; then only the first of each takes part
    // in finding alike pictures and bursts.
    let mut by_sha: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, p) in prints.iter().enumerate() {
        if let Some(sha) = p.sha256.as_deref().filter(|_| sizes[i] > 0) {
            by_sha.entry(sha).or_default().push(i);
        }
    }
    let mut copy = vec![false; n];
    let mut same: Vec<Vec<usize>> = by_sha.into_values().filter(|g| g.len() > 1).collect();
    for g in &mut same {
        g.sort_by(|&a, &b| better(a, b, photos, records, prints, sizes));
        for &i in &g[1..] {
            copy[i] = true;
        }
    }
    let mut sets = Sets::new(n);
    let mut similar_edge = vec![false; n];
    let mut burst_edge = vec![false; n];
    // In time order, for bursts and for neighbours.
    let time = |i: usize| {
        records[i]
            .shot
            .captured
            .as_deref()
            .and_then(crate::gpx::local_seconds)
    };
    // Close in time, or shot into one folder. Plain frames only when close
    // in time (every sky or wall in a camera roll looks like the others) or,
    // when a date is missing, about the same picture: a re-save without one.
    let near = |a: usize, b: usize| {
        let apart = time(a).zip(time(b)).map(|(ta, tb)| (tb - ta).abs());
        if apart.is_some_and(|d| d <= SIMILAR_WITHIN) {
            return true;
        }
        photos[a].parent() == photos[b].parent()
            && (![a, b].iter().any(|&i| prints[i].dhash.is_some_and(plain))
                || apart.is_none() && same_spread(&prints[a], &prints[b]))
    };
    let mut order: Vec<usize> = (0..n).filter(|&i| !copy[i]).collect();
    order.sort_by_cached_key(|&i| (time(i).unwrap_or(i64::MAX), photos[i].clone()));
    if options.max_bits > 0 {
        let hashed: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&i| prints[i].dhash.is_some() && !blank(&prints[i]))
            .collect();
        let reach = if hashed.len() <= ALL_PAIRS {
            hashed.len()
        } else {
            NEIGHBOURS
        };
        for (k, &a) in hashed.iter().enumerate() {
            for &b in hashed.iter().skip(k + 1).take(reach) {
                let (Some(x), Some(y)) = (prints[a].dhash, prints[b].dhash) else {
                    continue;
                };
                if (x ^ y).count_ones() <= options.max_bits && near(a, b) {
                    sets.join(a, b);
                    similar_edge[a] = true;
                    similar_edge[b] = true;
                }
            }
        }
    }
    if options.burst_seconds > 0.0 {
        // Each camera on its own, so a second body shooting between two
        // frames doesn't split the first one's burst.
        let mut by_camera: HashMap<&Option<String>, Vec<usize>> = HashMap::new();
        for &i in order.iter().filter(|&&i| time(i).is_some()) {
            by_camera
                .entry(&records[i].shot.camera)
                .or_default()
                .push(i);
        }
        for list in by_camera.values() {
            for w in list.windows(2) {
                let (a, b) = (w[0], w[1]);
                let (Some(ta), Some(tb)) = (time(a), time(b)) else {
                    continue;
                };
                if (tb - ta) as f64 <= options.burst_seconds {
                    sets.join(a, b);
                    burst_edge[a] = true;
                    burst_edge[b] = true;
                }
            }
        }
    }
    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for &i in &order {
        members.entry(sets.root(i)).or_default().push(i);
    }
    // Where each photo sits in time order (copies of another file: nowhere).
    let mut pos = vec![usize::MAX; n];
    for (k, &i) in order.iter().enumerate() {
        pos[i] = k;
    }
    let place = |i: usize| pos[i];
    let mut groups: Vec<(usize, Group)> = same
        .into_iter()
        .map(|g| {
            (
                place(g[0]),
                Group {
                    kind: Kind::Same,
                    photos: g.into_iter().map(|i| photos[i].clone()).collect(),
                },
            )
        })
        .collect();
    groups.extend(members.into_values().filter(|m| m.len() > 1).map(|mut m| {
        let at = place(m[0]);
        let kind = if m.iter().all(|&i| burst_edge[i]) || !m.iter().any(|&i| similar_edge[i]) {
            Kind::Burst
        } else {
            Kind::Similar
        };
        m.sort_by(|&a, &b| better(a, b, photos, records, prints, sizes));
        (
            at,
            Group {
                kind,
                photos: m.into_iter().map(|i| photos[i].clone()).collect(),
            },
        )
    }));
    groups.sort_by_key(|g| g.0);
    groups.into_iter().map(|g| g.1).collect()
}

/// Better photos first: a pick before others and a reject last, then the
/// highest rating, edited, the sharper picture, the larger file.
fn better(
    a: usize,
    b: usize,
    photos: &[PathBuf],
    records: &[Record],
    prints: &[Print],
    sizes: &[u64],
) -> std::cmp::Ordering {
    use amb_protocol::sidecar::Flag;
    let flag = |i: usize| match records[i].info.flag {
        Some(Flag::Pick) => 2,
        Some(Flag::Reject) => 0,
        None => 1,
    };
    let rating = |i: usize| records[i].info.rating.unwrap_or(0);
    let sharp = |i: usize| prints[i].sharpness.unwrap_or(0.0);
    let name_len = |i: usize| photos[i].file_name().map_or(0, |n| n.len());
    flag(b)
        .cmp(&flag(a))
        .then(rating(b).cmp(&rating(a)))
        .then(records[b].edited.cmp(&records[a].edited))
        .then(sharp(b).total_cmp(&sharp(a)))
        .then(sizes[b].cmp(&sizes[a]))
        // Then the plainer name ("IMG_1.nef" before "IMG_1-2.nef").
        .then(name_len(a).cmp(&name_len(b)))
        .then(a.cmp(&b))
}

/// 64-bit difference hash: a 9×8 greyscale copy, each bit whether a pixel
/// is brighter than its right neighbour.
pub(crate) fn dhash(grey: &image::GrayImage) -> u64 {
    let small = image::imageops::resize(grey, 9, 8, image::imageops::FilterType::Triangle);
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            h <<= 1;
            h |= u64::from(small.get_pixel(x, y)[0] > small.get_pixel(x + 1, y)[0]);
        }
    }
    h
}

/// The spread (variance) of a 3×3 Laplacian over a copy at most 256 pixels
/// wide: blur and missed focus lower it. Only for comparing photos of one
/// scene.
pub fn sharpness(grey: &image::GrayImage) -> f32 {
    let (w, h) = grey.dimensions();
    let k = (256.0 / w.max(h) as f32).min(1.0);
    let small = image::imageops::resize(
        grey,
        ((w as f32 * k) as u32).max(3),
        ((h as f32 * k) as u32).max(3),
        image::imageops::FilterType::Triangle,
    );
    let (w, h) = small.dimensions();
    let at = |x: u32, y: u32| f32::from(small.get_pixel(x, y)[0]) / 255.0;
    let (mut sum, mut sum2, mut n) = (0.0f64, 0.0f64, 0.0f64);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let l = 4.0 * at(x, y) - at(x - 1, y) - at(x + 1, y) - at(x, y - 1) - at(x, y + 1);
            sum += f64::from(l);
            sum2 += f64::from(l * l);
            n += 1.0;
        }
    }
    if n == 0.0 {
        return 0.0;
    }
    (sum2 / n - (sum / n).powi(2)) as f32
}

/// The variance of the grey values, 0 to 1 (0 for a flat picture).
pub(crate) fn grey_variance(grey: &image::GrayImage) -> f32 {
    let n = f64::from(grey.width()) * f64::from(grey.height());
    if n == 0.0 {
        return 0.0;
    }
    let (mut sum, mut sum2) = (0.0f64, 0.0f64);
    for p in grey.pixels() {
        let v = f64::from(p[0]) / 255.0;
        sum += v;
        sum2 += v * v;
    }
    (sum2 / n - (sum / n).powi(2)).max(0.0) as f32
}

/// Measured, and too flat for its fingerprint to mean anything. Unknown
/// (kept from before this was measured) counts as not blank.
fn blank(p: &Print) -> bool {
    p.variance.is_some_and(|v| v < MIN_SIMILAR_VARIANCE)
}

/// The fingerprint of a frame that is only a smooth gradient (sky, a wall
/// with vignetting): each of its 8 rows is about the same, whatever the photo.
fn plain(dhash: u64) -> bool {
    let differ: u32 = (0..8)
        .map(|column| {
            let ones = (dhash >> column & 0x0101_0101_0101_0101).count_ones();
            ones.min(8 - ones)
        })
        .sum();
    differ <= PLAIN_BITS
}

/// Whether two pictures' grey values spread about the same (not, when it was
/// never measured).
fn same_spread(a: &Print, b: &Print) -> bool {
    let both = a.variance.zip(b.variance);
    both.is_some_and(|(x, y)| (x - y).abs() <= SAME_SPREAD * x.max(y))
}

/// A JPEG (such as a cached thumbnail) as a picture.
pub fn decode_jpeg(bytes: &[u8]) -> Option<image::RgbImage> {
    amb_engine::guarded("picture", || {
        image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
            .map_err(|e| amb_engine::Error::Decode(e.to_string()))
    })
    .ok()
    .map(|i| i.into_rgb8())
}

/// Bytes read from each end of a file for its quick hash.
const QUICK_HASH_BYTES: u64 = 64 * 1024;

/// SHA-256 of a file's first and last `QUICK_HASH_BYTES`: enough to tell
/// raws of one size apart without reading them whole.
fn quick_hash(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut hasher = Sha256::new();
    let mut buf = Vec::new();
    f.by_ref()
        .take(QUICK_HASH_BYTES)
        .read_to_end(&mut buf)
        .ok()?;
    hasher.update(&buf);
    if len > QUICK_HASH_BYTES {
        buf.clear();
        f.seek(SeekFrom::Start(
            (len - QUICK_HASH_BYTES).max(QUICK_HASH_BYTES),
        ))
        .ok()?;
        f.read_to_end(&mut buf).ok()?;
        hasher.update(&buf);
    }
    Some(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn file_sha256(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hex(&hasher.finalize()))
}

/// Disjoint sets (union-find).
struct Sets(Vec<usize>);

impl Sets {
    fn new(n: usize) -> Sets {
        Sets((0..n).collect())
    }

    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        if a != b {
            self.0[a.max(b)] = a.min(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Shot;

    fn record(captured: &str, rating: u8) -> Record {
        let mut r = Record {
            shot: Shot {
                captured: Some(captured.into()),
                camera: Some("Z 6".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        r.info.rating = Some(rating).filter(|&r| r > 0);
        r
    }

    fn print(sha: Option<&str>, dhash: u64, sharp: f32) -> Print {
        Print {
            sha256: sha.map(str::to_string),
            dhash: Some(dhash),
            sharpness: Some(sharp),
            variance: Some(0.05),
            quick: None,
        }
    }

    #[test]
    fn groups_same_files_alike_pictures_and_bursts() {
        let photos: Vec<PathBuf> = ["a", "a-copy", "b", "b-small", "c1", "c2", "c3", "lone"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let records = vec![
            record("2026-07-01 10:00:00", 0),
            record("2026-07-01 10:00:00", 3),
            record("2026-07-02 09:00:00", 0),
            record("2026-07-05 12:00:00", 0),
            record("2026-07-03 15:00:00", 0),
            record("2026-07-03 15:00:01", 0),
            record("2026-07-03 15:00:02", 0),
            record("2026-07-04 08:00:00", 0),
        ];
        let prints = vec![
            print(Some("aa"), 0x00ff, 0.5),
            print(Some("aa"), 0x00ff, 0.5),
            print(None, 0xf0f0_f0f0, 0.5),
            print(None, 0xf0f0_f0f3, 0.4),
            print(None, 0x1111_0000_0000, 0.2),
            print(None, 0x2222_0000_0000_0000, 0.9),
            print(None, 0x4444_0000_0000, 0.5),
            print(None, 0x0f0f_0f0f_0f0f_0f0f, 0.5),
        ];
        let sizes = vec![10, 10, 20, 5, 30, 31, 32, 40];
        let groups = group(&photos, &records, &prints, &sizes, Options::default());
        let names = |g: &Group| {
            g.photos
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(groups.len(), 3, "{groups:?}");
        assert_eq!(groups[0].kind, Kind::Same);
        // The rated copy is the better one.
        assert_eq!(names(&groups[0]), ["a-copy", "a"]);
        assert_eq!(groups[1].kind, Kind::Similar);
        // Equal otherwise: the sharper, then the larger file.
        assert_eq!(names(&groups[1]), ["b", "b-small"]);
        assert_eq!(groups[2].kind, Kind::Burst);
        assert_eq!(
            names(&groups[2])[0],
            "c2",
            "the sharpest of the burst first"
        );
        // Bursts off, alike pictures off: only the same files.
        let strict = group(
            &photos,
            &records,
            &prints,
            &sizes,
            Options {
                burst_seconds: 0.0,
                max_bits: 0,
                stop: None,
            },
        );
        assert_eq!(strict.len(), 1);
    }

    #[test]
    fn two_cameras_shooting_together_make_two_bursts() {
        let photos: Vec<PathBuf> = ["a1", "b1", "a2", "b2"].iter().map(PathBuf::from).collect();
        let mut records = vec![
            record("2026-07-01 10:00:00", 0),
            record("2026-07-01 10:00:01", 0),
            record("2026-07-01 10:00:02", 0),
            record("2026-07-01 10:00:03", 0),
        ];
        for i in [1, 3] {
            records[i].shot.camera = Some("Z 8".into());
        }
        let prints: Vec<Print> = (0..4)
            .map(|i| print(None, 0x1111_u64 << (i * 16), 0.5))
            .collect();
        let groups = group(&photos, &records, &prints, &[1; 4], Options::default());
        let mut names: Vec<Vec<String>> = groups
            .iter()
            .map(|g| {
                let mut v: Vec<String> = g.photos.iter().map(|p| p.display().to_string()).collect();
                v.sort();
                v
            })
            .collect();
        names.sort();
        assert_eq!(names, [["a1", "a2"], ["b1", "b2"]], "{groups:?}");
    }

    #[test]
    fn blank_frames_and_far_apart_photos_are_not_similar() {
        let photos: Vec<PathBuf> = ["x/flat1", "y/flat2", "x/a", "y/b", "x/c", "x/d"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let mut records = vec![
            record("2026-05-01 10:00:00", 0),
            record("2026-06-01 10:00:00", 0),
            record("2025-07-01 10:00:00", 0),
            record("2026-07-01 10:00:00", 0),
            record("2025-07-01 10:00:00", 0),
            record("2026-07-03 10:00:00", 0),
        ];
        // c and d: a year apart but in one folder; a and b: other folders.
        records[4].shot.camera = Some("other".into());
        let mut prints: Vec<Print> = (0..6).map(|_| print(None, 0xf0f0, 0.5)).collect();
        prints[0] = Print {
            variance: Some(0.0),
            ..print(None, 0, 0.0)
        };
        prints[1] = Print {
            variance: Some(0.0),
            ..print(None, 0, 0.0)
        };
        let groups = group(&photos, &records, &prints, &[1; 6], Options::default());
        let names: Vec<Vec<String>> = groups
            .iter()
            .map(|g| g.photos.iter().map(|p| p.display().to_string()).collect())
            .collect();
        // The flat pair is no group; a/b a year and a folder apart aren't
        // either; c/d are (one folder), and so is a with c and d.
        assert!(
            !names.iter().any(|g| g.iter().any(|n| n.contains("flat"))),
            "{names:?}"
        );
        assert!(
            !names.iter().any(|g| g.contains(&"y/b".to_string())),
            "{names:?}"
        );
        assert_eq!(names.len(), 1, "{names:?}");
    }

    #[test]
    fn variance_tells_blank_from_a_chart() {
        let flat = image::GrayImage::from_pixel(64, 64, image::Luma([128]));
        assert!(grey_variance(&flat) < MIN_SIMILAR_VARIANCE);
        let chart = image::GrayImage::from_fn(60, 40, |x, y| {
            let c = amb_testkit::patterns::COLORCHECKER_SRGB8[((y / 10) * 6 + x / 10) as usize];
            image::Luma([((u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2])) / 3) as u8])
        });
        assert!(
            grey_variance(&chart) > 10.0 * MIN_SIMILAR_VARIANCE,
            "{}",
            grey_variance(&chart)
        );
    }

    #[test]
    fn same_size_files_with_different_ends_are_not_read_whole() {
        let dir = std::env::temp_dir().join(format!("amb-dup-quick-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, tail: u8| {
            let mut bytes = vec![7u8; 300 * 1024];
            *bytes.last_mut().unwrap() = tail;
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        let photos = vec![make("a.nef", 1), make("b.nef", 2), make("c.nef", 1)];
        let catalog = Catalog::in_memory();
        let groups = find(&catalog, &photos, Options::default(), &|_| None, &|_, _| {});
        let prints = catalog.prints(&photos);
        let _ = std::fs::remove_dir_all(&dir);
        let prints: Vec<Print> = prints.into_iter().map(Option::unwrap).collect();
        assert!(prints.iter().all(|p| p.quick.is_some()));
        assert!(prints[1].sha256.is_none(), "b has no twin: not read whole");
        assert!(prints[0].sha256.is_some() && prints[0].sha256 == prints[2].sha256);
        let same: Vec<&Group> = groups.iter().filter(|g| g.kind == Kind::Same).collect();
        assert_eq!(same.len(), 1);
        assert_eq!(same[0].photos.len(), 2);
    }

    #[test]
    fn fingerprints_see_alike_pictures() {
        let img = image::GrayImage::from_fn(200, 150, |x, y| {
            image::Luma([((x * 7 + y * 3) % 256) as u8])
        });
        let smaller = image::imageops::resize(&img, 100, 75, image::imageops::FilterType::Triangle);
        assert!((dhash(&img) ^ dhash(&smaller)).count_ones() <= 4);
        let other = image::GrayImage::from_fn(200, 150, |x, y| {
            image::Luma([((x * 3 + y * 11) % 256) as u8])
        });
        assert!((dhash(&img) ^ dhash(&other)).count_ones() > 12);
        let blurred = image::imageops::blur(&img, 3.0);
        assert!(sharpness(&img) > sharpness(&blurred));
    }

    /// `cargo test -p amb-library bench_ -- --ignored --nocapture`
    #[test]
    #[ignore = "timing, not a check"]
    fn bench_group_100k() {
        let n: usize = std::env::var("AMB_BENCH_N")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100_000);
        let photos: Vec<PathBuf> = (0..n)
            .map(|i| PathBuf::from(format!("d{}/img{i}.nef", i / 500)))
            .collect();
        // Bursts of five, a second apart, then half a minute.
        let records: Vec<Record> = (0..n)
            .map(|i| {
                let s = (i / 5) * 35 + (i % 5);
                record(
                    &format!(
                        "2026-01-{:02} {:02}:{:02}:{:02}",
                        1 + s / 86_400 % 28,
                        s / 3600 % 24,
                        s / 60 % 60,
                        s % 60
                    ),
                    0,
                )
            })
            .collect();
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let prints: Vec<Print> = (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                Print {
                    dhash: Some(x),
                    sharpness: Some(0.5),
                    ..Default::default()
                }
            })
            .collect();
        let sizes = vec![10; n];
        let t = std::time::Instant::now();
        let groups = group(&photos, &records, &prints, &sizes, Options::default());
        eprintln!(
            "group {n} photos: {:?}, {} groups",
            t.elapsed(),
            groups.len()
        );
    }

    #[test]
    #[ignore = "timing, not a check"]
    fn bench_find_2000_same_size_files() {
        let dir = std::env::temp_dir().join(format!("amb-bench-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photos: Vec<PathBuf> = (0..2000)
            .map(|i| {
                let mut bytes = vec![7u8; 600 * 1024];
                let tail = bytes.len() - 8;
                bytes[tail..].copy_from_slice(&(i as u64).to_le_bytes());
                let p = dir.join(format!("img{i}.nef"));
                std::fs::write(&p, bytes).unwrap();
                p
            })
            .collect();
        let catalog = Catalog::in_memory();
        let t = std::time::Instant::now();
        let groups = find(&catalog, &photos, Options::default(), &|_| None, &|_, _| {});
        eprintln!(
            "find 2000 same-size files: {:?}, {} groups",
            t.elapsed(),
            groups.len()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Z1-52 (review 4): a plain frame with a smooth gradient (sky, a wall
    /// with vignetting) spreads well past `MIN_SIMILAR_VARIANCE`, and its
    /// fingerprint is the same as every other such frame's. In one folder
    /// (a phone's camera roll, a folder a year) frames months apart were
    /// one "similar" group.
    #[test]
    fn plain_frames_months_apart_in_one_folder_are_not_similar() {
        let sky = |top: u32, bottom: u32| {
            image::GrayImage::from_fn(256, 170, |_, y| {
                image::Luma([(top + (bottom - top) * y / 169) as u8])
            })
        };
        let wall = |level: f32| {
            image::GrayImage::from_fn(256, 170, |x, y| {
                let (dx, dy) = (x as f32 / 255.0 - 0.5, y as f32 / 169.0 - 0.5);
                image::Luma([(level * (1.0 - 0.8 * (dx * dx + dy * dy))) as u8])
            })
        };
        let pictures = [sky(120, 200), sky(160, 230), wall(220.0), wall(180.0)];
        let photos: Vec<PathBuf> = ["roll/sky1", "roll/sky2", "roll/wall1", "roll/wall2"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let records = vec![
            record("2026-01-05 10:00:00", 0),
            record("2026-03-10 10:00:00", 0),
            record("2026-06-01 10:00:00", 0),
            record("2026-09-20 10:00:00", 0),
        ];
        let prints: Vec<Print> = pictures
            .iter()
            .map(|g| Print {
                dhash: Some(dhash(g)),
                sharpness: Some(sharpness(g)),
                variance: Some(grey_variance(g)),
                ..Default::default()
            })
            .collect();
        assert!(prints.iter().all(|p| !blank(p)), "{prints:?}");
        let groups = group(&photos, &records, &prints, &[1; 4], Options::default());
        assert!(groups.is_empty(), "{groups:?}");
        // Taken minutes apart they still are: one scene, shot twice.
        let same_day = vec![
            record("2026-01-05 10:00:00", 0),
            record("2026-01-05 10:05:00", 0),
        ];
        let groups = group(
            &photos[..2],
            &same_day,
            &prints[..2],
            &[1; 2],
            Options::default(),
        );
        assert_eq!(groups.len(), 1, "{groups:?}");
        // A re-save that lost its date is still the same picture; another
        // sky without one isn't.
        let undated = Record {
            shot: Default::default(),
            ..record("2026-01-05 10:00:00", 0)
        };
        let small = image::imageops::thumbnail(&pictures[0], 128, 85);
        let resaved = Print {
            dhash: Some(dhash(&small)),
            sharpness: Some(sharpness(&small)),
            variance: Some(grey_variance(&small)),
            ..Default::default()
        };
        let three = [prints[0].clone(), resaved, prints[1].clone()];
        for first in [&records[0], &undated] {
            let records = [first.clone(), undated.clone(), undated.clone()];
            let groups = group(&photos[..3], &records, &three, &[1; 3], Options::default());
            assert_eq!(groups.len(), 1, "{groups:?}");
            assert_eq!(groups[0].photos.len(), 2, "{groups:?}");
        }
        // A picture with things in it isn't plain.
        let chart = image::GrayImage::from_fn(60, 40, |x, y| {
            let c = amb_testkit::patterns::COLORCHECKER_SRGB8[((y / 10) * 6 + x / 10) as usize];
            image::Luma([((u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2])) / 3) as u8])
        });
        assert!(!plain(dhash(&chart)));
    }
}
