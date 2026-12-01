// SPDX-License-Identifier: GPL-3.0-or-later
//! AI masks that come from a model: Select Subject (`Mask/Image` subtype 1;
//! Select Background is the same part inverted) and Select People (subtype
//! 3, everyone at once for now).
//!
//! The engine doesn't run models itself: the editor and `amb` register a
//! [`Finder`] (`amb-ai`, which runs the model the user chose for each kind).
//! Without one these masks select nothing and are listed as not rendered.
//! With AI-free mode on ([`amb_presets::ai_free`]) every call here acts as if
//! no hook were installed.

use std::sync::{Arc, RwLock};

/// What a model is asked to find.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MapKind {
    /// The photo's main subject.
    Subject,
    /// Every person in the photo.
    People,
}

impl MapKind {
    /// The model task name (`amb models`).
    pub fn task(self) -> &'static str {
        match self {
            MapKind::Subject => "subject",
            MapKind::People => "people",
        }
    }
}

/// A map from a model: how much each cell is the thing asked for (0–1),
/// over the whole photo, `width`×`height` cells.
#[derive(Debug, Clone)]
pub struct Map {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

/// Given the photo as tone-encoded sRGB (0–1, interleaved, `w`×`h`), the
/// map of what `kind` asks for. Each model shrinks the photo to its own
/// input size ([`shrink`]).
pub type Finder = dyn Fn(MapKind, &[f32], usize, usize) -> Result<Map, String> + Send + Sync;

static FINDER: RwLock<Option<Arc<Finder>>> = RwLock::new(None);

pub fn set_finder(f: Arc<Finder>) {
    *FINDER.write().unwrap_or_else(|e| e.into_inner()) = Some(f);
}

/// Takes the registered finder away again (tests that install a stand-in).
#[cfg(test)]
pub(crate) fn clear_finder() {
    *FINDER.write().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Can model masks be drawn here?
pub fn available() -> bool {
    !amb_presets::ai_free::on() && FINDER.read().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// The map `kind` asks for, from the registered finder.
pub fn find(kind: MapKind, rgb: &[f32], w: usize, h: usize) -> Result<Map, String> {
    amb_presets::ai_free::check()?;
    let f = FINDER.read().unwrap_or_else(|e| e.into_inner()).clone();
    match f {
        Some(f) => f(kind, rgb, w, h),
        None => Err("no AI models here".into()),
    }
}

/// What to select an object by (Select Object), in fractions of the
/// picture the selector is given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Prompt {
    /// A click on it (`positive`), or on what is not it.
    Point { x: f64, y: f64, positive: bool },
    /// A click on a part of something: the part, not the whole.
    Part { x: f64, y: f64 },
    /// A box round it.
    Box { x0: f64, y0: f64, x1: f64, y1: f64 },
}

/// Given the picture as tone-encoded sRGB (0–1, interleaved, `w`×`h`) and
/// prompts, how much each cell is the object they point at (0–1). The
/// editor and `amb` register one (`amb-ai`, the "objects" model) once the
/// model is installed.
pub type Selector = dyn Fn(&[f32], usize, usize, &[Prompt]) -> Result<Map, String> + Send + Sync;

static SELECTOR: RwLock<Option<Arc<Selector>>> = RwLock::new(None);

pub fn set_selector(f: Arc<Selector>) {
    *SELECTOR.write().unwrap_or_else(|e| e.into_inner()) = Some(f);
}

/// The object `prompts` point at, from the registered selector.
pub fn select(rgb: &[f32], w: usize, h: usize, prompts: &[Prompt]) -> Result<Map, String> {
    amb_presets::ai_free::check()?;
    let f = SELECTOR.read().unwrap_or_else(|e| e.into_inner()).clone();
    match f {
        Some(f) => f(rgb, w, h, prompts),
        None => Err("no object selection here".into()),
    }
}

/// A face in a picture: its box, its two eyes' centres and how sure the
/// finder is (0–1), in fractions of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub eyes: [[f32; 2]; 2],
    pub score: f32,
}

/// Given a picture as sRGB (0–1, interleaved, `w`×`h`), the faces in it.
/// The editor and `amb` register one (`amb-ai`, the "faces" model) once it
/// is installed.
pub type FaceFinder = dyn Fn(&[f32], usize, usize) -> Result<Vec<Face>, String> + Send + Sync;

static FACES: RwLock<Option<Arc<FaceFinder>>> = RwLock::new(None);

pub fn set_face_finder(f: Arc<FaceFinder>) {
    *FACES.write().unwrap_or_else(|e| e.into_inner()) = Some(f);
}

/// The faces in the picture, from the registered finder.
/// It only looks (to pick a frame), so AI-free mode lets it run.
pub fn faces(rgb: &[f32], w: usize, h: usize) -> Result<Vec<Face>, String> {
    amb_presets::ai_free::check_use(amb_presets::ai_free::Use::Looks)?;
    let f = FACES.read().unwrap_or_else(|e| e.into_inner()).clone();
    match f {
        Some(f) => f(rgb, w, h),
        None => Err("no face finder here".into()),
    }
}

/// `rgb` (`w`×`h`, interleaved) box-filtered to `size`×`size` (stretched to
/// a square, as the models expect).
pub fn shrink(rgb: &[f32], w: usize, h: usize, size: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size * 3];
    for ty in 0..size {
        let (y0, y1) = (
            ty * h / size,
            ((ty + 1) * h / size).max(ty * h / size + 1).min(h),
        );
        for tx in 0..size {
            let (x0, x1) = (
                tx * w / size,
                ((tx + 1) * w / size).max(tx * w / size + 1).min(w),
            );
            let mut sum = [0.0f32; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = &rgb[(y * w + x) * 3..][..3];
                    sum[0] += p[0];
                    sum[1] += p[1];
                    sum[2] += p[2];
                }
            }
            let n = ((y1 - y0) * (x1 - x0)).max(1) as f32;
            out[(ty * size + tx) * 3..][..3].copy_from_slice(&sum.map(|v| v / n));
        }
    }
    out
}
