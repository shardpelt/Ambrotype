// SPDX-License-Identifier: GPL-3.0-or-later
//! What the numbers suggest, in plain words: each note says the number it
//! comes from, so it can be checked, and nothing is guessed from outside
//! the photos (no lens database, no brands). Then challenges: the far side
//! of how someone shoots, and things next to it, to try for a week.

use super::kept;
use crate::catalog::Record;
use serde::Serialize;
use std::collections::BTreeMap;

/// One line of advice or a challenge.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    /// "summary", "lens", "light", "habit", "keepers", "gear" or "challenge".
    pub kind: &'static str,
    pub title: String,
    pub text: String,
}

fn note(kind: &'static str, title: impl Into<String>, text: impl Into<String>) -> Note {
    Note {
        kind,
        title: title.into(),
        text: text.into(),
    }
}

fn pct(n: usize, of: usize) -> u32 {
    (100.0 * n as f64 / of.max(1) as f64).round() as u32
}

fn f_number(v: f64) -> String {
    if v.fract().abs() < 0.05 {
        format!("f/{v:.0}")
    } else {
        format!("f/{v:.1}")
    }
}

/// Enough photos for a number to mean something.
const ENOUGH: usize = 20;

/// Lenses looked at for advice and gear, most used first.
const LENSES_SHOWN: usize = 4;

/// A zoom: its longest focal length is at least this many times its shortest.
const ZOOM_RATIO: f64 = 1.5;

/// "At an end" of a zoom: within this fraction of the shortest or longest used.
const AT_END: f64 = 0.05;

/// Share (percent) of a zoom's photos at one end for the lens note, and
/// the higher bar for suggesting other gear.
const LENS_END_SHARE: u32 = 30;
const GEAR_END_SHARE: u32 = 40;

/// Dark: ISO from which a photo counts, and the share (percent) of all photos
/// that makes it a habit.
const DARK_ISO: u32 = 3200;
const DARK_SHARE: u32 = 15;

/// Dark photos slower than this (s) are slow; at this f-number or wider the
/// lens is already open, and below [`FAST_SHARE`] percent of dark photos
/// there a faster lens is the first thing to try.
const SLOW_SHUTTER: f64 = 1.0 / 60.0;
const FAST_APERTURE: f64 = 2.0;
const FAST_SHARE: u32 = 30;

/// Share (percent) of photos slower than 1 over the focal length that is worth saying.
const SHAKE_SHARE: u32 = 10;

/// Hours counted as night: from 20:00 and before 06:00.
const NIGHT_FROM: u32 = 20;
const NIGHT_UNTIL: u32 = 6;

/// A share of night photos (percent) from which the summary says "often at night".
const NIGHT_OFTEN: u32 = 25;

/// The focal lengths (mm) a change of one step is felt at, for "next door".
const FOCAL_STEPS: &[f64] = &[14.0, 24.0, 35.0, 50.0, 85.0, 135.0, 200.0, 300.0];

/// Apertures a full stop apart, for "a stop either side".
const APERTURE_STEPS: &[f64] = &[1.4, 2.0, 2.8, 4.0, 5.6, 8.0, 11.0];

/// The steps one below and one above the one nearest `v` (on a log scale,
/// as stops are); at an end of the ladder there is only one side.
fn next_door(steps: &[f64], v: f64) -> (Option<f64>, Option<f64>) {
    let near = steps
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 / v).ln().abs().total_cmp(&(b.1 / v).ln().abs()))
        .map(|(i, _)| i);
    let Some(i) = near else { return (None, None) };
    (
        i.checked_sub(1).map(|j| steps[j]),
        steps.get(i + 1).copied(),
    )
}

/// Everything Insights says about a set of photos, in the order it is
/// shown. The editor and `amb insights` both take it from [`notes`], so
/// they can't differ.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Notes {
    pub summary: Option<Note>,
    pub advice: Vec<Note>,
    pub gear: Vec<Note>,
    pub challenges: Vec<Note>,
}

/// The summary, advice, gear and challenges for `records`.
pub fn notes(records: &[Record]) -> Notes {
    Notes {
        summary: summary(records),
        advice: advice(records),
        gear: gear(records),
        challenges: challenges(records),
    }
}

/// The middle value (the upper one for an even count).
fn median(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

/// The hour of day (0 to 23) of each photo that has a capture time.
fn hours(records: &[Record]) -> Vec<u32> {
    records
        .iter()
        .filter_map(|r| r.shot.captured.as_deref()?.get(11..13)?.parse().ok())
        .collect()
}

fn is_night(hour: u32) -> bool {
    !(NIGHT_UNTIL..NIGHT_FROM).contains(&hour)
}

#[derive(Clone, Copy, PartialEq)]
enum FocalBand {
    Wide,
    Normal,
    ShortTele,
    Long,
}

#[derive(Clone, Copy, PartialEq)]
enum ApertureBand {
    Open,
    Middle,
    Stopped,
}

/// Focal bands: where each starts (mm) and the word the summary uses.
const FOCAL_BANDS: &[(FocalBand, f64, &str)] = &[
    (FocalBand::Wide, 0.0, "wide"),
    (FocalBand::Normal, 28.0, "normal"),
    (FocalBand::ShortTele, 60.0, "short tele"),
    (FocalBand::Long, 135.0, "long"),
];

/// Aperture bands: where each starts (f-number) and its words. f/2.8 and
/// wider is open, so the middle starts just past it (the next third-stop
/// is f/3.2); f/8 and up is stopped down.
const APERTURE_BANDS: &[(ApertureBand, f64, &str)] = &[
    (ApertureBand::Open, 0.0, "wide open"),
    (ApertureBand::Middle, 3.0, "at middle apertures"),
    (ApertureBand::Stopped, 8.0, "stopped down"),
];

/// What a usual focal length and aperture say someone shoots.
const STYLES: &[(FocalBand, ApertureBand, &str)] = &[
    (
        FocalBand::Wide,
        ApertureBand::Open,
        "close-in, in the middle of things",
    ),
    (
        FocalBand::Wide,
        ApertureBand::Middle,
        "travel, streets and places",
    ),
    (
        FocalBand::Wide,
        ApertureBand::Stopped,
        "landscapes and buildings",
    ),
    (FocalBand::Normal, ApertureBand::Open, "people and moments"),
    (
        FocalBand::Normal,
        ApertureBand::Middle,
        "the street, everyday life",
    ),
    (
        FocalBand::Normal,
        ApertureBand::Stopped,
        "whole scenes, sharp front to back",
    ),
    (FocalBand::ShortTele, ApertureBand::Open, "portraits"),
    (
        FocalBand::ShortTele,
        ApertureBand::Middle,
        "portraits and details, from a step back",
    ),
    (
        FocalBand::ShortTele,
        ApertureBand::Stopped,
        "far-off scenes, flattened and sharp",
    ),
    (
        FocalBand::Long,
        ApertureBand::Open,
        "wildlife, sport or details from afar",
    ),
    (
        FocalBand::Long,
        ApertureBand::Middle,
        "wildlife, sport or details from afar",
    ),
    (
        FocalBand::Long,
        ApertureBand::Stopped,
        "wildlife, sport or details from afar",
    ),
];

/// The band a value falls in: the last whose start is at or below it.
fn band<T: Copy>(table: &[(T, f64, &'static str)], v: f64) -> Option<(T, &'static str)> {
    table
        .iter()
        .rev()
        .find(|(_, from, _)| v >= *from)
        .map(|(b, _, word)| (*b, *word))
}

/// One paragraph on what the medians say, with the numbers. Needs
/// [`ENOUGH`] photos that have both a focal length and an aperture.
pub fn summary(records: &[Record]) -> Option<Note> {
    let both: Vec<(f64, f64)> = records
        .iter()
        .filter_map(|r| Some((positive(r.shot.focal)?, positive(r.shot.aperture)?)))
        .collect();
    if both.len() < ENOUGH {
        return None;
    }
    let focal = median(both.iter().map(|b| b.0).collect())?;
    let aperture = median(both.iter().map(|b| b.1).collect())?;
    let (fb, fword) = band(FOCAL_BANDS, focal)?;
    let (ab, aword) = band(APERTURE_BANDS, aperture)?;
    let phrase = STYLES
        .iter()
        .find(|(f, a, _)| *f == fb && *a == ab)
        .map(|s| s.2)?;
    let hours = hours(records);
    let light = if hours.len() < ENOUGH {
        ""
    } else if pct(hours.iter().filter(|h| is_night(**h)).count(), hours.len()) >= NIGHT_OFTEN {
        ", often at night"
    } else {
        ", in daylight"
    };
    Some(note(
        "summary",
        "What the numbers say you shoot",
        format!(
            "Mostly {fword} (median {focal:.0} mm), {aword} ({}){light}: the numbers say {phrase}.",
            f_number(aperture)
        ),
    ))
}

/// Advice from the photos: lenses (wide open, zoom ends), light, habits
/// and where the keepers come from. The most telling first, at most eight.
pub fn advice(records: &[Record]) -> Vec<Note> {
    let mut out = Vec::new();
    for (lens, rs) in lens_groups(records).iter().take(LENSES_SHOWN) {
        out.extend(lens_notes(lens, rs));
    }
    out.extend(light_notes(records));
    out.extend(habit_notes(records));
    out.extend(keeper_notes(records));
    out.truncate(8);
    out
}

/// The most-used lenses (with [`ENOUGH`] photos each), biggest first.
fn lens_groups(records: &[Record]) -> Vec<(&str, Vec<&Record>)> {
    let mut lenses: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
    for r in records {
        if let Some(l) = r.shot.lens.as_deref() {
            lenses.entry(l).or_default().push(r);
        }
    }
    let mut by_size: Vec<_> = lenses
        .into_iter()
        .filter(|(_, v)| v.len() >= ENOUGH)
        .collect();
    by_size.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    by_size
}

/// How a zoom is used at its two ends: the shares (percent) of its photos
/// at the shortest and the longest focal length it was used at.
struct ZoomEnds {
    lo: f64,
    hi: f64,
    at_lo: u32,
    at_hi: u32,
}

fn zoom_ends(rs: &[&Record]) -> Option<ZoomEnds> {
    let focals: Vec<f64> = rs.iter().filter_map(|r| positive(r.shot.focal)).collect();
    if focals.len() < ENOUGH {
        return None;
    }
    let lo = focals.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = focals.iter().copied().fold(0.0, f64::max);
    // A zoom: used over a range.
    if lo <= 0.0 || hi / lo < ZOOM_RATIO {
        return None;
    }
    let at_lo = focals.iter().filter(|f| **f <= lo * (1.0 + AT_END)).count();
    let at_hi = focals.iter().filter(|f| **f >= hi * (1.0 - AT_END)).count();
    Some(ZoomEnds {
        lo,
        hi,
        at_lo: pct(at_lo, focals.len()),
        at_hi: pct(at_hi, focals.len()),
    })
}

/// An f-number or focal length, unless it is zero or less: adapted and
/// manual lenses write 0/1, which means "not known", not "f/0".
fn positive(v: Option<f64>) -> Option<f64> {
    v.filter(|v| *v > 0.0)
}

fn lens_notes(lens: &str, rs: &[&Record]) -> Vec<Note> {
    let mut out = Vec::new();
    let aps: Vec<f64> = rs
        .iter()
        .filter_map(|r| positive(r.shot.aperture))
        .collect();
    if aps.len() >= ENOUGH {
        // Its widest is the widest it was used at: a guess, but the photos'.
        let widest = aps.iter().copied().fold(f64::INFINITY, f64::min);
        let open = aps.iter().filter(|a| **a <= widest * 1.12).count();
        let share = pct(open, aps.len());
        if widest <= 2.0 && share < 15 {
            let stopped = aps.iter().filter(|a| **a >= widest * 1.9).count();
            out.push(note(
                "lens",
                format!("{lens}: rarely wide open"),
                format!(
                    "It opens to {}, but only {share} % of its {} photos are there; {} % are two stops down or more. A lighter, slower lens would take most of these.",
                    f_number(widest),
                    aps.len(),
                    pct(stopped, aps.len())
                ),
            ));
        } else if widest <= 2.8 && share >= 50 {
            out.push(note(
                "lens",
                format!("{lens}: you love it wide open"),
                format!(
                    "{share} % of its {} photos are at {}, its widest. It earns its place.",
                    aps.len(),
                    f_number(widest)
                ),
            ));
        }
    }
    if let Some(z) = zoom_ends(rs) {
        if z.at_lo >= LENS_END_SHARE {
            out.push(note(
                "lens",
                format!("{lens}: often at its widest"),
                format!(
                    "{} % of its photos are at {:.0} mm, the widest it goes. You'd likely use something wider.",
                    z.at_lo, z.lo
                ),
            ));
        }
        if z.at_hi >= LENS_END_SHARE {
            out.push(note(
                "lens",
                format!("{lens}: often at its longest"),
                format!(
                    "{} % of its photos are at {:.0} mm, the longest it goes. You'd likely use something longer.",
                    z.at_hi, z.hi
                ),
            ));
        }
    }
    out
}

/// Photos with both an ISO and a shutter speed: what light notes read.
fn light_known(records: &[Record]) -> Vec<&Record> {
    let known: Vec<&Record> = records
        .iter()
        .filter(|r| r.shot.iso.is_some() && r.shot.shutter.is_some())
        .collect();
    if known.len() < ENOUGH {
        return Vec::new();
    }
    known
}

/// How much is shot in the dark (percent): of all photos, and of those,
/// the shares slower than [`SLOW_SHUTTER`] and at [`FAST_APERTURE`] or wider.
struct Darkness {
    share: u32,
    slow: u32,
    fast: u32,
}

fn darkness(known: &[&Record]) -> Option<Darkness> {
    let dark: Vec<&&Record> = known
        .iter()
        .filter(|r| r.shot.iso >= Some(DARK_ISO))
        .collect();
    let share = pct(dark.len(), known.len());
    if known.is_empty() || share < DARK_SHARE {
        return None;
    }
    let slow = dark
        .iter()
        .filter(|r| r.shot.shutter.is_some_and(|s| s > SLOW_SHUTTER))
        .count();
    let fast = dark
        .iter()
        .filter(|r| positive(r.shot.aperture).is_some_and(|a| a <= FAST_APERTURE))
        .count();
    Some(Darkness {
        share,
        slow: pct(slow, dark.len()),
        fast: pct(fast, dark.len()),
    })
}

/// The share (percent) slower than one over the focal length: the old rule
/// for a steady hand. Only when it is [`SHAKE_SHARE`] or more.
fn shake(known: &[&Record]) -> Option<u32> {
    let risky = known
        .iter()
        .filter(|r| {
            matches!((r.shot.shutter, r.shot.focal), (Some(s), Some(f)) if f > 0.0 && s > 1.0 / f)
        })
        .count();
    Some(pct(risky, known.len())).filter(|p| *p >= SHAKE_SHARE)
}

fn light_notes(records: &[Record]) -> Vec<Note> {
    let mut out = Vec::new();
    let known = light_known(records);
    if let Some(d) = darkness(&known) {
        // A fast lens is the gear note's tip; here only the next step if
        // the lens is already open.
        let tip = if d.fast < FAST_SHARE {
            ""
        } else {
            " You already open up; a camera that's cleaner at high ISO, or a tripod, is the next step."
        };
        out.push(note(
            "light",
            "You shoot in the dark a lot",
            format!(
                "{} % of your photos are at ISO 3200 or more, and {} % of those slower than 1/60 s.{tip}",
                d.share, d.slow
            ),
        ));
    }
    if let Some(p) = shake(&known) {
        out.push(note(
            "light",
            "Watch for shake",
            format!(
                "{p} % of your photos are slower than 1 over the focal length (1/50 s at 50 mm), where a hand starts to shake. Check them at 100 %; stabilisation or a faster shutter helps."
            ),
        ));
    }
    out
}

/// Gear suggestions, each tied to a number from the photos: a faster lens
/// for dark scenes, a longer or wider zoom for one stuck at an end,
/// stabilisation for slow shutters. No brands, no product names.
pub fn gear(records: &[Record]) -> Vec<Note> {
    let mut out = Vec::new();
    let known = light_known(records);
    if let Some(d) = darkness(&known).filter(|d| d.fast < FAST_SHARE) {
        out.push(note(
            "gear",
            "A faster lens",
            format!(
                "{} % of your photos are at ISO 3200 or more, and only {} % of those at f/2 or wider. A faster lens would let the ISO come down.",
                d.share, d.fast
            ),
        ));
    }
    for (lens, rs) in lens_groups(records).iter().take(LENSES_SHOWN) {
        let Some(z) = zoom_ends(rs) else { continue };
        if z.at_hi >= GEAR_END_SHARE {
            out.push(note(
                "gear",
                "A longer lens",
                format!(
                    "{} % of your {lens} photos are at {:.0} mm, the longest it goes. Something longer would reach what you keep asking of it.",
                    z.at_hi, z.hi
                ),
            ));
        }
        if z.at_lo >= GEAR_END_SHARE {
            out.push(note(
                "gear",
                "A wider lens",
                format!(
                    "{} % of your {lens} photos are at {:.0} mm, the widest it goes. Something wider would fit what you keep asking of it.",
                    z.at_lo, z.lo
                ),
            ));
        }
    }
    if let Some(p) = shake(&known) {
        out.push(note(
            "gear",
            "Stabilisation",
            format!(
                "{p} % of your photos are slower than 1 over the focal length. Stabilisation, in the lens or the body, would give you those shutter speeds back."
            ),
        ));
    }
    out
}

fn habit_notes(records: &[Record]) -> Vec<Note> {
    let mut out = Vec::new();
    let tally = |key| super::tally(key, records);
    if let Some(t) = tally("focal") {
        let total: usize = t.bars.iter().map(|b| b.count).sum();
        if total >= ENOUGH {
            if let Some(top) = t.bars.iter().max_by_key(|b| b.count) {
                if pct(top.count, total) >= 40 {
                    out.push(note(
                        "habit",
                        format!("You see the world at {}", top.label),
                        format!(
                            "{} % of your photos with a focal length are at {}.",
                            pct(top.count, total),
                            top.label
                        ),
                    ));
                }
            }
        }
    }
    if let Some(t) = tally("hour") {
        let total: usize = t.bars.iter().map(|b| b.count).sum();
        // 6–9 and 17–20 as golden-hour stand-ins (no location or season).
        let golden: usize = t
            .bars
            .iter()
            .enumerate()
            .filter(|(h, _)| matches!(h, 6..=8 | 17..=19))
            .map(|(_, b)| b.count)
            .sum();
        if total >= ENOUGH && pct(golden, total) < 10 {
            out.push(note(
                "habit",
                "Mostly midday light",
                format!(
                    "Only {} % of your photos are from early morning or evening, when the light is low and warm.",
                    pct(golden, total)
                ),
            ));
        }
    }
    out
}

fn keeper_notes(records: &[Record]) -> Vec<Note> {
    let all_kept = records.iter().filter(|r| kept(r)).count();
    if all_kept < 5 || records.len() < 50 {
        return Vec::new();
    }
    let overall = all_kept as f64 / records.len() as f64;
    let mut best: Option<(f64, String, usize, usize)> = None;
    for key in ["aperture", "focal", "lens"] {
        let Some(t) = super::tally(key, records) else {
            continue;
        };
        for b in t.bars.iter().filter(|b| b.count >= ENOUGH) {
            let rate = b.kept as f64 / b.count as f64;
            if rate >= overall * 1.5 && best.as_ref().is_none_or(|x| rate > x.0) {
                best = Some((rate, b.label.clone(), b.kept, b.count));
            }
        }
    }
    best.map(|(_, label, k, n)| {
        note(
            "keepers",
            format!("Your keepers come at {label}"),
            format!(
                "{} % of the photos at {label} were kept ({k} of {n}), against {} % overall.",
                pct(k, n),
                (overall * 100.0).round()
            ),
        )
    })
    .into_iter()
    .collect()
}

/// Challenges: the far side of the usual focal length, aperture and time
/// of day, and the steps next door to the usual focal length and
/// aperture. Five at most.
pub fn challenges(records: &[Record]) -> Vec<Note> {
    let mut out = Vec::new();
    let focal = median(
        records
            .iter()
            .filter_map(|r| positive(r.shot.focal))
            .collect(),
    );
    let aperture = median(
        records
            .iter()
            .filter_map(|r| positive(r.shot.aperture))
            .collect(),
    );
    if let Some(f) = focal.filter(|_| records.len() >= ENOUGH) {
        out.push(if f >= 35.0 {
            note(
                "challenge",
                "A week wide",
                format!("You're usually around {f:.0} mm. Shoot a week at 24 mm or wider: get close, fill the frame, let the edges lean."),
            )
        } else {
            note(
                "challenge",
                "A week long",
                format!("You're usually around {f:.0} mm. Shoot a week at 85 mm or longer: pick out details, flatten the distance, step back."),
            )
        });
    }
    if let Some(f) = focal.filter(|_| records.len() >= ENOUGH) {
        let (lo, hi) = next_door(FOCAL_STEPS, f);
        let title = match (lo, hi) {
            (Some(l), Some(h)) => format!("Next door: {l:.0} mm and {h:.0} mm"),
            (Some(x), None) | (None, Some(x)) => format!("Next door: {x:.0} mm"),
            (None, None) => String::new(),
        };
        let try_ = match (lo, hi) {
            (Some(l), Some(h)) => format!("Try a day at {l:.0} mm, then one at {h:.0} mm"),
            (Some(x), None) | (None, Some(x)) => format!("Try a day at {x:.0} mm"),
            (None, None) => String::new(),
        };
        if !title.is_empty() {
            out.push(note(
                "challenge",
                title,
                format!("You're usually around {f:.0} mm. {try_}: a small change you'll see."),
            ));
        }
    }
    if let Some(a) = aperture.filter(|_| records.len() >= ENOUGH) {
        out.push(if a >= 4.0 {
            note(
                "challenge",
                "Wide open",
                format!("Your usual aperture is {}. Try a day at the widest your lens goes: one thing sharp, the rest soft.", f_number(a)),
            )
        } else {
            note(
                "challenge",
                "Everything sharp",
                format!("Your usual aperture is {}. Try a day at f/8 to f/11: front to back in focus, scenes instead of subjects.", f_number(a)),
            )
        });
    }
    if let Some(a) = aperture.filter(|_| records.len() >= ENOUGH) {
        let (lo, hi) = next_door(APERTURE_STEPS, a);
        let (title, try_) = match (lo, hi) {
            (Some(l), Some(h)) => (
                format!("Next door: {} and {}", f_number(l), f_number(h)),
                format!("Try a day at {}, then one at {}", f_number(l), f_number(h)),
            ),
            (Some(x), None) | (None, Some(x)) => (
                format!("Next door: {}", f_number(x)),
                format!("Try a day at {}", f_number(x)),
            ),
            (None, None) => (String::new(), String::new()),
        };
        if !title.is_empty() {
            out.push(note(
                "challenge",
                title,
                format!(
                    "Your usual aperture is {}. {try_}: a stop either side.",
                    f_number(a)
                ),
            ));
        }
    }
    let hours = hours(records);
    if hours.len() >= ENOUGH {
        let night = hours.iter().filter(|h| is_night(**h)).count();
        out.push(if pct(night, hours.len()) < 10 {
            note(
                "challenge",
                "After dark",
                "Hardly any of your photos are at night. Try the blue hour after sunset, then street lights and long exposures.",
            )
        } else {
            note(
                "challenge",
                "Early light",
                "You know the night already. Try the first hour after sunrise: long shadows, soft colour, empty streets.",
            )
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Shot;

    fn shot(lens: &str, aperture: f64, focal: f64, iso: u32, shutter: f64, hour: u32) -> Record {
        Record {
            shot: Shot {
                lens: Some(lens.into()),
                aperture: Some(aperture),
                focal: Some(focal),
                iso: Some(iso),
                shutter: Some(shutter),
                captured: Some(format!("2026-05-04 {hour:02}:00:00")),
                ..Shot::default()
            },
            ..Record::default()
        }
    }

    #[test]
    fn a_fast_lens_kept_stopped_down_is_said() {
        let mut rs: Vec<Record> = (0..40)
            .map(|_| shot("35mm F1.4", 4.0, 35.0, 200, 1.0 / 500.0, 12))
            .collect();
        rs.push(shot("35mm F1.4", 1.4, 35.0, 200, 1.0 / 500.0, 12));
        let notes = advice(&rs);
        let lens = notes
            .iter()
            .find(|n| n.kind == "lens")
            .expect("a lens note");
        assert!(lens.title.contains("rarely wide open"), "{lens:?}");
        assert!(
            lens.text.contains("f/1.4") && lens.text.contains("2 %"),
            "{}",
            lens.text
        );
        assert!(
            notes
                .iter()
                .any(|n| n.title == "You see the world at 35 mm")
        );
        assert!(notes.iter().any(|n| n.title == "Mostly midday light"));
    }

    #[test]
    fn a_zero_f_number_is_not_wide_open() {
        // An adapted lens that writes f/0 on a few frames, f/4 on the rest.
        let mut rs: Vec<Record> = (0..40)
            .map(|_| shot("Old 50mm", 4.0, 50.0, 200, 1.0 / 500.0, 12))
            .collect();
        rs.extend((0..3).map(|_| shot("Old 50mm", 0.0, 50.0, 200, 1.0 / 500.0, 12)));
        let notes = advice(&rs);
        assert!(
            notes.iter().all(|n| !n.text.contains("f/0")),
            "{:?}",
            notes.iter().map(|n| &n.text).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_zoom_at_its_end_and_dark_slow_shots() {
        let rs: Vec<Record> = (0..40)
            .map(|i| {
                shot(
                    "24-70",
                    2.8,
                    if i % 2 == 0 { 24.0 } else { 50.0 },
                    6400,
                    1.0 / 20.0,
                    22,
                )
            })
            .collect();
        let titles: Vec<String> = advice(&rs).into_iter().map(|n| n.title).collect();
        assert!(
            titles.iter().any(|t| t.contains("often at its widest")),
            "{titles:?}"
        );
        assert!(
            titles.contains(&"You shoot in the dark a lot".to_string()),
            "{titles:?}"
        );
        assert!(
            titles.contains(&"Watch for shake".to_string()),
            "{titles:?}"
        );
        let ch: Vec<String> = challenges(&rs).into_iter().map(|n| n.title).collect();
        assert_eq!(
            ch,
            [
                "A week wide",
                "Next door: 35 mm and 85 mm",
                "Everything sharp",
                "Next door: f/2 and f/4",
                "Early light"
            ]
        );
    }

    #[test]
    fn wide_and_stopped_down_is_landscapes() {
        let rs: Vec<Record> = (0..30)
            .map(|_| shot("24mm", 8.0, 24.0, 100, 1.0 / 250.0, 12))
            .collect();
        let s = summary(&rs).expect("a summary");
        assert_eq!(s.kind, "summary");
        assert_eq!(
            s.text,
            "Mostly wide (median 24 mm), stopped down (f/8), in daylight: the numbers say landscapes and buildings."
        );
        assert_eq!(notes(&rs).summary, Some(s));
        let night: Vec<Record> = (0..30)
            .map(|_| shot("85mm", 1.8, 85.0, 3200, 1.0 / 125.0, 22))
            .collect();
        let s = summary(&night).expect("a summary");
        assert!(
            s.text.contains("short tele")
                && s.text.contains("often at night")
                && s.text.contains("portraits"),
            "{}",
            s.text
        );
    }

    #[test]
    fn next_door_is_a_step_either_side_or_one_at_an_end() {
        assert_eq!(next_door(FOCAL_STEPS, 50.0), (Some(35.0), Some(85.0)));
        assert_eq!(next_door(FOCAL_STEPS, 14.0), (None, Some(24.0)));
        assert_eq!(next_door(FOCAL_STEPS, 400.0), (Some(200.0), None));
        // 40 mm is nearer 35 than 50 on a log scale.
        assert_eq!(next_door(FOCAL_STEPS, 38.0), (Some(24.0), Some(50.0)));
        assert_eq!(next_door(APERTURE_STEPS, 5.6), (Some(4.0), Some(8.0)));
        let rs: Vec<Record> = (0..30)
            .map(|_| shot("14mm", 1.4, 14.0, 100, 1.0 / 250.0, 12))
            .collect();
        let ch = challenges(&rs);
        assert!(ch.iter().any(|n| n.title == "Next door: 24 mm"), "{ch:?}");
        assert!(ch.iter().any(|n| n.title == "Next door: f/2"), "{ch:?}");
    }

    #[test]
    fn each_gear_rule_fires_on_its_own_set_and_not_on_a_balanced_one() {
        let titles =
            |rs: &[Record]| -> Vec<String> { gear(rs).into_iter().map(|n| n.title).collect() };
        // Dark, mostly stopped down: a faster lens.
        let dark: Vec<Record> = (0..30)
            .map(|_| shot("50mm", 4.0, 50.0, 6400, 1.0 / 200.0, 22))
            .collect();
        let g = gear(&dark);
        assert_eq!(g.len(), 1, "{g:?}");
        assert_eq!(g[0].title, "A faster lens");
        assert!(
            g[0].text.contains("100 %") && g[0].text.contains("0 %"),
            "{}",
            g[0].text
        );
        // Already open: no gear, only the light note's other tip.
        let open: Vec<Record> = (0..30)
            .map(|_| shot("50mm", 1.8, 50.0, 6400, 1.0 / 200.0, 22))
            .collect();
        assert!(titles(&open).is_empty());
        // A zoom at its long end, then at its short end.
        let long: Vec<Record> = (0..30)
            .map(|i| {
                shot(
                    "70-200",
                    4.0,
                    if i < 5 { 70.0 } else { 200.0 },
                    100,
                    1.0 / 1000.0,
                    12,
                )
            })
            .collect();
        let g = gear(&long);
        assert_eq!(g.len(), 1, "{g:?}");
        assert!(
            g[0].title == "A longer lens" && g[0].text.contains("200 mm"),
            "{:?}",
            g[0]
        );
        let short: Vec<Record> = (0..30)
            .map(|i| {
                shot(
                    "24-70",
                    4.0,
                    if i < 5 { 70.0 } else { 24.0 },
                    100,
                    1.0 / 1000.0,
                    12,
                )
            })
            .collect();
        assert_eq!(titles(&short), ["A wider lens"]);
        // A zoom used all over: nothing.
        let balanced: Vec<Record> = (0..30)
            .map(|i| {
                shot(
                    "24-70",
                    4.0,
                    [24.0, 35.0, 50.0, 70.0][i % 4],
                    100,
                    1.0 / 1000.0,
                    12,
                )
            })
            .collect();
        assert!(titles(&balanced).is_empty());
        // Slow for the focal length: stabilisation.
        let shaky: Vec<Record> = (0..30)
            .map(|_| shot("50mm", 4.0, 50.0, 100, 1.0 / 20.0, 12))
            .collect();
        assert_eq!(titles(&shaky), ["Stabilisation"]);
        assert!(advice(&shaky).iter().any(|n| n.title == "Watch for shake"));
        // Few photos: nothing.
        assert!(gear(&dark[..5]).is_empty());
    }

    #[test]
    fn every_band_pair_has_a_phrase() {
        for (f, _, _) in FOCAL_BANDS {
            for (a, _, _) in APERTURE_BANDS {
                assert!(STYLES.iter().any(|s| s.0 == *f && s.1 == *a));
            }
        }
    }

    #[test]
    fn few_photos_say_nothing() {
        let rs: Vec<Record> = (0..5)
            .map(|_| shot("x", 1.4, 35.0, 6400, 0.5, 12))
            .collect();
        assert!(advice(&rs).is_empty() && challenges(&rs).is_empty() && summary(&rs).is_none());
    }
}
