// SPDX-License-Identifier: GPL-3.0-or-later
//! Planning a command: what it would change, before any of it is applied.

use super::*;

use amb_presets::masks::{LEGACY_TAGS, MASK_TAG};
use amb_presets::retouch::{LEGACY_TAG, RETOUCH_TAG};

impl DevelopState {
    pub(super) fn plan(
        &self,
        cmd: &Command,
        next: &mut BTreeMap<String, Value>,
        clamped: &mut Vec<Clamp>,
        notes: &mut Vec<String>,
    ) -> Result<(), Error> {
        match cmd {
            Command::SetParam { name, value } => {
                // These lists skip the caps and ranges of their own commands.
                if [MASK_TAG, RETOUCH_TAG, LEGACY_TAG, "RedEyeInfo"].contains(&name.as_str())
                    || LEGACY_TAGS.iter().any(|(tag, _)| tag == name)
                {
                    return Err(Error::InvalidValue {
                        name: name.clone(),
                        reason: "Masks, spots and red eyes change through their own commands (add_mask, add_spot, add_red_eye, …)."
                            .into(),
                    });
                }
                // An old name sets the setting Lightroom names it by.
                let info = known(name)?;
                let v = convert::value_from_command(&info, value, clamped)?;
                next.insert(info.name.clone(), v);
                keep_blending(&info.name, &self.settings, next);
                after_set(&info.name, next, notes)?;
            }
            Command::SetFilmStock { id } => film_stock(id, next, notes)?,
            Command::AdjustParam { name, delta } => {
                self.plan_adjust(name, delta, next, clamped, notes)?;
            }
            Command::ResetParam { name } => {
                let name = color_grading::current_name(name);
                if !self.settings.contains_key(name) {
                    known(name)?;
                }
                next.remove(name);
                if name == "CameraProfile" {
                    looks::profile_changed(next);
                }
            }
            Command::ResetGroup { group } => {
                known_group(group)?;
                next.retain(|name, _| group_of(name).as_deref() != Some(group.as_str()));
            }
            Command::ResetAll => next.clear(),
            Command::ApplySnapshot { name } => {
                *next = self.snapshot(name)?.settings.clone();
            }
            Command::ApplyPreset { .. } => plan_preset(cmd, next, clamped, notes)?,
            Command::AddMask {
                kind,
                mask,
                mode,
                values,
                adjust,
            } => {
                masks::add(next, kind, *mask, mode.as_deref(), values.as_ref(), clamped)?;
                if let Some(adjust) = adjust {
                    let Some(new) = mask.is_none().then(|| masks::count(next) - 1) else {
                        return Err(Error::InvalidValue {
                            name: "adjust".into(),
                            reason: "is for a new mask; change an existing one with set_mask"
                                .into(),
                        });
                    };
                    masks::set(next, new, None, adjust, clamped)?;
                }
            }
            Command::SetMask { mask, part, values } => {
                masks::set(next, *mask, *part, values, clamped)?;
            }
            Command::PaintMask {
                mask,
                part,
                mode,
                points,
                size,
                feather,
                flow,
                density,
                erase,
                dabs,
                auto_mask,
            } => {
                let stroke = masks::Stroke {
                    dabs: dabs.as_deref(),
                    points,
                    size: *size,
                    feather: *feather,
                    flow: *flow,
                    density: *density,
                    erase: *erase,
                    auto: *auto_mask,
                };
                masks::paint(next, *mask, *part, mode.as_deref(), &stroke, clamped)?;
            }
            Command::RemoveMask { mask, part } => masks::remove(next, *mask, *part)?,
            Command::DuplicateMask { mask } => masks::duplicate(next, *mask)?,
            Command::MoveMask {
                mask,
                part: None,
                to,
            } => masks::move_to(next, *mask, *to)?,
            Command::MoveMask {
                mask,
                part: Some(part),
                to,
            } => masks::move_part(next, *mask, *part, *to)?,
            Command::AddSpot { .. } => plan_add_spot(cmd, next, clamped)?,
            Command::SetSpot { spot, values } => spots::set(next, *spot, values, clamped)?,
            Command::RemoveSpot { spot } => spots::remove(next, *spot)?,
            Command::AddRedEye {
                at,
                size,
                pet,
                pupil_size,
                darken,
                catchlight,
            } => {
                let eye = red_eyes::NewEye {
                    at: *at,
                    size: *size,
                    pet: *pet,
                    pupil_size: *pupil_size,
                    darken: *darken,
                    catchlight: *catchlight,
                };
                red_eyes::add(next, &eye, clamped)?;
            }
            Command::SetRedEye { eye, values } => red_eyes::set(next, *eye, values, clamped)?,
            Command::RemoveRedEye { eye } => red_eyes::remove(next, *eye)?,
            Command::Undo
            | Command::Redo
            | Command::SaveSnapshot { .. }
            | Command::RenameSnapshot { .. }
            | Command::DeleteSnapshot { .. } => unreachable!("handled by execute"),
        }
        Ok(())
    }

    fn plan_adjust(
        &self,
        name: &str,
        delta: &f64,
        next: &mut BTreeMap<String, Value>,
        clamped: &mut Vec<Clamp>,
        notes: &mut Vec<String>,
    ) -> Result<(), Error> {
        let info = known(name)?;
        let name = &info.name;
        if info.kind != "number" {
            return Err(Error::WrongKind {
                name: name.clone(),
                expected: "a numeric setting for adjust_param".into(),
                got: format!("a {} setting", info.kind),
            });
        }
        if !delta.is_finite() {
            return Err(Error::InvalidValue {
                name: name.clone(),
                reason: "delta must be a finite number".into(),
            });
        }
        // A non-numeric or non-finite stored value ("NaN") counts as unset.
        let base = match self.settings.get(name).and_then(convert::finite) {
            Some(v) => v,
            None => light_source_number(&self.settings, name)
                .or_else(|| Registry::builtin().numeric_default(name))
                .ok_or_else(|| Error::NoBase { name: name.clone() })?,
        };
        let sum = base + delta;
        if !sum.is_finite() {
            return Err(Error::InvalidValue {
                name: name.clone(),
                reason: format!("{base} + {delta} is not a finite number"),
            });
        }
        let v = convert::clamp_number(&info, sum, clamped);
        next.insert(name.clone(), Value::Number(v));
        keep_blending(name, &self.settings, next);
        after_set(name, next, notes)?;
        Ok(())
    }
}

/// `ApplyPreset`: the preset file's settings at `amount` percent, by group.
fn plan_preset(
    cmd: &Command,
    next: &mut BTreeMap<String, Value>,
    clamped: &mut Vec<Clamp>,
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    let Command::ApplyPreset {
        path,
        amount,
        include_groups,
        exclude_groups,
    } = cmd
    else {
        unreachable!("plan matches ApplyPreset")
    };
    if !amount.is_finite() || !(0.0..=200.0).contains(amount) {
        return Err(Error::InvalidValue {
            name: "amount".into(),
            reason: format!("{amount} is outside 0-200 (percent)"),
        });
    }
    for g in include_groups.iter().chain(exclude_groups).flatten() {
        known_group(g)?;
    }
    let preset =
        Preset::from_path(Path::new(path)).map_err(|e| Error::Load(format!("{path}: {e}")))?;
    if *amount != 100.0 && !preset.supports_amount() {
        notes.push(format!(
            "preset does not declare SupportsAmount; applied at {amount}% anyway"
        ));
    }
    let mut filtered = BTreeMap::new();
    let mut unknown = Vec::new();
    let mut unwritable = Vec::new();
    let mut rejected = Vec::new();
    for (name, value) in &preset.settings {
        let group = group_of(name);
        let keep = match group.as_deref() {
            _ if name.starts_with(PRESET_SKIPPED_PREFIX) => false,
            Some(g) if PRESET_SKIPPED_GROUPS.contains(&g) => false,
            Some("process") => PRESET_PROCESS_TAGS.contains(&name.as_str()),
            _ => true,
        };
        let included = match (include_groups, group.as_deref()) {
            (Some(inc), Some(g)) => inc.iter().any(|i| i == g),
            (Some(_), None) => false,
            (None, _) => true,
        };
        let excluded = exclude_groups
            .as_ref()
            .is_some_and(|ex| group.as_deref().is_some_and(|g| ex.iter().any(|e| e == g)));
        if !(keep && included && !excluded) {
            continue;
        }
        let value = convert::normalise(name, value.clone());
        match Registry::builtin().lookup(name) {
            // A sidecar can't hold it (`xmp_writer::is_xml_name`).
            None if !amb_presets::xmp_writer::is_xml_name(name) => unwritable.push(name.clone()),
            None => {
                unknown.push(name.clone());
                filtered.insert(name.clone(), value);
            }
            // Same kind checks and range clamping as set_param.
            Some(info) => match preset_value(&info, value, clamped) {
                Ok(v) => {
                    filtered.insert(name.clone(), v);
                }
                Err(e) => rejected.push(e.to_string()),
            },
        }
    }
    if !unknown.is_empty() {
        notes.push(format!(
            "copied {} setting(s) unknown to the registry without validation: {}",
            unknown.len(),
            unknown.join(", ")
        ));
    }
    if !unwritable.is_empty() {
        notes.push(format!(
            "skipped {} setting(s) whose names a sidecar can't hold: {:?}",
            unwritable.len(),
            unwritable
        ));
    }
    // Masks join the photo's own, as in Lightroom.
    if let Some(incoming) = filtered.remove(amb_presets::masks::MASK_TAG) {
        let left_out = masks::merge(next, &incoming, amount / 100.0);
        if left_out > 0 {
            notes.push(format!(
                "{left_out} mask(s) left out: an edit holds at most {} masks with {} parts in all",
                masks::MAX_CORRECTIONS,
                masks::MAX_MASK_PASSES
            ));
        }
    }
    let unscaled = apply_amount(next, &filtered, amount / 100.0, clamped, &mut rejected);
    if !rejected.is_empty() {
        notes.push(format!(
            "skipped {} invalid preset value(s): {}",
            rejected.len(),
            rejected.join("; ")
        ));
    }
    if !unscaled.is_empty() {
        notes.push(format!(
            "copied {} unscaled at {amount}%: no fixed default to scale from \
                 (white balance depends on the image)",
            unscaled.join(", ")
        ));
    }
    Ok(())
}

/// `AddSpot`: a new heal or clone spot.
fn plan_add_spot(
    cmd: &Command,
    next: &mut BTreeMap<String, Value>,
    clamped: &mut Vec<Clamp>,
) -> Result<(), Error> {
    let Command::AddSpot {
        at,
        radius,
        kind,
        source,
        source_auto,
        feather,
        opacity,
        points,
        separate,
    } = cmd
    else {
        unreachable!("plan matches AddSpot")
    };
    let spot = spots::NewSpot {
        points: points.as_deref(),
        separate: *separate,
        kind: kind.as_deref(),
        at: *at,
        radius: *radius,
        source: *source,
        source_auto: *source_auto,
        feather: *feather,
        opacity: *opacity,
    };
    spots::add(next, &spot, clamped)
}

/// Validate a (normalised) preset value for a registry tag the way set_param
/// validates a command value: scalars (numbers, switches, enums) go through
/// [`convert::value_from_command`], so wrong kinds and out-of-set enum values
/// are refused and numbers are clamped to the range (and reported). Curves,
/// sequences, structs and text are taken as they are, as before.
fn preset_value(info: &TagInfo, value: Value, clamped: &mut Vec<Clamp>) -> Result<Value, Error> {
    if !matches!(info.kind.as_str(), "number" | "bool" | "enum") {
        return Ok(value);
    }
    // A non-finite number serialises as null and is refused like any wrong kind.
    let json = serde_json::to_value(&value).unwrap_or_default();
    convert::value_from_command(info, &json, clamped)
}

/// Apply validated preset values on top of `next` at `fraction` (1.0 = 100%),
/// as Lightroom does (`amb_presets::amount`): each setting replaces the
/// photo's own; numbers scale from their default, are rounded and clamped
/// (the clamping reported); hues, Balance, Blending and Grain Size are set as
/// they are; curves blend toward the straight line. At 0 the scaled numbers
/// are their defaults. Numbers with no fixed default (Temperature, Tint) are
/// copied unscaled; their names are returned.
fn apply_amount(
    next: &mut BTreeMap<String, Value>,
    preset: &BTreeMap<String, Value>,
    fraction: f64,
    clamped: &mut Vec<Clamp>,
    rejected: &mut Vec<String>,
) -> Vec<String> {
    let mut unscaled = Vec::new();
    let registry = Registry::builtin();
    for (name, target) in preset {
        let value = match amb_presets::amount::scale(name, target, fraction, registry) {
            amb_presets::amount::Scaled::NoDefault(v) => {
                unscaled.push(name.clone());
                v
            }
            amb_presets::amount::Scaled::Set(Value::Number(raw)) => {
                if !raw.is_finite() {
                    rejected.push(format!("{name}: scaling to {fraction}x overflows"));
                    continue;
                }
                match registry.lookup(name).filter(|i| i.kind == "number") {
                    Some(info) => Value::Number(convert::clamp_number(&info, raw, clamped)),
                    None => Value::Number(raw),
                }
            }
            amb_presets::amount::Scaled::Set(v) => v,
        };
        next.insert(name.clone(), value);
    }
    unscaled
}

/// `set_film_stock`: the stock's id and its grain and glow, together.
fn film_stock(
    id: &str,
    next: &mut BTreeMap<String, Value>,
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    let t = amb_presets::stocks::texture(id).ok_or_else(|| Error::InvalidValue {
        name: "amb:FilmStock".into(),
        reason: format!("no film stock {id:?}; `amb negative stocks` lists them"),
    })?;
    next.insert(
        "amb:FilmStock".into(),
        Value::Text(id.trim().to_ascii_lowercase()),
    );
    for (name, v) in [
        ("GrainAmount", t.grain_amount),
        ("GrainSize", t.grain_size),
        ("GrainFrequency", t.grain_roughness),
        ("amb:Halation", t.halation),
        ("amb:Bloom", t.bloom),
    ] {
        next.insert(name.into(), Value::Number(v));
    }
    next.insert("amb:GrainFilm".into(), Value::Bool(t.grain_amount > 0.0));
    notes.push(format!(
        "{id} sets grain {}, halation {} and bloom {}; change them after",
        t.grain_amount, t.halation, t.bloom
    ));
    Ok(())
}

/// A colour grading change writes the Blending Lightroom was applying, when
/// none is written: otherwise a photo with only split toning would turn into
/// old split toning in Lightroom (Blending 100), or out of it here.
fn keep_blending(name: &str, before: &BTreeMap<String, Value>, next: &mut BTreeMap<String, Value>) {
    if color_grading::is_grading(name) && !next.contains_key("ColorGradeBlending") {
        let b = color_grading::blending(before);
        next.insert("ColorGradeBlending".into(), Value::Number(b));
    }
}

/// The Temperature or Tint a light source's name stands for, when
/// `WhiteBalance` names one ([`white_balance::LIGHT_SOURCES`]).
fn light_source_number(settings: &BTreeMap<String, Value>, name: &str) -> Option<f64> {
    let source = settings
        .get("WhiteBalance")
        .and_then(Value::as_str)
        .and_then(white_balance::light_source)?;
    match name {
        "Temperature" => Some(source.temperature),
        "Tint" => Some(source.tint),
        _ => None,
    }
}

/// Side effects Lightroom applies when a slider moves, plus guidance notes.
///
/// A light source's name (Daylight to Flash) brings its Temperature and Tint,
/// as Lightroom's menu writes them: numbers beside a name are what renders, so
/// old ones would win over the name. Moving Temperature or Tint under a light
/// source switches to Custom, the other slider keeping the light source's
/// number, so a name never stands beside numbers that aren't its own.
///
/// Moving Temperature or Tint under As Shot/Auto switches WhiteBalance to
/// Custom. Lightroom keeps the as-shot value of the other slider, but that
/// value lives in the raw file, not in the settings, so this layer cannot fill
/// it in: a Custom white balance without Temperature is not rendered at all,
/// and one without Tint renders with tint 0. Tint alone is therefore refused,
/// and Temperature alone carries a warning.
fn after_set(
    name: &str,
    next: &mut BTreeMap<String, Value>,
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    let source = |next: &BTreeMap<String, Value>| {
        next.get("WhiteBalance")
            .and_then(Value::as_str)
            .and_then(white_balance::light_source)
    };
    if name == "CameraProfile" {
        looks::profile_changed(next);
    }
    if name == "WhiteBalance"
        && let Some(source) = source(next)
    {
        next.insert("Temperature".into(), Value::Number(source.temperature));
        next.insert("Tint".into(), Value::Number(source.tint));
        notes.push(format!(
            "Temperature set to {} and Tint to {}: Lightroom's numbers for {:?}",
            source.temperature, source.tint, source.name
        ));
    }
    if matches!(name, "Temperature" | "Tint")
        && let Some(source) = source(next)
    {
        for (tag, v) in [("Temperature", source.temperature), ("Tint", source.tint)] {
            if next.get(tag).and_then(convert::finite).is_none() {
                next.insert(tag.into(), Value::Number(v));
            }
        }
        next.insert("WhiteBalance".into(), Value::Text("Custom".into()));
        notes.push(format!(
            "WhiteBalance set to \"Custom\": {name} moved off the numbers of {:?} (as Lightroom does when the slider moves)",
            source.name
        ));
    }
    // Relative white balance (rendered images) has a neutral 0, so moving
    // either slider simply switches to Custom.
    if matches!(name, "IncrementalTemperature" | "IncrementalTint")
        && matches!(
            next.get("WhiteBalance").and_then(Value::as_str),
            None | Some("As Shot") | Some("Auto")
        )
    {
        next.insert("WhiteBalance".into(), Value::Text("Custom".into()));
    }
    if matches!(name, "Temperature" | "Tint") {
        let mode = next.get("WhiteBalance").and_then(Value::as_str);
        if matches!(mode, None | Some("As Shot") | Some("Auto")) {
            let has = |n: &str| next.get(n).and_then(convert::finite).is_some();
            let (has_temperature, has_tint) = (has("Temperature"), has("Tint"));
            if !has_temperature {
                return Err(Error::InvalidValue {
                    name: name.to_string(),
                    reason: format!(
                        "white balance is {}, so Tint needs a Temperature to switch to Custom; \
                         set Temperature first (in the same batch, before Tint), e.g. the as-shot \
                         temperature that `amb render` prints",
                        mode.unwrap_or("As Shot")
                    ),
                });
            }
            next.insert("WhiteBalance".into(), Value::Text("Custom".into()));
            notes.push(format!(
                "WhiteBalance set to \"Custom\" so that {name} takes effect (as Lightroom does when the slider moves)"
            ));
            if !has_tint {
                notes.push(
                    "Tint is not set, so the photo keeps its as-shot tint; set Tint to change it \
                     (`amb render` prints the as-shot values, e.g. `as shot: 5150 K, tint +4`)"
                        .into(),
                );
            }
        }
    }
    if group_of(name).as_deref() == Some("tone_legacy") {
        let modern = match name {
            "Exposure" => "Exposure2012",
            "Contrast" => "Contrast2012",
            "Shadows" => "Blacks2012 (legacy Shadows is the old Blacks slider)",
            "HighlightRecovery" => "Highlights2012",
            "FillLight" => "Shadows2012",
            "Clarity" => "Clarity2012",
            _ => "Exposure2012 and the tone curve",
        };
        notes.push(format!(
            "{name} is a legacy PV2010/PV2003 control; current process versions use {modern}"
        ));
    }
    Ok(())
}
