// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean up: the photos you may not want, each with why. Copies of the
//! same file and alike pictures (all but the best of each group), the
//! weaker frames of each burst (by focus and open eyes), blurry photos,
//! closed eyes, photos nearly black or blown out, and the ones already
//! rejected. Photos you picked or rated are left out: you chose them.
//!
//! It only finds them; moving them to the trash (or rejecting them) is
//! the caller's, after someone has looked.

use crate::burst::{self, Look};
use amb_library::catalog::Catalog;
use amb_library::duplicates::{self, Kind, Thumb};
use amb_protocol::sidecar::Flag;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Which tests to run.
#[derive(Debug, Clone, Copy)]
pub struct Options<'a> {
    /// Copies of the same file, and alike pictures (fingerprints that
    /// differ in at most `alike_bits` of 64; 0: same files only).
    pub duplicates: bool,
    pub alike_bits: u32,
    /// Photos this close in time (seconds) are a burst; 0 leaves bursts out.
    pub burst_seconds: f64,
    pub blurry: bool,
    pub eyes: bool,
    /// Nearly black, or mostly blown out.
    pub exposure: bool,
    pub rejected: bool,
    /// Set from outside to give up (checked for each photo): `find` then
    /// returns nothing.
    pub stop: Option<&'a AtomicBool>,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Options {
            duplicates: true,
            alike_bits: duplicates::Options::default().max_bits,
            burst_seconds: BURST_SECONDS,
            blurry: true,
            eyes: true,
            exposure: true,
            rejected: true,
            stop: None,
        }
    }
}

/// Why a photo may go.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Reason {
    /// A copy of the same file as `keep`.
    Same {
        keep: PathBuf,
    },
    /// Alike `keep`, which is sharper.
    Alike {
        keep: PathBuf,
    },
    /// A weaker frame of the burst `keep` is the best of; `note` says how.
    Burst {
        keep: PathBuf,
        note: String,
    },
    Blurry,
    Eyes,
    Dark,
    Bright,
    Rejected,
}

impl Reason {
    /// In a few words, for people.
    pub fn text(&self) -> String {
        match self {
            Reason::Same { .. } => "a copy of the same file".into(),
            Reason::Alike { .. } => "alike a sharper photo".into(),
            Reason::Burst { note, .. } if note.is_empty() => "not the best of its burst".into(),
            Reason::Burst { note, .. } => format!("not the best of its burst ({note})"),
            Reason::Blurry => "blurry".into(),
            Reason::Eyes => "eyes closed".into(),
            Reason::Dark => "nearly black".into(),
            Reason::Bright => "blown out".into(),
            Reason::Rejected => "rejected".into(),
        }
    }

    /// The photo kept instead, for duplicates and bursts.
    pub fn keep(&self) -> Option<&Path> {
        match self {
            Reason::Same { keep } | Reason::Alike { keep } | Reason::Burst { keep, .. } => {
                Some(keep)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suspect {
    pub path: PathBuf,
    pub reasons: Vec<Reason>,
}

/// A photo blurrier than this share of the shoot's middle sharpness is
/// blurry (with enough photos to tell what the middle is).
const SOFT_SHARE: f32 = 0.25;
const SHOOT: usize = 6;
/// Below this sharpness (the variance of the Laplacian of a 1280-pixel
/// preview, at its sharpest part) a photo is blurry whatever the rest.
const BLURRY: f32 = 3.0e-4;
/// A channel value below this counts as black.
const DARK_LEVEL: u8 = 16;
/// A channel value above this counts as blown out.
const BRIGHT_LEVEL: u8 = 245;
/// Share of black pixels that makes a frame dark.
const DARK_SHARE: f32 = 0.9;
/// Share of blown-out pixels that makes a frame bright (lower: a blown sky still has some detail).
const BRIGHT_SHARE: f32 = 0.6;
/// Photos taken this many seconds apart or less are one burst.
const BURST_SECONDS: f64 = 2.0;
/// Eyes less open than this (0–1) look closed in a photo on its own; in a
/// burst the frames are compared instead.
const CLOSED: f32 = 0.3;

/// How a photo looks, for the tests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    pub look: Look,
    /// Share of pixels nearly black (all channels under 16) and nearly
    /// white (all over 245).
    pub black: f32,
    pub white: f32,
}

/// Look at `rgb` (an upright preview about 1280 pixels across).
pub fn see(rgb: &image::RgbImage) -> Seen {
    let n = (rgb.width() * rgb.height()).max(1) as f32;
    let (mut black, mut white) = (0usize, 0usize);
    for p in rgb.pixels() {
        if p.0.iter().all(|&v| v < DARK_LEVEL) {
            black += 1;
        } else if p.0.iter().all(|&v| v > BRIGHT_LEVEL) {
            white += 1;
        }
    }
    Seen {
        look: burst::look(rgb),
        black: black as f32 / n,
        white: white as f32 / n,
    }
}

/// The photos among `photos` that may go, in the order given. `small` is a
/// thumbnail (256 pixels is plenty) and `big` a preview about 1280 pixels
/// across; `progress(done, total)` is called as photos are looked at.
pub fn find(
    cat: &Catalog,
    photos: &[PathBuf],
    options: Options,
    small: Thumb,
    big: &(dyn Fn(&Path) -> Option<image::RgbImage> + Sync),
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Vec<Suspect> {
    let records = cat.records(photos);
    // Photos picked or rated were chosen; leave them be.
    let chosen = |i: usize| {
        let info = &records[i].info;
        info.flag == Some(Flag::Pick) || info.rating.is_some_and(|r| r > 0)
    };
    let mut reasons: HashMap<&Path, Vec<Reason>> = HashMap::new();
    let groups = if options.duplicates || options.burst_seconds > 0.0 {
        let find = duplicates::Options {
            burst_seconds: options.burst_seconds.max(0.0),
            max_bits: if options.duplicates {
                options.alike_bits.min(20)
            } else {
                0
            },
            stop: options.stop,
        };
        duplicates::find(cat, photos, find, small, &|_, _| {})
            .into_iter()
            .filter(|g| options.duplicates || g.kind == Kind::Burst)
            .filter(|g| options.burst_seconds > 0.0 || g.kind != Kind::Burst)
            .collect()
    } else {
        Vec::new()
    };
    // Looking takes the time: only when a test needs it.
    let looking = options.blurry
        || options.eyes
        || options.exposure
        || groups.iter().any(|g| g.kind == Kind::Burst);
    let done = AtomicUsize::new(0);
    let stopped = || options.stop.is_some_and(|s| s.load(Ordering::Relaxed));
    let seen: Vec<Option<Seen>> = if looking {
        photos
            .par_iter()
            .map(|p| {
                if stopped() {
                    return None;
                }
                let s = big(p).map(|img| see(&img));
                progress(done.fetch_add(1, Ordering::Relaxed) + 1, photos.len());
                s
            })
            .collect()
    } else {
        vec![None; photos.len()]
    };
    if stopped() {
        return Vec::new();
    }
    let index: HashMap<&Path, usize> = photos
        .iter()
        .enumerate()
        .map(|(i, p)| (p.as_path(), i))
        .collect();
    let mut in_burst = vec![false; photos.len()];
    for g in &groups {
        let at: Vec<usize> = g
            .photos
            .iter()
            .filter_map(|p| index.get(p.as_path()).copied())
            .collect();
        match g.kind {
            Kind::Same | Kind::Similar => {
                let keep = g.photos[0].clone();
                for p in &g.photos[1..] {
                    reasons.entry(p).or_default().push(if g.kind == Kind::Same {
                        Reason::Same { keep: keep.clone() }
                    } else {
                        Reason::Alike { keep: keep.clone() }
                    });
                }
            }
            Kind::Burst => {
                // A frame that could not be looked at is not ranked, so it is
                // never offered for the trash on a guess.
                for &i in &at {
                    in_burst[i] = true;
                }
                let at: Vec<usize> = at.into_iter().filter(|&i| seen[i].is_some()).collect();
                if at.len() < 2 {
                    continue;
                }
                let looks: Vec<Look> = at.iter().filter_map(|&i| seen[i].map(|s| s.look)).collect();
                let ranked = burst::rank(&looks);
                let keep = photos[at[ranked[0].index]].clone();
                for r in &ranked[1..] {
                    reasons
                        .entry(&photos[at[r.index]])
                        .or_default()
                        .push(Reason::Burst {
                            keep: keep.clone(),
                            note: r.note.clone(),
                        });
                }
            }
        }
    }
    // The middle sharpness of each shoot, for "blurrier than the rest": a
    // year of photos has no one middle, as scenes differ in contrast.
    let middles = shoot_middles(&records, &seen);
    for (i, s) in seen.iter().enumerate() {
        let Some(s) = s else { continue };
        let mine = reasons.entry(&photos[i]).or_default();
        // A black or white frame has nothing to be sharp; that is said instead.
        let (dark, bright) = (s.black > DARK_SHARE, s.white > BRIGHT_SHARE);
        if options.exposure && dark {
            mine.push(Reason::Dark);
        } else if options.exposure && bright {
            mine.push(Reason::Bright);
        }
        let soft =
            s.look.sharp < BLURRY || middles[i].is_some_and(|m| s.look.sharp < m * SOFT_SHARE);
        if options.blurry && soft && !dark && !bright {
            mine.push(Reason::Blurry);
        }
        if options.eyes && !in_burst[i] && s.look.eyes.is_some_and(|e| e < CLOSED) {
            mine.push(Reason::Eyes);
        }
    }
    photos
        .iter()
        .enumerate()
        .filter(|&(i, _)| !chosen(i))
        .filter_map(|(i, p)| {
            let mut why = reasons.remove(p.as_path()).unwrap_or_default();
            if options.rejected && records[i].info.flag == Some(Flag::Reject) {
                why.push(Reason::Rejected);
            }
            (!why.is_empty()).then(|| Suspect {
                path: p.clone(),
                reasons: why,
            })
        })
        .collect()
}

/// Photos more than this many seconds apart are different shoots (3 hours).
const SHOOT_GAP: i64 = 3 * 3600;

/// For each photo, the median sharpness of its shoot (`None`: too few photos
/// in it, or it was not looked at). Photos are split on a capture-time gap
/// over [`SHOOT_GAP`]; those with no capture time form one group.
fn shoot_middles(
    records: &[amb_library::catalog::Record],
    seen: &[Option<Seen>],
) -> Vec<Option<f32>> {
    let time = |i: usize| {
        records[i]
            .shot
            .captured
            .as_deref()
            .and_then(amb_library::gpx::local_seconds)
    };
    let mut order: Vec<usize> = (0..seen.len()).filter(|&i| seen[i].is_some()).collect();
    order.sort_by_key(|&i| (time(i).is_none(), time(i), i));
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut last: Option<i64> = None;
    for i in order {
        let t = time(i);
        let same = match (last, t) {
            (Some(a), Some(b)) => b - a <= SHOOT_GAP,
            (None, None) => !groups.is_empty(),
            _ => false,
        };
        if same {
            groups.last_mut().expect("a group is open").push(i);
        } else {
            groups.push(vec![i]);
        }
        last = t;
    }
    let mut middles = vec![None; seen.len()];
    for g in groups.iter().filter(|g| g.len() >= SHOOT) {
        let mut sharps: Vec<f32> = g
            .iter()
            .filter_map(|&i| seen[i])
            .map(|s| s.look.sharp)
            .collect();
        sharps.sort_by(f32::total_cmp);
        let middle = sharps[sharps.len() / 2];
        for &i in g {
            middles[i] = Some(middle);
        }
    }
    middles
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checks(w: u32, h: u32, size: u32) -> image::RgbImage {
        image::RgbImage::from_fn(w, h, |x, y| {
            let v = if (x / size + y / size) % 2 == 0 {
                210
            } else {
                40
            };
            image::Rgb([v, v, v / 2])
        })
    }

    #[test]
    fn black_and_white_frames_are_seen() {
        let black = image::RgbImage::from_pixel(64, 48, image::Rgb([3, 4, 2]));
        let white = image::RgbImage::from_pixel(64, 48, image::Rgb([255, 252, 250]));
        assert!(see(&black).black > 0.99);
        assert!(see(&white).white > 0.99);
        let fine = see(&checks(64, 48, 4));
        assert_eq!((fine.black, fine.white), (0.0, 0.0));
    }

    #[test]
    fn finds_the_blurry_dark_and_rejected_and_leaves_the_chosen() {
        let dir = std::env::temp_dir().join(format!("amb-cleanup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cat = Catalog::in_memory();
        let names = [
            "a", "b", "c", "d", "e", "f", "soft", "dark", "rejected", "picked",
        ];
        let photos: Vec<PathBuf> = names.iter().map(|n| dir.join(format!("{n}.jpg"))).collect();
        let pictures: HashMap<PathBuf, image::RgbImage> = photos
            .iter()
            .zip(names)
            .enumerate()
            .map(|(i, (p, n))| {
                // Each a different pattern, so none are alike.
                let sharp = checks(320, 200, 3 + i as u32);
                let img = match n {
                    "soft" => image::imageops::blur(&sharp, 6.0),
                    "dark" => image::RgbImage::from_pixel(320, 200, image::Rgb([2, 2, 2])),
                    _ => sharp,
                };
                img.save(p).unwrap();
                (p.clone(), img)
            })
            .collect();
        let flag = |n: &str, f: Flag| {
            let p = dir.join(format!("{n}.jpg"));
            let mut info = amb_library::catalog::read(&p).info;
            info.flag = Some(f);
            let text = amb_protocol::sidecar::with_info(None, &info).unwrap();
            amb_protocol::sidecar::write_atomic(&amb_engine::sidecar_path(&p), &text).unwrap();
        };
        flag("rejected", Flag::Reject);
        flag("picked", Flag::Pick);
        let options = Options {
            duplicates: false,
            burst_seconds: 0.0,
            ..Options::default()
        };
        let got = find(
            &cat,
            &photos,
            options,
            &|_| None,
            &|p| pictures.get(p).cloned(),
            &|_, _| {},
        );
        let why: HashMap<String, Vec<Reason>> = got
            .into_iter()
            .map(|s| {
                (
                    s.path.file_stem().unwrap().to_string_lossy().into_owned(),
                    s.reasons,
                )
            })
            .collect();
        assert_eq!(why.get("soft"), Some(&vec![Reason::Blurry]), "{why:?}");
        assert_eq!(why.get("dark"), Some(&vec![Reason::Dark]), "{why:?}");
        assert_eq!(
            why.get("rejected"),
            Some(&vec![Reason::Rejected]),
            "{why:?}"
        );
        assert!(
            !why.contains_key("picked") && !why.contains_key("a"),
            "{why:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blurry_is_measured_inside_each_shoot() {
        let rec = |t: &str| amb_library::catalog::Record {
            shot: amb_library::catalog::Shot {
                captured: Some(t.into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let see_sharp = |sharp: f32| {
            Some(Seen {
                look: Look {
                    sharp,
                    eyes: None,
                    faces: 0,
                },
                black: 0.0,
                white: 0.0,
            })
        };
        // A sharp morning shoot and a foggy evening one, a day apart.
        let mut records = Vec::new();
        let mut seen = Vec::new();
        for i in 0..6 {
            records.push(rec(&format!("2024-05-01 09:0{i}:00")));
            seen.push(see_sharp(1.0));
        }
        for i in 0..6 {
            records.push(rec(&format!("2024-05-02 20:0{i}:00")));
            seen.push(see_sharp(0.1));
        }
        let m = shoot_middles(&records, &seen);
        assert_eq!((m[0], m[11]), (Some(1.0), Some(0.1)));
        // Too few in a shoot: no middle.
        let m = shoot_middles(&records[..8], &seen[..8]);
        assert_eq!((m[0], m[7]), (Some(1.0), None));
    }

    /// Run with AMB_CLEANUP_CAL=photo.jpg to see a real photo's numbers.
    #[test]
    fn calibrate() {
        let Ok(p) = std::env::var("AMB_CLEANUP_CAL") else {
            return;
        };
        let img = image::open(p).unwrap().to_rgb8();
        for sigma in [0.0, 1.0, 2.0, 4.0] {
            let b = if sigma > 0.0 {
                image::imageops::blur(&img, sigma)
            } else {
                img.clone()
            };
            eprintln!("blur {sigma}: {:?}", see(&b));
        }
    }

    #[test]
    fn a_stopped_search_looks_at_nothing_and_finds_nothing() {
        let cat = Catalog::in_memory();
        let photos: Vec<PathBuf> = (0..20)
            .map(|i| PathBuf::from(format!("/none/{i}.jpg")))
            .collect();
        let looked = AtomicUsize::new(0);
        let big = |_: &Path| {
            looked.fetch_add(1, Ordering::Relaxed);
            Some(checks(64, 48, 4))
        };
        let stop = AtomicBool::new(true);
        let options = Options {
            stop: Some(&stop),
            ..Default::default()
        };
        let found = find(&cat, &photos, options, &|_| None, &big, &|_, _| {});
        assert!(found.is_empty());
        assert_eq!(looked.load(Ordering::Relaxed), 0);
        // Not stopped, the same search looks at every photo.
        stop.store(false, Ordering::Relaxed);
        find(&cat, &photos, options, &|_| None, &big, &|_, _| {});
        assert_eq!(looked.load(Ordering::Relaxed), 20);
    }
}
