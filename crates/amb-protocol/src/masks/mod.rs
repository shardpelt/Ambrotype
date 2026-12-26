// SPDX-License-Identifier: GPL-3.0-or-later
//! Mask commands: `add_mask`, `set_mask`, `paint_mask`, `remove_mask`,
//! `duplicate_mask`, `move_mask`, and
//! the `list_masks` description. They edit `MaskGroupBasedCorrections` in
//! Lightroom's own layout ([`amb_presets::masks`]), so masks made here open in
//! Lightroom and the other way round. Masks and parts are addressed by their
//! position (0-based) as `list_masks` shows them.

mod describe;
mod fields;

use std::collections::BTreeMap;

use amb_presets::Value;
use amb_presets::masks::{
    self, COLOR_SAMPLES, Combination, LOCAL_SLIDERS, LocalSlider, MASK_TAG, MaskKind, Mode,
    boolean, number,
};
use serde_json::{Map, json};

use crate::Error;
use crate::convert::{Clamp, json_number};

pub use describe::describe;
use fields::*;
pub use fields::{FIELD_RANGES, FieldRange};

type Fields = BTreeMap<String, Value>;

/// Kinds `add_mask` can make (a brush is made by `paint_mask`).
pub const ADD_KINDS: &[&str] = &[
    "linear",
    "radial",
    "luminance",
    "color",
    "polygon",
    "sky",
    "subject",
    "background",
    "people",
];

pub(crate) use amb_presets::limits::{
    MAX_BRUSH_AREA, MAX_COLOR_SAMPLES, MAX_CORRECTIONS, MAX_DABS, MAX_MASK_PARTS, MAX_MASK_PASSES,
    MAX_POLYGON_CORNERS, MAX_POLYGON_POINTS,
};

/// A new mask fits under [`MAX_CORRECTIONS`].
fn room_for_mask(list: &[Value]) -> Result<(), Error> {
    if list.len() >= MAX_CORRECTIONS {
        return Err(invalid(
            "mask",
            format!("an edit may have at most {MAX_CORRECTIONS} masks"),
        ));
    }
    Ok(())
}

/// A new part fits under [`MAX_MASK_PARTS`].
fn room_for_part(c: &Fields, mask: usize) -> Result<(), Error> {
    if masks::parts(masks::components(c)).len() >= MAX_MASK_PARTS {
        return Err(invalid(
            format!("mask {mask}"),
            format!("a mask may have at most {MAX_MASK_PARTS} parts"),
        ));
    }
    Ok(())
}

/// How many parts a mask in the list holds.
fn parts_of(v: &Value) -> usize {
    match v {
        Value::Struct(c) => masks::parts(masks::components(c)).len(),
        _ => 0,
    }
}

/// `adding` more parts keep all the masks under [`MAX_MASK_PASSES`].
fn room_for_parts(list: &[Value], adding: usize) -> Result<(), Error> {
    let used: usize = list.iter().map(parts_of).sum();
    if used + adding > MAX_MASK_PASSES {
        return Err(invalid(
            "mask",
            format!("an edit's masks may have at most {MAX_MASK_PASSES} parts in all"),
        ));
    }
    Ok(())
}

// The dabs the paint budget has read, to hold how a batch's work grows.
#[cfg(test)]
thread_local!(pub(crate) static DABS_READ: std::cell::Cell<usize> = Default::default());

/// What a mask's brush strokes cost to draw, in frames; nothing for a mask
/// that is switched off, which a render leaves out.
fn painted(c: &Fields) -> f64 {
    if masks::flag(c, "CorrectionActive") == Some(false) {
        return 0.0;
    }
    masks::components(c)
        .iter()
        .filter_map(|v| match v {
            Value::Struct(e) => Some(masks::brush_strokes(&[e])),
            _ => None,
        })
        .flatten()
        .map(|s| match s.get("Dabs") {
            Some(Value::Seq(d)) => {
                #[cfg(test)]
                DABS_READ.with(|n| n.set(n.get() + d.len()));
                masks::dabs_area(d, masks::num(s, "Radius").unwrap_or(0.05))
            }
            _ => 0.0,
        })
        .sum()
}

/// What a new stroke in mask `c` adds to the paint budget: its area as the
/// file has it (the radius rounded), which `painted` reads back, and nothing
/// in a mask that is off, which a render leaves out.
fn budget_cost(c: &Fields, tokens: &[Value], size: f64) -> f64 {
    if masks::flag(c, "CorrectionActive") == Some(false) {
        return 0.0;
    }
    let stored = number(size).as_str().and_then(|r| r.parse().ok());
    masks::dabs_area(tokens, stored.unwrap_or(size))
}

/// What all the masks' brush strokes cost to draw, in frames.
pub(crate) fn painted_all(list: &[Value]) -> f64 {
    list.iter()
        .map(|v| match v {
            Value::Struct(c) => painted(c),
            _ => 0.0,
        })
        .sum()
}

/// `adding` more painted frames keep the brushes, `used` so far, under
/// [`MAX_BRUSH_AREA`]: past it a render leaves the mask out.
fn room_for_paint(used: f64, adding: f64) -> Result<(), Error> {
    if used + adding > MAX_BRUSH_AREA {
        return Err(invalid(
            "mask",
            "this photo's brush masks hold as many strokes as an edit may; remove one, or use a gradient for a large area",
        ));
    }
    Ok(())
}

/// What all the masks' polygons cost to draw, in corners.
fn corners_all(list: &[Value]) -> usize {
    list.iter()
        .map(|v| match v {
            Value::Struct(c) => masks::polygon_corners(c),
            _ => 0,
        })
        .sum()
}

/// The list's polygons, after a change that added corners, stay within
/// [`MAX_POLYGON_CORNERS`]: past it a render leaves the mask out.
fn room_for_corners(list: &[Value]) -> Result<(), Error> {
    if corners_all(list) > MAX_POLYGON_CORNERS {
        return Err(invalid(
            "mask",
            format!(
                "this photo's polygon masks may have at most {MAX_POLYGON_CORNERS} corners together; use fewer corners, or remove a polygon"
            ),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------- commands

/// `add_mask`: a new mask (or, with `mask`, a new part of that mask).
pub fn add(
    next: &mut BTreeMap<String, Value>,
    kind: &str,
    mask: Option<usize>,
    mode: Option<&str>,
    values: Option<&Map<String, serde_json::Value>>,
    clamped: &mut Vec<Clamp>,
) -> Result<(), Error> {
    let kind = kind.trim().to_ascii_lowercase();
    if kind == "brush" {
        return Err(invalid(
            "kind",
            "brush masks are made by painting: use paint_mask",
        ));
    }
    let mode = mode.map(parse_mode).transpose()?.unwrap_or(Mode::Add);
    if mask.is_none() && mode != Mode::Add {
        return Err(invalid(
            "mode",
            "a new mask's first part adds; give `mask` to subtract or intersect",
        ));
    }
    let mut list = corrections(next);
    let index = mask.unwrap_or(list.len());
    room_for_parts(&list, 1)?;
    match mask {
        None => room_for_mask(&list)?,
        Some(m) => room_for_part(correction_mut(&mut list, m)?, m)?,
    }
    let mut e = new_component(
        &kind,
        Combination {
            mode,
            // Lightroom's Select Background is the subject, inverted.
            inverted: kind == "background",
        },
    )?;
    if let Some(values) = values {
        set_component_values(&mut e, &format!("mask {index} new {kind}"), values, clamped)?;
    }
    if kind == "polygon" && masks::polygon_points(&e).len() < 3 {
        return Err(invalid(
            "values points",
            "a polygon needs at least 3 points: {\"points\": [[x, y], [x, y], [x, y]]}",
        ));
    }
    match mask {
        Some(m) => {
            let c = correction_mut(&mut list, m)?;
            components_mut(c).push(Value::Struct(e));
        }
        None => {
            let mut c = new_correction(index);
            components_mut(&mut c).push(Value::Struct(e));
            list.push(Value::Struct(c));
        }
    }
    if kind == "polygon" {
        room_for_corners(&list)?;
    }
    store(next, list);
    Ok(())
}

/// How many masks the edit has.
pub fn count(settings: &BTreeMap<String, Value>) -> usize {
    corrections(settings).len()
}

/// `set_mask`: change a mask's sliders and settings, or one part's.
pub fn set(
    next: &mut BTreeMap<String, Value>,
    mask: usize,
    part: Option<usize>,
    values: &Map<String, serde_json::Value>,
    clamped: &mut Vec<Clamp>,
) -> Result<(), Error> {
    let mut list = corrections(next);
    let c = correction_mut(&mut list, mask)?;
    let painted_before = painted(c);
    let corners_before = masks::polygon_corners(c);
    match part {
        None => set_correction_values(c, mask, values, clamped)?,
        Some(p) => {
            let range = part_range(c, mask, p)?;
            let at = format!("mask {mask} part {p}");
            let comps = components_mut(c);
            let Some(Value::Struct(first)) = comps.get(range.start) else {
                return Err(invalid(&at, "is not a mask component"));
            };
            if MaskKind::of(first) == MaskKind::Brush {
                // A brush part: its strokes share mode, inversion and name.
                let mut comb = Combination::of(first);
                for (key, v) in values {
                    let name = format!("{at} {key}");
                    match key.as_str() {
                        "mode" => {
                            let m = v
                                .as_str()
                                .ok_or_else(|| invalid(&name, "expects a string"))?;
                            comb.mode = parse_mode(m)?;
                        }
                        "invert" => comb.inverted = bool_arg(&name, v)?,
                        "active" | "name" => {}
                        _ => {
                            return Err(invalid(
                                &name,
                                "a brush part takes mode, invert, active and name; paint more with paint_mask",
                            ));
                        }
                    }
                }
                let aggregate = masks::text(first, "What").as_deref() == Some("Mask/Aggregate");
                if aggregate {
                    // The aggregate carries the combination; strokes keep theirs.
                    let Some(Value::Struct(agg)) = comps.get_mut(range.start) else {
                        unreachable!()
                    };
                    set_combination(agg, comb);
                } else {
                    set_brush_combination(&mut comps[range.clone()], comb, None);
                }
                for s in &mut comps[range] {
                    let Value::Struct(m) = s else { continue };
                    if let Some(v) = values.get("active") {
                        m.insert("MaskActive".into(), boolean(bool_arg(&at, v)?));
                    }
                    if let Some(v) = values.get("name").and_then(|v| v.as_str()) {
                        m.insert("MaskName".into(), Value::Text(v.to_string()));
                    }
                }
            } else {
                let Some(Value::Struct(e)) = comps.get_mut(range.start) else {
                    unreachable!()
                };
                set_component_values(e, &at, values, clamped)?;
            }
        }
    }
    // Switched on again, its strokes count again.
    if painted(correction_mut(&mut list, mask)?) > painted_before {
        room_for_paint(painted_all(&list), 0.0)?;
    }
    if masks::polygon_corners(correction_mut(&mut list, mask)?) > corners_before {
        room_for_corners(&list)?;
    }
    store(next, list);
    Ok(())
}

/// One stroke for `paint_mask`.
pub struct Stroke<'a> {
    pub points: &'a [[f64; 2]],
    /// Dabs of their own, `[x, y, radius]`, in place of `points`.
    pub dabs: Option<&'a [[f64; 3]]>,
    /// Brush radius as a fraction of the image's width.
    pub size: f64,
    /// 0-100.
    pub feather: f64,
    pub flow: f64,
    pub density: f64,
    pub erase: bool,
    /// Auto mask: the stroke keeps to the colour under each dab.
    pub auto: bool,
}

/// Most points of a stroke that dabs are laid between; a stroke with more is
/// thinned to this many, evenly. A quarter of [`MAX_DABS`], so the gaps filled
/// between them (the other half of the cap) can't pass it.
const MAX_STROKE_POINTS: usize = MAX_DABS / 4;

/// A position clipped to the photo: a pointer that runs off the edge paints
/// up to it. Positions are fractions of the frame, from 0 to 1.
pub(crate) fn in_frame(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// Dabs along a stroke through `points`, 0.2 × the radius `size` apart, as
/// Lightroom spaces them. The radius is in frame widths and points are
/// per-axis fractions, so stepping both axes by 0.2 × size is never coarser
/// than that. A stroke that would pass [`MAX_DABS`] is thinned (fewer points,
/// a wider spacing) to fit, not refused.
pub(crate) fn dabs_along(points: &[[f64; 2]], size: f64) -> Result<Vec<(f64, f64)>, Error> {
    let points: Vec<[f64; 2]> = if points.len() > MAX_STROKE_POINTS {
        let last = points.len() - 1;
        (0..MAX_STROKE_POINTS)
            .map(|i| points[i * last / (MAX_STROKE_POINTS - 1)])
            .collect()
    } else {
        points.to_vec()
    };
    let points: Vec<[f64; 2]> = points
        .iter()
        .map(|p| [in_frame(p[0]), in_frame(p[1])])
        .collect();
    let gap = |a: &[f64; 2], b: &[f64; 2]| (b[0] - a[0]).abs().max((b[1] - a[1]).abs());
    let length: f64 = points.windows(2).map(|w| gap(&w[0], &w[1])).sum();
    let step = (size * 0.2).max(length / (MAX_DABS / 2) as f64);
    let mut dabs: Vec<(f64, f64)> = Vec::new();
    for p in &points {
        let (x, y) = (p[0], p[1]);
        if let Some(&(px, py)) = dabs.last() {
            let gap = (x - px).abs().max((y - py).abs());
            let n = (gap / step).ceil() as usize;
            for i in 1..n {
                let t = i as f64 / n as f64;
                dabs.push((px + (x - px) * t, py + (y - py) * t));
            }
            if gap == 0.0 {
                continue;
            }
        }
        dabs.push((x, y));
    }
    if dabs.len() > MAX_DABS {
        return Err(too_many_dabs());
    }
    Ok(dabs)
}

fn too_many_dabs() -> Error {
    invalid(
        "dabs",
        format!(
            "a stroke may have at most {MAX_DABS} dabs; send fewer, or several paint_mask commands"
        ),
    )
}

/// A stroke's points and dabs are there and finite.
fn check_stroke(stroke: &Stroke) -> Result<(), Error> {
    if stroke.points.is_empty() && stroke.dabs.is_none_or(|d| d.is_empty()) {
        return Err(invalid(
            "points",
            "a stroke needs at least one [x, y] point",
        ));
    }
    if stroke.points.iter().flatten().any(|v| !v.is_finite())
        || stroke
            .dabs
            .into_iter()
            .flatten()
            .flatten()
            .any(|v| !v.is_finite())
    {
        return Err(invalid("points", "points must be finite numbers"));
    }
    if stroke.dabs.is_some_and(|d| d.len() > MAX_DABS) {
        return Err(too_many_dabs());
    }
    Ok(())
}

/// A brush part: an aggregate carrying the combination, `stroke` inside.
fn new_aggregate(mode: Option<Mode>, stroke: Fields) -> Fields {
    let mut agg: Fields = BTreeMap::new();
    agg.insert("What".into(), Value::Text("Mask/Aggregate".into()));
    agg.insert("MaskActive".into(), boolean(true));
    agg.insert("MaskName".into(), Value::Text("Brush".into()));
    agg.insert("MaskSyncID".into(), Value::Text(masks::new_sync_id()));
    let inverted = false;
    let mode = mode.unwrap_or(Mode::Add);
    set_combination(&mut agg, Combination { mode, inverted });
    agg.insert("Masks".into(), Value::Seq(vec![Value::Struct(stroke)]));
    agg
}

/// `paint_mask`: add a stroke to a brush part (made when `part` is absent,
/// in a new mask when `mask` is absent too).
pub fn paint(
    next: &mut BTreeMap<String, Value>,
    mask: Option<usize>,
    part: Option<usize>,
    mode: Option<&str>,
    stroke: &Stroke,
    clamped: &mut Vec<Clamp>,
) -> Result<(), Error> {
    let mut list = corrections(next);
    let used = painted_all(&list);
    paint_into(&mut list, used, mask, part, mode, stroke, clamped)?;
    store(next, list);
    Ok(())
}

/// The strokes of the brush part a stroke to `mask` and `part` is appended
/// to, when it is one that keeps them in a list of its own.
pub(crate) fn part_strokes_mut(
    list: &mut [Value],
    mask: usize,
    part: usize,
) -> Option<&mut Vec<Value>> {
    let c = correction_mut(list, mask).ok()?;
    let range = part_range(c, mask, part).ok()?;
    let Some(Value::Struct(first)) = components_mut(c).get_mut(range.start) else {
        return None;
    };
    if MaskKind::of(first) != MaskKind::Brush
        || masks::text(first, "What").as_deref() != Some("Mask/Aggregate")
        || masks::uses_brush_table(first)
    {
        return None;
    }
    match first.get_mut("Masks") {
        Some(Value::Seq(items)) => Some(items),
        _ => None,
    }
}

/// [`paint`] on the mask list itself, `used` being what it already costs to
/// draw. Returns what the stroke adds to that. After an error the list may be
/// half changed.
pub(crate) fn paint_into(
    list: &mut Vec<Value>,
    used: f64,
    mask: Option<usize>,
    part: Option<usize>,
    mode: Option<&str>,
    stroke: &Stroke,
    clamped: &mut Vec<Clamp>,
) -> Result<f64, Error> {
    check_stroke(stroke)?;
    // Given dabs: the brush's radius is the first one's.
    let size = match stroke.dabs.and_then(|d| d.first()) {
        Some(d) => d[2].clamp(0.0005, 0.5),
        None => clamp("size", stroke.size, 0.001, 0.5, clamped),
    };
    let (lo, hi) = fields::range("Feather");
    let feather = clamp("feather", stroke.feather, lo, hi, clamped);
    let (lo, hi) = fields::range("Flow");
    let flow = clamp("flow", stroke.flow, lo, hi, clamped);
    let (lo, hi) = fields::range("Density");
    let density = clamp("density", stroke.density, lo, hi, clamped) / 100.0;
    let mode = mode.map(parse_mode).transpose()?;
    if part.is_some() && mode.is_some() {
        return Err(invalid("mode", "set an existing part's mode with set_mask"));
    }
    if mask.is_none() && part.is_some() {
        return Err(invalid("part", "a part needs its mask"));
    }
    if mask.is_none() && mode.is_some_and(|m| m != Mode::Add) {
        return Err(invalid(
            "mode",
            "a new mask's first part adds; give `mask` to subtract or intersect",
        ));
    }
    // The Dabs list: a stroke's, or the given dabs with an `r` token
    // wherever the radius changes.
    let tokens: Vec<Value> = match stroke.dabs {
        Some(given) => {
            let mut out = Vec::with_capacity(given.len() + 8);
            let mut r = size;
            for &[x, y, radius] in given {
                let (x, y) = (in_frame(x), in_frame(y));
                let radius = radius.clamp(0.0005, 0.5);
                if (radius - r).abs() > 1e-6 {
                    out.push(Value::Text(format!("r {radius:.6}")));
                    r = radius;
                }
                out.push(Value::Text(masks::format_dab(x, y)));
            }
            out
        }
        None => dabs_along(stroke.points, size)?
            .iter()
            .map(|&(x, y)| Value::Text(masks::format_dab(x, y)))
            .collect(),
    };
    let paint_entry = |blend: u8, inverted: bool, sync_id: String, value: f64| -> Fields {
        let mut e: Fields = BTreeMap::new();
        e.insert("What".into(), Value::Text("Mask/Paint".into()));
        e.insert("MaskActive".into(), boolean(true));
        e.insert("MaskBlendMode".into(), Value::Text(blend.to_string()));
        e.insert("MaskInverted".into(), boolean(inverted));
        e.insert("MaskSyncID".into(), Value::Text(sync_id));
        e.insert("MaskValue".into(), number(value));
        e.insert("Radius".into(), number(size));
        e.insert("Flow".into(), number(flow / 100.0));
        e.insert("CenterWeight".into(), number(1.0 - feather / 100.0));
        e.insert("Dabs".into(), Value::Seq(tokens.clone()));
        if stroke.auto {
            e.insert(masks::AUTO_MASK.into(), boolean(true));
        }
        e
    };

    let area = masks::dabs_area(&tokens, size);
    room_for_paint(used, area)?;
    let index = mask.unwrap_or(list.len());
    if mask.is_none() {
        room_for_mask(list)?;
        list.push(Value::Struct(new_correction(index)));
    }
    if part.is_none() {
        room_for_parts(list, 1)?;
    }
    let c = correction_mut(list, index)?;
    let adds = budget_cost(c, &tokens, size);
    let Some(p) = part else {
        room_for_part(c, index)?;
        if stroke.erase {
            return Err(invalid(
                "erase",
                "there is nothing to erase in a new brush part",
            ));
        }
        // A new brush: one aggregate carrying the combination, its strokes
        // inside (Lightroom's current layout).
        let e = paint_entry(0, false, masks::new_sync_id(), density);
        components_mut(c).push(Value::Struct(new_aggregate(mode, e)));
        return Ok(adds);
    };
    let range = part_range(c, index, p)?;
    let at = format!("mask {index} part {p}");
    let comps = components_mut(c);
    let Some(Value::Struct(first)) = comps.get_mut(range.start) else {
        return Err(invalid(&at, "is not a mask component"));
    };
    if MaskKind::of(first) != MaskKind::Brush {
        return Err(invalid(
            &at,
            format!("is a {}, not a brush", MaskKind::of(first).label()),
        ));
    }
    if masks::text(first, "What").as_deref() == Some("Mask/Aggregate") {
        if masks::uses_brush_table(first) {
            return Err(invalid(
                &at,
                "this brush keeps its strokes in Lightroom's .acr file, which can't be edited here yet",
            ));
        }
        // Strokes paint at their density; an erasing one has density 0.
        let value = if stroke.erase { 0.0 } else { density };
        let e = paint_entry(0, false, masks::new_sync_id(), value);
        match first.get_mut("Masks") {
            Some(Value::Seq(items)) => items.push(Value::Struct(e)),
            _ => {
                first.insert("Masks".into(), Value::Seq(vec![Value::Struct(e)]));
            }
        }
    } else {
        // An older file's brush: strokes straight in CorrectionMasks, each
        // carrying the part's combination.
        let sync_id = masks::text(first, "MaskSyncID").unwrap_or_default();
        let comb = Combination::of(first);
        let first_zero = masks::num(first, "MaskValue").unwrap_or(1.0) == 0.0;
        let (blend, _, inverted) = comb.stored();
        let value = match (stroke.erase, first_zero) {
            (false, false) => density,
            (false, true) => 0.0,
            (true, false) => 0.0,
            (true, true) => 1.0,
        };
        let e = paint_entry(blend, inverted, sync_id, value);
        comps.insert(range.end, Value::Struct(e));
    }
    Ok(adds)
}

/// `remove_mask`: a whole mask, or one part (the mask goes with its last part).
pub fn remove(
    next: &mut BTreeMap<String, Value>,
    mask: usize,
    part: Option<usize>,
) -> Result<(), Error> {
    let mut list = corrections(next);
    let c = correction_mut(&mut list, mask)?;
    let empty = match part {
        None => true,
        Some(p) => {
            let range = part_range(c, mask, p)?;
            let comps = components_mut(c);
            comps.drain(range);
            comps.is_empty()
        }
    };
    if empty {
        list.remove(mask);
    }
    store(next, list);
    Ok(())
}

/// `duplicate_mask`: a copy of a mask just after it, named "… copy", with
/// sync IDs of its own so Lightroom treats it as a separate mask.
pub fn duplicate(next: &mut BTreeMap<String, Value>, mask: usize) -> Result<(), Error> {
    let mut list = corrections(next);
    room_for_mask(&list)?;
    let mut copy = correction_mut(&mut list, mask)?.clone();
    room_for_parts(&list, masks::parts(masks::components(&copy)).len())?;
    room_for_paint(painted_all(&list), painted(&copy))?;
    copy.insert("CorrectionSyncID".into(), Value::Text(masks::new_sync_id()));
    let name = masks::text(&copy, "CorrectionName").unwrap_or_else(|| format!("Mask {}", mask + 1));
    copy.insert("CorrectionName".into(), Value::Text(format!("{name} copy")));
    // Strokes of one brush part share a MaskSyncID; keep them together.
    let mut ids = BTreeMap::new();
    for e in components_mut(&mut copy).iter_mut() {
        if let Value::Struct(e) = e
            && let Some(old) = masks::text(e, "MaskSyncID")
        {
            let id = ids.entry(old).or_insert_with(masks::new_sync_id).clone();
            e.insert("MaskSyncID".into(), Value::Text(id));
        }
    }
    let copies_corners = masks::polygon_corners(&copy) > 0;
    list.insert(mask + 1, Value::Struct(copy));
    if copies_corners {
        room_for_corners(&list)?;
    }
    store(next, list);
    Ok(())
}

/// `move_mask`: put a mask at position `to` (0-based), the others keeping
/// their order. The order is the panel's; Lightroom applies masks in it.
pub fn move_to(next: &mut BTreeMap<String, Value>, mask: usize, to: usize) -> Result<(), Error> {
    let mut list = corrections(next);
    correction_mut(&mut list, mask)?;
    if to >= list.len() {
        return Err(invalid(
            "to",
            format!("there are {} mask(s), numbered from 0", list.len()),
        ));
    }
    let m = list.remove(mask);
    list.insert(to, m);
    store(next, list);
    Ok(())
}

/// `move_mask` with a part: put that part at position `to` among the mask's
/// parts. Parts combine in order, so the first one must add.
pub fn move_part(
    next: &mut BTreeMap<String, Value>,
    mask: usize,
    part: usize,
    to: usize,
) -> Result<(), Error> {
    let mut list = corrections(next);
    let c = correction_mut(&mut list, mask)?;
    part_range(c, mask, part)?;
    let ranges = masks::parts(masks::components(c));
    if to >= ranges.len() {
        return Err(invalid(
            "to",
            format!("mask {mask} has {} part(s), numbered from 0", ranges.len()),
        ));
    }
    let comps = components_mut(c);
    let mut chunks: Vec<Vec<Value>> = ranges.iter().map(|r| comps[r.clone()].to_vec()).collect();
    let moved = chunks.remove(part);
    chunks.insert(to, moved);
    let adds = |chunk: &[Value]| match chunk.first() {
        Some(Value::Struct(m)) => masks::Combination::of(m).mode == masks::Mode::Add,
        _ => true,
    };
    if !adds(&chunks[0]) {
        return Err(invalid(
            "to",
            "the first part of a mask must add: subtract and intersect act on the parts before them",
        ));
    }
    *comps = chunks.concat();
    store(next, list);
    Ok(())
}

/// Masks from a preset or another photo join the current ones; a mask with
/// the same `CorrectionSyncID` is replaced. `amount` (0-2) scales their local
/// sliders, as Lightroom's preset Amount does. Masks past [`MAX_CORRECTIONS`]
/// or [`MAX_MASK_PASSES`] are left out; returns how many.
pub fn merge(next: &mut BTreeMap<String, Value>, incoming: &Value, amount: f64) -> usize {
    let Value::Seq(items) = incoming else {
        return 0;
    };
    let mut list = corrections(next);
    let mut left_out = 0;
    for item in items {
        let Value::Struct(c) = item else { continue };
        let mut c = c.clone();
        if amount != 1.0 {
            for s in LOCAL_SLIDERS.iter().filter(|s| s.scales) {
                if let Some(v) = masks::num(&c, s.tag) {
                    let ui = (v * s.scale * amount).clamp(s.min, s.max);
                    c.insert(s.tag.into(), number(ui / s.scale));
                }
            }
        }
        let id = masks::text(&c, "CorrectionSyncID");
        let same = |v: &Value| match v {
            Value::Struct(m) => id.is_some() && masks::text(m, "CorrectionSyncID") == id,
            _ => false,
        };
        let c = Value::Struct(c);
        let parts = parts_of(&c);
        match list.iter().position(same) {
            Some(i) if room_for_parts(&list, parts.saturating_sub(parts_of(&list[i]))).is_ok() => {
                list[i] = c
            }
            None if room_for_mask(&list).is_ok() && room_for_parts(&list, parts).is_ok() => {
                list.push(c)
            }
            _ => left_out += 1,
        }
    }
    store(next, list);
    left_out
}

#[cfg(test)]
mod tests;
