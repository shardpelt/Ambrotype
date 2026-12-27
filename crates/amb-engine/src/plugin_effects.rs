// SPDX-License-Identifier: GPL-3.0-or-later
//! Looks from effect plugins, kept in the edit as `amb:Effects`
//! (docs/ai/plugins.md). Lightroom ignores the setting.
//!
//! The setting is a JSON list, applied in order after the LUT:
//!
//! ```json
//! [ { "plugin": "duotone", "params": { "shadows": 220 }, "amount": 80, "seed": 12345 } ]
//! ```
//!
//! `amount` goes to 200 (past 100 the change is pushed further than the
//! effect makes it). `where` keeps an effect to part of the photo, judged
//! from the photo before it: `highlights`, `midtones`, `shadows`, or a
//! colour (`reds`, `oranges`, `yellows`, `greens`, `aquas`, `blues`,
//! `purples`, `magentas`), fading in softly.
//!
//! The engine doesn't run plugins itself (they live in `amb-plugin`, which
//! builds on the engine): the app registers a [`Resolver`] that turns an
//! entry into a colour table or a pixel function. Where none is registered,
//! or a plugin isn't installed, the effect is listed as not rendered. A pixel
//! effect that reads the whole photo ([`Resolved::Whole`]) makes a render of
//! part of the photo render all of it.

use crate::buffer::{Image, Tile};
use crate::lut::CubeLut;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock, RwLock};

/// One effect in the edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectEntry {
    /// The plugin's id.
    pub plugin: String,
    /// Its parameters (the plugin's defaults fill the rest).
    #[serde(default)]
    pub params: serde_json::Map<String, serde_json::Value>,
    /// 0–100: how much of it, mixed with the photo before it.
    #[serde(default = "hundred")]
    pub amount: f64,
    /// The same for every render of this photo, so the look holds still.
    #[serde(default)]
    pub seed: u64,
    /// Only on part of the photo (see the module's notes); everywhere when
    /// left out.
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}

/// Where an effect goes, judged from the photo before it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    Highlights,
    Midtones,
    Shadows,
    /// A hue, in degrees.
    Hue(f32),
}

impl Place {
    pub fn parse(name: &str) -> Option<Place> {
        Some(match name.trim().to_lowercase().as_str() {
            "highlights" => Place::Highlights,
            "midtones" => Place::Midtones,
            "shadows" => Place::Shadows,
            "reds" => Place::Hue(0.0),
            "oranges" => Place::Hue(30.0),
            "yellows" => Place::Hue(60.0),
            "greens" => Place::Hue(120.0),
            "aquas" => Place::Hue(180.0),
            "blues" => Place::Hue(225.0),
            "purples" => Place::Hue(270.0),
            "magentas" => Place::Hue(315.0),
            _ => return None,
        })
    }

    /// How much of the effect a pixel gets (0–1), from its sRGB-encoded
    /// colour (0–1) before the effect.
    pub fn weight(self, c: [f32; 3]) -> f32 {
        let smooth = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        match self {
            Place::Highlights => smooth(0.45, 0.8, l),
            Place::Shadows => 1.0 - smooth(0.2, 0.55, l),
            Place::Midtones => (1.0 - ((l - 0.5) / 0.32).powi(2)).max(0.0),
            Place::Hue(centre) => {
                let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
                let chroma = hi - lo;
                if chroma <= 1e-4 {
                    return 0.0;
                }
                let h = if hi == c[0] {
                    60.0 * ((c[1] - c[2]) / chroma).rem_euclid(6.0)
                } else if hi == c[1] {
                    60.0 * ((c[2] - c[0]) / chroma + 2.0)
                } else {
                    60.0 * ((c[0] - c[1]) / chroma + 4.0)
                };
                let d = (h - centre).rem_euclid(360.0);
                let d = d.min(360.0 - d);
                (1.0 - d / 40.0).max(0.0) * smooth(0.04, 0.18, chroma)
            }
        }
    }
}

fn hundred() -> f64 {
    100.0
}

/// The effects in an `amb:Effects` value.
pub fn parse(text: &str) -> Result<Vec<EffectEntry>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(text).map_err(|e| format!("amb:Effects isn't a list of effects: {e}"))
}

/// Runs a pixel effect on interleaved sRGB-encoded RGB (0–1) of the given
/// size, at its place in the photo. The last argument is what the effects of
/// this render have spent so far (instructions, or whatever the app counts);
/// the function adds what it spent, also when it fails. The app stops effects
/// by it, as a long list of slow ones would hold a render for minutes.
pub type PixelFn =
    dyn Fn(&mut [f32], usize, usize, Tile, &mut u64) -> Result<(), String> + Send + Sync;

/// What an effect is, ready to render.
#[derive(Clone)]
pub enum Resolved {
    /// A colour table over sRGB-encoded values.
    Color(Arc<CubeLut>),
    Pixels(Arc<PixelFn>),
    /// A pixel effect that needs the whole photo at once (a kaleidoscope
    /// reads pixels from anywhere): a render of part of the photo renders
    /// all of it while the edit has one.
    Whole(Arc<PixelFn>),
}

/// Turns an entry into something to render, or says why it can't.
pub type Resolver = dyn Fn(&EffectEntry) -> Result<Resolved, String> + Send + Sync;

static RESOLVER: RwLock<Option<Arc<Resolver>>> = RwLock::new(None);

/// Register how plugins are found (the editor and `amb` do this at start).
pub fn set_resolver(r: Arc<Resolver>) {
    *RESOLVER.write().unwrap_or_else(|e| e.into_inner()) = Some(r);
}

pub fn resolve(e: &EffectEntry) -> Result<Resolved, String> {
    let r = RESOLVER.read().unwrap_or_else(|e| e.into_inner()).clone();
    match r {
        Some(r) => r(e),
        None => Err("plugins aren't available here".into()),
    }
}

/// An effect of the edit, resolved.
#[derive(Clone)]
pub struct ActiveEffect {
    pub plugin: String,
    pub what: Resolved,
    /// 0..2 (past 1, pushed further).
    pub amount: f32,
    pub place: Option<Place>,
    /// Why it failed while a render ran it (the photo then lacks it): see
    /// [`failures`]. Shared by the copies a render makes of its settings.
    pub failed: Arc<OnceLock<String>>,
}

impl ActiveEffect {
    /// It needs the whole photo at once.
    pub fn whole(&self) -> bool {
        matches!(self.what, Resolved::Whole(_))
    }
}

impl std::fmt::Debug for ActiveEffect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.what {
            Resolved::Color(_) => "color",
            Resolved::Pixels(_) => "pixels",
            Resolved::Whole(_) => "whole",
        };
        f.debug_struct("ActiveEffect")
            .field("plugin", &self.plugin)
            .field("kind", &kind)
            .field("amount", &self.amount)
            .finish()
    }
}

use amb_presets::limits::MAX_EFFECTS;

/// Resolve the effects of an `amb:Effects` value: those that can be
/// rendered, and notes on those that can't.
pub fn active(text: &str) -> (Vec<ActiveEffect>, Vec<String>) {
    let entries = match parse(text) {
        Ok(e) => e,
        Err(e) => return (Vec::new(), vec![e]),
    };
    let mut out = Vec::new();
    let mut notes = Vec::new();
    if entries.len() > MAX_EFFECTS {
        notes.push(format!(
            "amb:Effects ({} effects; only the first {MAX_EFFECTS} are kept)",
            entries.len()
        ));
    }
    for e in entries.into_iter().take(MAX_EFFECTS) {
        let amount = (e.amount.clamp(0.0, 200.0) / 100.0) as f32;
        let place = match e.place.as_deref() {
            None => None,
            Some(name) => match Place::parse(name) {
                Some(p) => Some(p),
                // Not "everywhere": a typo would change the whole photo.
                None => {
                    notes.push(format!(
                        "amb:Effects {} (unknown place '{name}', so the effect is left out)",
                        e.plugin
                    ));
                    continue;
                }
            },
        };
        if amount <= 0.0 {
            continue;
        }
        match resolve(&e) {
            Ok(what) => out.push(ActiveEffect {
                plugin: e.plugin,
                what,
                amount,
                place,
                failed: Default::default(),
            }),
            Err(why) => notes.push(note(&e.plugin, &why)),
        }
    }
    (out, notes)
}

/// What a render says of an effect it left out.
fn note(plugin: &str, why: &str) -> String {
    format!("amb:Effects {plugin} ({why})")
}

/// The effects of a render's settings that failed while it rendered, in the
/// words [`active`] uses for one that can't be rendered at all.
pub fn failures(effects: &[ActiveEffect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|e| e.failed.get().map(|why| note(&e.plugin, why)))
        .collect()
}

/// [`failures`] with the photo's file name in front, for the report of a way
/// out over photos.
pub fn failures_of(photo: &std::path::Path, effects: &[ActiveEffect]) -> Vec<String> {
    let name = photo
        .file_name()
        .unwrap_or(photo.as_os_str())
        .to_string_lossy();
    failures(effects)
        .into_iter()
        .map(|why| format!("{name}: {why}"))
        .collect()
}

/// Apply the effects of one render, or of one tile of it, in order. They share
/// one allowance ([`PixelFn`]).
pub(crate) fn apply_all(out: &mut Image, effects: &[ActiveEffect], tile: &Tile) {
    let mut spent = 0;
    for e in effects {
        apply(out, e, tile, &mut spent);
    }
}

/// Apply one effect to display-linear ProPhoto: through sRGB-encoded values
/// (colours outside sRGB are clipped for it, as for a LUT), mixed with the
/// photo by its amount. A pixel effect that fails leaves the photo as it was,
/// and says why in [`ActiveEffect::failed`].
fn apply(out: &mut Image, e: &ActiveEffect, tile: &Tile, spent: &mut u64) {
    let (to_srgb, to_pro) = crate::pipeline::srgb_matrices();
    let mat = |m: &[[f32; 3]; 3], c: &[f32]| {
        [0, 1, 2].map(|i| m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2])
    };
    // The photo before it, kept where only part of it changes or the
    // change is pushed past the effect's own.
    let before = (e.place.is_some() || e.amount > 1.0).then(|| out.rgb.clone());
    match &e.what {
        Resolved::Color(table) => crate::pipeline::apply_lut(
            out,
            &crate::pipeline::LookLut {
                table: table.clone(),
                amount: f64::from(e.amount.min(1.0)),
            },
        ),
        Resolved::Pixels(run) | Resolved::Whole(run) => {
            let mut linear = vec![0.0f32; out.rgb.len()];
            linear
                .par_chunks_exact_mut(3)
                .zip(out.rgb.par_chunks_exact(3))
                .for_each(|(l, c)| l.copy_from_slice(&mat(&to_srgb, c)));
            let mut enc: Vec<f32> = linear
                .par_iter()
                .map(|v| crate::pipeline::srgb_encode(v.clamp(0.0, 1.0)))
                .collect();
            if let Err(why) = run(&mut enc, out.width, out.height, *tile, spent) {
                // The first tile's reason stands for the render.
                let _ = e.failed.set(why);
                return;
            }
            let amount = e.amount.min(1.0);
            out.rgb
                .par_chunks_exact_mut(3)
                .zip(linear.par_chunks_exact(3))
                .zip(enc.par_chunks_exact(3))
                .for_each(|((o, lin), new)| {
                    let mixed = [0, 1, 2].map(|i| {
                        let n = crate::pipeline::srgb_decode(new[i].clamp(0.0, 1.0));
                        lin[i] + (n - lin[i]) * amount
                    });
                    o.copy_from_slice(&mat(&to_pro, &mixed));
                });
        }
    }
    let Some(before) = before else {
        return;
    };
    keep_to_place(out, &before, e.amount.max(1.0), |b| {
        e.place.map_or(1.0, |p| {
            let s = mat(&to_srgb, b).map(|v| crate::pipeline::srgb_encode(v.clamp(0.0, 1.0)));
            p.weight(s)
        })
    });
}

/// What changed since `before`, pushed (amount past 1) and kept to its place:
/// `weight` says how much of it a pixel gets, from its colour before. In
/// parallel, as the weight costs an sRGB encode per channel.
fn keep_to_place(
    out: &mut Image,
    before: &[f32],
    push: f32,
    weight: impl Fn(&[f32]) -> f32 + Sync,
) {
    out.rgb
        .par_chunks_exact_mut(3)
        .zip(before.par_chunks_exact(3))
        .for_each(|(o, b)| {
            let w = weight(b);
            for i in 0..3 {
                o[i] = (b[i] + (o[i] - b[i]) * push * w).max(0.0);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `apply` for a pixel effect, as it was written before it ran in
    /// parallel: the reference the new loops must equal bit for bit.
    fn serial_apply(out: &mut Image, run: &PixelFn, amount: f32) {
        let (to_srgb, to_pro) = crate::pipeline::srgb_matrices();
        let mat = |m: &[[f32; 3]; 3], c: &[f32]| {
            [0, 1, 2].map(|i| m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2])
        };
        let linear: Vec<f32> = out
            .rgb
            .chunks_exact(3)
            .flat_map(|c| mat(&to_srgb, c))
            .collect();
        let mut enc: Vec<f32> = linear
            .iter()
            .map(|v| crate::pipeline::srgb_encode(v.clamp(0.0, 1.0)))
            .collect();
        run(
            &mut enc,
            out.width,
            out.height,
            Tile::whole(out.width, out.height),
            &mut 0,
        )
        .unwrap();
        for ((o, lin), new) in out
            .rgb
            .chunks_exact_mut(3)
            .zip(linear.chunks_exact(3))
            .zip(enc.chunks_exact(3))
        {
            let mixed: Vec<f32> = (0..3)
                .map(|i| {
                    let n = crate::pipeline::srgb_decode(new[i].clamp(0.0, 1.0));
                    lin[i] + (n - lin[i]) * amount
                })
                .collect();
            o.copy_from_slice(&mat(&to_pro, &mixed));
        }
    }

    fn pixel_effect(amount: f32) -> (ActiveEffect, Arc<PixelFn>) {
        let run: Arc<PixelFn> = Arc::new(|px, _, _, _, _| {
            px.iter_mut().for_each(|v| *v = *v * 0.7 + 0.2);
            Ok(())
        });
        let e = ActiveEffect {
            plugin: "t".into(),
            what: Resolved::Pixels(run.clone()),
            amount,
            place: None,
            failed: Default::default(),
        };
        (e, run)
    }

    #[test]
    fn a_pixel_effect_matches_its_serial_form_bit_for_bit() {
        let (w, h) = (97, 61);
        let photo = Image::from_fn(w, h, |x, y| {
            [
                x as f32 / w as f32 * 1.4,
                y as f32 / h as f32,
                (x ^ y) as f32 / 128.0,
            ]
        });
        for amount in [0.35f32, 1.0] {
            let (e, run) = pixel_effect(amount);
            let (mut a, mut b) = (photo.clone(), photo.clone());
            apply(&mut a, &e, &Tile::whole(w, h), &mut 0);
            serial_apply(&mut b, &*run, amount);
            assert_eq!(a.rgb, b.rgb, "amount {amount}");
            assert_ne!(a.rgb, photo.rgb);
        }
    }

    /// A placed effect and one pushed past 100% equal the serial loop that
    /// keeps the change to its place, bit for bit (E5-8).
    #[test]
    fn a_placed_pixel_effect_matches_its_serial_form_bit_for_bit() {
        let (w, h) = (97, 61);
        let photo = Image::from_fn(w, h, |x, y| {
            [
                x as f32 / w as f32,
                y as f32 / h as f32,
                (x ^ y) as f32 / 128.0,
            ]
        });
        let (to_srgb, _) = crate::pipeline::srgb_matrices();
        for (amount, place) in [(0.6f32, "shadows"), (1.5, "highlights"), (1.5, "")] {
            let (mut e, run) = pixel_effect(amount);
            e.place = Place::parse(place);
            let mut a = photo.clone();
            apply(&mut a, &e, &Tile::whole(w, h), &mut 0);
            // Reference: the plain mix, then the serial keep-to-place loop.
            let mut b = photo.clone();
            serial_apply(&mut b, &*run, amount.min(1.0));
            let push = amount.max(1.0);
            for (o, p) in b.rgb.chunks_exact_mut(3).zip(photo.rgb.chunks_exact(3)) {
                let wt = e.place.map_or(1.0, |pl| {
                    let s = [0, 1, 2].map(|i| {
                        let v = to_srgb[i][0] * p[0] + to_srgb[i][1] * p[1] + to_srgb[i][2] * p[2];
                        crate::pipeline::srgb_encode(v.clamp(0.0, 1.0))
                    });
                    pl.weight(s)
                });
                for i in 0..3 {
                    o[i] = (p[i] + (o[i] - p[i]) * push * wt).max(0.0);
                }
            }
            assert_eq!(a.rgb, b.rgb, "{amount} {place}");
        }
    }

    /// Time a pixel effect on 24 MP: `cargo test --release -p amb-engine
    /// pixel_effect_24mp_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn pixel_effect_24mp_timing() {
        let (w, h) = (6000, 4000);
        let mut img = Image::from_fn(w, h, |x, y| [(x ^ y) as f32 / 6000.0; 3]);
        let (e, _) = pixel_effect(0.8);
        let t = std::time::Instant::now();
        apply(&mut img, &e, &Tile::whole(w, h), &mut 0);
        eprintln!("plugin pixel effect 24MP: {:?}", t.elapsed());
    }

    /// E5-8 (review 6): the loop that keeps a placed effect to its place ran
    /// on one thread, so a placed effect cost over three times a plain one.
    /// Not timed (a busy machine failed that): each thread waits in its first
    /// pixel for the other, which never comes when one thread does it all.
    #[test]
    fn keeping_an_effect_to_its_place_uses_several_threads() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build();
        let mut img = Image::from_fn(64, 64, |x, _| [x as f32 / 64.0; 3]);
        let before = img.rgb.clone();
        let (seen, start) = (AtomicUsize::new(0), std::time::Instant::now());
        pool.unwrap().install(|| {
            keep_to_place(&mut img, &before, 1.0, |_| {
                let thread = rayon::current_thread_index().unwrap();
                seen.fetch_or(1 << thread, Ordering::SeqCst);
                while seen.load(Ordering::SeqCst) != 0b11 && start.elapsed().as_secs() < 20 {
                    std::thread::yield_now();
                }
                1.0
            })
        });
        assert_eq!(seen.into_inner(), 0b11, "one thread did it all");
    }

    /// Z1-265: what an effect spends counts for the ones after it in the
    /// render, also when it fails, and a new render starts at nothing.
    #[test]
    fn the_effects_of_a_render_share_what_they_spend() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let effect = |fails: bool| {
            let seen = seen.clone();
            let run: Arc<PixelFn> = Arc::new(move |_, _, _, _, spent| {
                seen.lock().unwrap().push(*spent);
                *spent += 10;
                if fails { Err("no".into()) } else { Ok(()) }
            });
            let (mut e, _) = pixel_effect(1.0);
            e.what = Resolved::Pixels(run);
            e
        };
        let effects = [effect(false), effect(true), effect(false)];
        let mut img = Image::from_fn(4, 4, |_, _| [0.5; 3]);
        for _ in 0..2 {
            apply_all(&mut img, &effects, &Tile::whole(4, 4));
        }
        assert_eq!(*seen.lock().unwrap(), [0, 10, 20, 0, 10, 20]);
    }

    #[test]
    fn entries_parse_with_defaults() {
        let e = parse(r#"[{"plugin":"duotone","params":{"shadows":200}}]"#).unwrap();
        assert_eq!(e[0].plugin, "duotone");
        assert_eq!((e[0].amount, e[0].seed), (100.0, 0));
        assert!(parse("").unwrap().is_empty());
        assert!(parse("{").is_err());
    }

    #[test]
    fn an_unknown_place_is_a_note_not_everywhere() {
        let (out, notes) = active(r#"[{"plugin":"duotone","where":"shadow"}]"#);
        assert!(out.is_empty());
        assert!(
            notes.iter().any(|n| n.contains("unknown place 'shadow'")),
            "{notes:?}"
        );
    }

    #[test]
    fn too_many_effects_are_cut_with_a_note() {
        let one = r#"{"plugin":"duotone","where":"nowhere"}"#;
        let text = format!("[{}]", vec![one; MAX_EFFECTS + 5].join(","));
        let (_, notes) = active(&text);
        assert!(
            notes.iter().any(|n| n.contains("only the first")),
            "{notes:?}"
        );
        // One note for the cut, one for each effect that was looked at.
        assert_eq!(notes.len(), MAX_EFFECTS + 1);
    }

    #[test]
    fn places_weigh_tones_and_colours() {
        let (hi, sh, mid) = (Place::Highlights, Place::Shadows, Place::Midtones);
        assert!(hi.weight([0.95; 3]) > 0.99 && hi.weight([0.1; 3]) < 0.01);
        assert!(sh.weight([0.05; 3]) > 0.99 && sh.weight([0.9; 3]) < 0.01);
        assert!(mid.weight([0.5; 3]) > 0.99 && mid.weight([0.02; 3]) < 0.01);
        let blues = Place::parse("Blues").unwrap();
        assert!(
            blues.weight([0.1, 0.3, 0.9]) > 0.6,
            "{}",
            blues.weight([0.1, 0.3, 0.9])
        );
        assert!(blues.weight([0.9, 0.2, 0.1]) < 0.01 && blues.weight([0.5; 3]) == 0.0);
        assert!(Place::parse("everywhere").is_none());
        let e = parse(r#"[{"plugin":"x","where":"shadows","amount":150}]"#).unwrap();
        assert_eq!(e[0].place.as_deref(), Some("shadows"));
        let back = serde_json::to_string(&parse(r#"[{"plugin":"x"}]"#).unwrap()).unwrap();
        assert!(!back.contains("where"), "{back}");
    }
}
