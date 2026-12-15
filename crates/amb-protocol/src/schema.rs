// SPDX-License-Identifier: GPL-3.0-or-later
//! JSON Schemas (draft 2020-12) for [`Command`](crate::Command) and
//! [`Query`](crate::Query), hand-written to match their serde form.

use serde_json::{Value, json};

use crate::catalog::Catalog;

const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

fn group_enum() -> Value {
    let names: Vec<&str> = Catalog::builtin()
        .groups()
        .iter()
        .map(|g| g.name.as_str())
        .collect();
    json!({ "type": "string", "enum": names })
}

fn name_prop() -> Value {
    json!({
        "type": "string",
        "minLength": 1,
        "description": "Camera Raw setting (crs:) name, e.g. \"Exposure2012\". See docs/ai/settings-reference.md or `amb settings reference`."
    })
}

fn variant(
    tag_field: &str,
    tag: &str,
    description: &str,
    props: Value,
    required: &[&str],
) -> Value {
    let mut properties = serde_json::Map::new();
    properties.insert(tag_field.into(), json!({ "const": tag }));
    if let Value::Object(p) = props {
        properties.extend(p);
    }
    let mut req = vec![tag_field];
    req.extend_from_slice(required);
    json!({
        "title": tag,
        "description": description,
        "type": "object",
        "properties": properties,
        "required": req,
        "additionalProperties": false,
    })
}

fn mask_index() -> Value {
    json!({ "type": "integer", "minimum": 0, "description": "Mask position from 0, as list_masks shows it." })
}

fn part_index() -> Value {
    json!({ "type": "integer", "minimum": 0, "description": "Part position within the mask, from 0." })
}

fn mode_prop() -> Value {
    json!({ "type": "string", "enum": ["add", "subtract", "intersect"], "description": "How the part joins the mask built so far (default add)." })
}

fn part_values() -> Value {
    json!({
        "type": "object",
        "description": "Part settings. Linear: ZeroX, ZeroY (no effect), FullX, FullY (full effect). Radial: Top, Left, Bottom, Right (the ellipse's box; turned, its corners after the turn, as Lightroom keeps them, so Left may pass Right: send them with Angle), Angle (degrees, clockwise), Feather (0-100). Luminance: LumRange [none below, full from, full to, none above], 0-1. Color: ColorSamples [[x, y], ...], ColorAmount (refine, 0-100). Polygon: points [[x, y], ...] (3 or more corners), feather (the soft edge, a fraction of the photo's width, 0-0.2, default 0.01). Any part: invert, active, name.",
        "properties": {
            "ZeroX": { "type": "number" }, "ZeroY": { "type": "number" },
            "FullX": { "type": "number" }, "FullY": { "type": "number" },
            "Top": { "type": "number" }, "Left": { "type": "number" },
            "Bottom": { "type": "number" }, "Right": { "type": "number" },
            "Angle": { "type": "number", "minimum": -180, "maximum": 180 },
            "Feather": { "type": "number", "minimum": 0, "maximum": 100 },
            "LumRange": { "type": ["array", "string"] },
            "ColorSamples": { "type": "array", "items": { "type": "array", "items": { "type": "number" } } },
            "ColorAmount": { "type": "number", "minimum": 0, "maximum": 100 },
            "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } } },
            "feather": { "type": "number", "minimum": 0, "maximum": 0.2 },
            "mode": { "type": "string", "enum": ["add", "subtract", "intersect"] },
            "invert": { "type": "boolean" },
            "active": { "type": "boolean" },
            "name": { "type": "string" }
        },
        "additionalProperties": false
    })
}

/// Schema for one command object.
pub fn command_schema() -> Value {
    let groups = group_enum();
    json!({
        "$schema": DIALECT,
        "title": "Ambrotype command",
        "description": "One undoable edit of the develop settings. Every command returns a diff ({name, before, after}); numbers are clamped to the setting's range and the clamping is reported.",
        "oneOf": [
            variant("cmd", "set_param", "Set a setting to an absolute value.", json!({
                "name": name_prop(),
                "value": {
                    "description": "Number for sliders (numeric strings like \"+0.5\" accepted), boolean for switches, string for text/enum settings, [[input, output], ...] on a 0-255 scale for point curves.",
                    "type": ["number", "string", "boolean", "array", "object"]
                }
            }), &["name", "value"]),
            variant("cmd", "set_film_stock", "Pick a film stock (ids: `amb negative stocks`): sets amb:FilmStock and the stock's grain, halation and bloom in one undo step. set_param amb:FilmStock does the same.", json!({
                "id": { "type": "string", "description": "A stock id, e.g. \"cinema-500t\"." }
            }), &["id"]),
            variant("cmd", "adjust_param", "Add a delta to a numeric setting (starting from its current value, or its default when unset).", json!({
                "name": name_prop(),
                "delta": { "type": "number" }
            }), &["name", "delta"]),
            variant("cmd", "reset_param", "Remove a setting so its default applies.", json!({
                "name": name_prop()
            }), &["name"]),
            variant("cmd", "reset_group", "Remove every setting of one registry group.", json!({
                "group": groups
            }), &["group"]),
            variant("cmd", "reset_all", "Remove every setting: the photo back to its defaults, as one undo step.", json!({}), &[]),
            variant("cmd", "apply_preset", "Apply a preset file (.xmp, .lrtemplate, or a file with embedded XMP). Preset metadata (name, UUID, ...) is never copied. Values are validated like set_param: numbers are clamped (and the clamping reported), values of the wrong kind are skipped with a note.", json!({
                "path": { "type": "string", "minLength": 1 },
                "amount": { "type": "number", "minimum": 0, "maximum": 200, "default": 100, "description": "Preset strength in percent." },
                "include_groups": { "type": "array", "items": groups, "description": "Only apply settings of these groups." },
                "exclude_groups": { "type": "array", "items": groups, "description": "Never apply settings of these groups." }
            }), &["path"]),
            variant("cmd", "add_mask", "Add a mask: a linear or radial gradient, a luminance or colour range, or a polygon (values: points, feather). With `mask`, add it as a new part of that mask instead, joined by `mode`. Masks are stored in Lightroom's MaskGroupBasedCorrections. Positions are fractions of the uncropped photo in its stored (sensor) orientation.", json!({
                "kind": { "type": "string", "enum": crate::masks::ADD_KINDS },
                "mask": mask_index(),
                "mode": mode_prop(),
                "values": part_values(),
                "adjust": { "type": "object", "description": "For a new mask (without `mask`): its local sliders, as set_mask takes them (\"Exposure\": EV; the others -100..100)." }
            }), &["kind"]),
            variant("cmd", "set_mask", "Change a mask. Without `part`: its local sliders in UI units (\"LocalExposure2012\" or \"Exposure\": EV -4..4; the others -100..100), \"name\", \"active\", \"amount\" (0-100). With `part`: that part's geometry and its mode, invert, active, name.", json!({
                "mask": mask_index(),
                "part": part_index(),
                "values": { "type": "object", "description": "Keys to change. Mask: name, active, amount, Local* sliders (see list_masks). Part: see add_mask values." }
            }), &["mask", "values"]),
            variant("cmd", "paint_mask", "Paint a brush stroke through `points`. Without `part`, start a new brush part (in a new mask without `mask`); with `part`, add to that brush part; `erase` removes paint from it.", json!({
                "mask": mask_index(),
                "part": part_index(),
                "mode": mode_prop(),
                "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "[[x, y], ...] fractions of the uncropped photo; gaps are filled with dabs." },
                "size": { "type": "number", "minimum": 0.001, "maximum": 0.5, "default": 0.05, "description": "Brush radius as a fraction of the photo's width (stored orientation)." },
                "feather": { "type": "number", "minimum": 0, "maximum": 100, "default": 50 },
                "flow": { "type": "number", "minimum": 1, "maximum": 100, "default": 100 },
                "density": { "type": "number", "minimum": 1, "maximum": 100, "default": 100 },
                "erase": { "type": "boolean", "default": false },
                "auto_mask": { "type": "boolean", "default": false, "description": "Auto mask: the stroke keeps to the colour under each dab, so it stops at edges." },
                "dabs": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "Dabs of their own instead of a stroke: [[x, y, radius], ...], radius a fraction of the width (an outline covered, as Select Object makes)." }
            }), &["points"]),
            variant("cmd", "remove_mask", "Remove a mask, or one of its parts (removing the last part removes the mask).", json!({
                "mask": mask_index(),
                "part": part_index()
            }), &["mask"]),
            variant("cmd", "duplicate_mask", "Copy a mask (its parts and sliders), placing the copy just after it.", json!({
                "mask": mask_index()
            }), &["mask"]),
            variant("cmd", "move_mask", "Move a mask to another position in the list, or with part, one of its parts among its parts (they combine in order; the first must add). The others keep their order.", json!({
                "mask": mask_index(),
                "part": part_index(),
                "to": { "type": "integer", "minimum": 0, "description": "New position from 0." }
            }), &["mask", "to"]),
            variant("cmd", "add_spot", "Add a round spot that heals (matches the surroundings) or clones (copies as is) a donor area onto it, or removes what is there (kind remove: AI Remove fills it with what belongs there, from its model, else heals it). Stored in Lightroom's RetouchAreas.", json!({
                "at": { "type": "array", "items": { "type": "number" }, "description": "[x, y] centre, fractions of the uncropped photo in stored orientation." },
                "radius": { "type": "number", "minimum": 0.001, "maximum": 0.5, "default": 0.02, "description": "Fraction of the photo's width." },
                "kind": { "type": "string", "enum": ["heal", "clone", "remove"], "default": "heal" },
                "source": { "type": "array", "items": { "type": "number" }, "description": "[x, y] donor centre; searched for when absent." },
                "source_auto": { "type": "boolean", "default": false, "description": "The source came from a search (Lightroom's auto)." },
                "feather": { "type": "number", "minimum": 0, "maximum": 100, "default": 50 },
                "opacity": { "type": "number", "minimum": 1, "maximum": 100, "default": 100 },
                "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "A brushed spot: [[x, y], ...] along the stroke (gaps are filled with dabs); radius is the brush's." },
                "separate": { "type": "boolean", "default": false, "description": "With points: each point is a dab of its own, not a stroke (an outline covered by dabs)." }
            }), &["at"]),
            variant("cmd", "set_spot", "Change a spot: at, radius, source (null to search again), kind, feather, opacity, active.", json!({
                "spot": { "type": "integer", "minimum": 0, "description": "Spot position from 0, as list_spots shows it." },
                "values": { "type": "object" }
            }), &["spot", "values"]),
            variant("cmd", "remove_spot", "Remove a spot.", json!({
                "spot": { "type": "integer", "minimum": 0 }
            }), &["spot"]),
            variant("cmd", "add_red_eye", "Correct a red eye (or with pet a pet's glowing eye): the flash's colour is taken out of the pupil and it goes dark. `amb red-eye` finds the pupil at a point and gives this command. Stored in Lightroom's RedEyeInfo.", json!({
                "at": { "type": "array", "items": { "type": "number" }, "description": "[x, y] pupil centre, fractions of the uncropped photo in stored orientation." },
                "size": { "type": "array", "items": { "type": "number" }, "description": "[x, y] the pupil's radius, as a fraction of the photo's width and of its height (0.0002 to 0.25)." },
                "pet": { "type": "boolean", "default": false, "description": "A pet's eye: any colour of glow." },
                "pupil_size": { "type": "number", "minimum": 0, "maximum": 100, "default": 50, "description": "How much of the eye goes dark, against size (50 is size itself)." },
                "darken": { "type": "number", "minimum": 0, "maximum": 100, "default": 50 },
                "catchlight": { "type": "boolean", "default": true, "description": "Draw a catchlight in a pet's eye." }
            }), &["at", "size"]),
            variant("cmd", "set_red_eye", "Change a corrected eye: at, size, pet, pupil_size, darken, catchlight, catchlight_at ([x, y] in the pupil's box, 0.5 the middle).", json!({
                "eye": { "type": "integer", "minimum": 0, "description": "Eye position from 0, as list_red_eyes shows it." },
                "values": { "type": "object" }
            }), &["eye", "values"]),
            variant("cmd", "remove_red_eye", "Remove a red eye correction.", json!({
                "eye": { "type": "integer", "minimum": 0 }
            }), &["eye"]),
            variant("cmd", "save_snapshot", "Keep the current settings as a named snapshot, kept with the photo (replaces a snapshot of that name; at most 50 snapshots, names up to 200 characters). One undoable step, as are rename_snapshot and delete_snapshot.", json!({
                "name": snapshot_name()
            }), &["name"]),
            variant("cmd", "apply_snapshot", "Set every setting to a snapshot's (one undoable step).", json!({
                "name": snapshot_name()
            }), &["name"]),
            variant("cmd", "rename_snapshot", "Rename a snapshot.", json!({
                "name": snapshot_name(),
                "to": snapshot_name()
            }), &["name", "to"]),
            variant("cmd", "delete_snapshot", "Delete a snapshot.", json!({
                "name": snapshot_name()
            }), &["name"]),
            variant("cmd", "undo", "Revert the most recent command.", json!({}), &[]),
            variant("cmd", "redo", "Re-apply the most recently undone command.", json!({}), &[]),
        ]
    })
}

fn snapshot_name() -> Value {
    json!({ "type": "string", "minLength": 1, "description": "Snapshot name, as list_snapshots shows it (at most 200 characters)." })
}

/// Schema for one query object.
pub fn query_schema() -> Value {
    let groups = group_enum();
    json!({
        "$schema": DIALECT,
        "title": "Ambrotype query",
        "description": "A read-only request about the develop settings.",
        "oneOf": [
            variant("query", "get_param", "Current value, default, effective value and range of one setting.", json!({
                "name": name_prop()
            }), &["name"]),
            variant("query", "list_params", "Settings with current values. Without group: only settings present in the state; with group: every setting of the group. only_set overrides.", json!({
                "group": groups,
                "only_set": { "type": "boolean" }
            }), &[]),
            variant("query", "describe", "Full documentation of one setting plus its current value.", json!({
                "name": name_prop()
            }), &["name"]),
            variant("query", "list_groups", "All setting groups with labels, descriptions and counts.", json!({}), &[]),
            variant("query", "list_spots", "Every spot: kind, position, radius, source, feather, opacity.", json!({}), &[]),
            variant("query", "list_red_eyes", "Every corrected red or pet eye: position, pupil size, sliders, and whether red eye correction is on.", json!({}), &[]),
            variant("query", "list_snapshots", "The snapshots: name, number of settings, and whether each matches the current settings.", json!({}), &[]),
            variant("query", "list_masks", "Every mask with its name, amount, local sliders (UI units) and parts (kind, mode, invert, geometry).", json!({}), &[]),
        ]
    })
}

/// One document with both schemas under `$defs`; the root accepts a command,
/// an array of commands, or a query.
pub fn protocol_schema() -> Value {
    let strip = |mut v: Value| {
        if let Value::Object(m) = &mut v {
            m.remove("$schema");
        }
        v
    };
    json!({
        "$schema": DIALECT,
        "title": "Ambrotype protocol",
        "description": "Commands and queries over Camera Raw develop settings. Used by `amb edit --commands` (a command or an array of commands) and `amb query --queries`.",
        "$defs": {
            "Command": strip(command_schema()),
            "CommandList": { "type": "array", "items": { "$ref": "#/$defs/Command" } },
            "Query": strip(query_schema()),
            "QueryList": { "type": "array", "items": { "$ref": "#/$defs/Query" } },
        },
        "anyOf": [
            { "$ref": "#/$defs/Command" },
            { "$ref": "#/$defs/CommandList" },
            { "$ref": "#/$defs/Query" },
            { "$ref": "#/$defs/QueryList" },
        ]
    })
}

#[cfg(test)]
mod tests {
    //! A minimal validator for the subset of JSON Schema used above, so the
    //! schemas are checked against real serialised commands without pulling in
    //! a schema crate.
    use super::*;
    use crate::command::{Command, Query};

    fn type_ok(t: &str, v: &Value) -> bool {
        match t {
            "object" => v.is_object(),
            "array" => v.is_array(),
            "string" => v.is_string(),
            "number" => v.is_number(),
            "integer" => v.is_u64() || v.is_i64(),
            "boolean" => v.is_boolean(),
            "null" => v.is_null(),
            other => panic!("unsupported type {other}"),
        }
    }

    fn validate(schema: &Value, root: &Value, v: &Value) -> bool {
        let s = schema.as_object().expect("schema object");
        if let Some(r) = s.get("$ref") {
            let path = r.as_str().unwrap().trim_start_matches("#/");
            let target = path.split('/').fold(root, |node, key| &node[key]);
            return validate(target, root, v);
        }
        for key in s.keys() {
            assert!(
                [
                    "$schema",
                    "$defs",
                    "title",
                    "description",
                    "type",
                    "const",
                    "enum",
                    "properties",
                    "required",
                    "additionalProperties",
                    "oneOf",
                    "anyOf",
                    "items",
                    "minimum",
                    "maximum",
                    "default",
                    "minLength",
                    "$ref",
                ]
                .contains(&key.as_str()),
                "unsupported keyword {key}"
            );
        }
        if let Some(t) = s.get("type") {
            let ok = match t {
                Value::String(t) => type_ok(t, v),
                Value::Array(ts) => ts.iter().any(|t| type_ok(t.as_str().unwrap(), v)),
                _ => panic!("bad type"),
            };
            if !ok {
                return false;
            }
        }
        if let Some(c) = s.get("const") {
            if c != v {
                return false;
            }
        }
        if let Some(e) = s.get("enum") {
            if !e.as_array().unwrap().contains(v) {
                return false;
            }
        }
        if let (Some(min), Some(n)) = (s.get("minimum"), v.as_f64()) {
            if n < min.as_f64().unwrap() {
                return false;
            }
        }
        if let (Some(max), Some(n)) = (s.get("maximum"), v.as_f64()) {
            if n > max.as_f64().unwrap() {
                return false;
            }
        }
        if let (Some(min), Some(text)) = (s.get("minLength"), v.as_str()) {
            if (text.chars().count() as u64) < min.as_u64().unwrap() {
                return false;
            }
        }
        if let Some(obj) = v.as_object() {
            let props = s.get("properties").and_then(Value::as_object);
            if let Some(req) = s.get("required") {
                for r in req.as_array().unwrap() {
                    if !obj.contains_key(r.as_str().unwrap()) {
                        return false;
                    }
                }
            }
            for (k, val) in obj {
                match props.and_then(|p| p.get(k)) {
                    Some(ps) => {
                        if !validate(ps, root, val) {
                            return false;
                        }
                    }
                    None if s.get("additionalProperties") == Some(&Value::Bool(false)) => {
                        return false;
                    }
                    None => {}
                }
            }
        }
        if let (Some(items), Some(arr)) = (s.get("items"), v.as_array()) {
            if !arr.iter().all(|i| validate(items, root, i)) {
                return false;
            }
        }
        if let Some(one) = s.get("oneOf") {
            let n = one
                .as_array()
                .unwrap()
                .iter()
                .filter(|sub| validate(sub, root, v))
                .count();
            if n != 1 {
                return false;
            }
        }
        if let Some(any) = s.get("anyOf") {
            if !any
                .as_array()
                .unwrap()
                .iter()
                .any(|sub| validate(sub, root, v))
            {
                return false;
            }
        }
        true
    }

    fn all_commands() -> Vec<Command> {
        vec![
            Command::SetParam {
                name: "Exposure2012".into(),
                value: json!(0.5),
            },
            Command::SetParam {
                name: "ToneCurvePV2012".into(),
                value: json!([[0, 20], [255, 255]]),
            },
            Command::SetFilmStock {
                id: "cinema-500t".into(),
            },
            Command::AdjustParam {
                name: "Contrast2012".into(),
                delta: -10.0,
            },
            Command::ResetParam {
                name: "Vibrance".into(),
            },
            Command::ResetGroup {
                group: "hsl".into(),
            },
            Command::ResetAll,
            Command::ApplyPreset {
                path: "look.xmp".into(),
                amount: 50.0,
                include_groups: Some(vec!["tone".into()]),
                exclude_groups: None,
            },
            Command::ApplyPreset {
                path: "look.xmp".into(),
                amount: 100.0,
                include_groups: None,
                exclude_groups: None,
            },
            Command::AddMask {
                kind: "radial".into(),
                mask: Some(0),
                mode: Some("subtract".into()),
                values: json!({"Top": 0.1, "Feather": 30, "invert": true})
                    .as_object()
                    .cloned(),
                adjust: None,
            },
            Command::AddMask {
                kind: "subject".into(),
                mask: None,
                mode: None,
                values: None,
                adjust: json!({"Exposure": 0.5}).as_object().cloned(),
            },
            Command::SetMask {
                mask: 0,
                part: None,
                values: json!({"LocalExposure2012": -0.5})
                    .as_object()
                    .cloned()
                    .unwrap(),
            },
            Command::PaintMask {
                mask: None,
                part: None,
                mode: None,
                points: vec![[0.1, 0.2], [0.3, 0.2]],
                size: 0.05,
                feather: 50.0,
                flow: 100.0,
                density: 100.0,
                erase: false,
                dabs: None,
                auto_mask: true,
            },
            Command::RemoveMask {
                mask: 1,
                part: Some(0),
            },
            Command::DuplicateMask { mask: 0 },
            Command::MoveMask {
                mask: 1,
                part: None,
                to: 0,
            },
            Command::AddSpot {
                at: [0.3, 0.4],
                radius: 0.02,
                kind: Some("clone".into()),
                source: Some([0.5, 0.4]),
                source_auto: false,
                feather: 50.0,
                opacity: 100.0,
                points: None,
                separate: false,
            },
            Command::SetSpot {
                spot: 0,
                values: json!({"radius": 0.03}).as_object().cloned().unwrap(),
            },
            Command::RemoveSpot { spot: 0 },
            Command::AddRedEye {
                at: [0.3, 0.4],
                size: [0.01, 0.015],
                pet: true,
                pupil_size: 50.0,
                darken: 50.0,
                catchlight: true,
            },
            Command::SetRedEye {
                eye: 0,
                values: json!({"darken": 70}).as_object().cloned().unwrap(),
            },
            Command::RemoveRedEye { eye: 0 },
            Command::SaveSnapshot {
                name: "Warm".into(),
            },
            Command::ApplySnapshot {
                name: "Warm".into(),
            },
            Command::RenameSnapshot {
                name: "Warm".into(),
                to: "Warmer".into(),
            },
            Command::DeleteSnapshot {
                name: "Warmer".into(),
            },
            Command::Undo,
            Command::Redo,
        ]
    }

    /// The command's name; no `_` arm, so a new variant fails to build here.
    fn variant_name(c: &Command) -> &'static str {
        match c {
            Command::SetParam { .. } => "set_param",
            Command::SetFilmStock { .. } => "set_film_stock",
            Command::AdjustParam { .. } => "adjust_param",
            Command::ResetParam { .. } => "reset_param",
            Command::ResetGroup { .. } => "reset_group",
            Command::ResetAll => "reset_all",
            Command::ApplyPreset { .. } => "apply_preset",
            Command::AddMask { .. } => "add_mask",
            Command::SetMask { .. } => "set_mask",
            Command::PaintMask { .. } => "paint_mask",
            Command::RemoveMask { .. } => "remove_mask",
            Command::DuplicateMask { .. } => "duplicate_mask",
            Command::MoveMask { .. } => "move_mask",
            Command::AddSpot { .. } => "add_spot",
            Command::SetSpot { .. } => "set_spot",
            Command::RemoveSpot { .. } => "remove_spot",
            Command::AddRedEye { .. } => "add_red_eye",
            Command::SetRedEye { .. } => "set_red_eye",
            Command::RemoveRedEye { .. } => "remove_red_eye",
            Command::SaveSnapshot { .. } => "save_snapshot",
            Command::ApplySnapshot { .. } => "apply_snapshot",
            Command::RenameSnapshot { .. } => "rename_snapshot",
            Command::DeleteSnapshot { .. } => "delete_snapshot",
            Command::Undo => "undo",
            Command::Redo => "redo",
        }
    }

    #[test]
    fn every_command_has_an_example_and_a_schema_entry() {
        let examples: std::collections::BTreeSet<&str> =
            all_commands().iter().map(variant_name).collect();
        let cs = command_schema();
        let in_schema: std::collections::BTreeSet<&str> = cs["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["title"].as_str().unwrap())
            .collect();
        assert_eq!(examples, in_schema);
    }

    #[test]
    fn serialised_commands_and_queries_validate() {
        let cs = command_schema();
        for c in all_commands() {
            let v = serde_json::to_value(&c).unwrap();
            assert!(validate(&cs, &cs, &v), "{v}");
        }
        let qs = query_schema();
        let queries = [
            Query::GetParam {
                name: "Tint".into(),
            },
            Query::ListParams {
                group: Some("tone".into()),
                only_set: Some(true),
            },
            Query::ListParams {
                group: None,
                only_set: None,
            },
            Query::Describe {
                name: "Dehaze".into(),
            },
            Query::ListGroups,
            Query::ListMasks,
            Query::ListSpots,
            Query::ListRedEyes,
            Query::ListSnapshots,
        ];
        for q in queries {
            let v = serde_json::to_value(&q).unwrap();
            assert!(validate(&qs, &qs, &v), "{v}");
        }
    }

    #[test]
    fn schema_rejects_what_serde_rejects() {
        let cs = command_schema();
        let bad = [
            json!({"cmd": "set_param", "name": "Exposure2012"}),
            json!({"cmd": "set_param", "name": "Exposure2012", "value": 1, "extra": 1}),
            json!({"cmd": "adjust_param", "name": "Exposure2012", "delta": "1"}),
            json!({"cmd": "reset_group", "group": "not_a_group"}),
            json!({"cmd": "apply_preset", "path": "p.xmp", "amount": 250}),
            json!({"cmd": "explode"}),
        ];
        for v in bad {
            assert!(!validate(&cs, &cs, &v), "schema accepted {v}");
            // serde rejects these too, except the range/group checks that the
            // state machine enforces.
        }
        assert!(serde_json::from_value::<Command>(json!({"cmd": "explode"})).is_err());
    }

    #[test]
    fn protocol_document_resolves_refs() {
        let doc = protocol_schema();
        let list = json!([{"cmd": "undo"}, {"cmd": "set_param", "name": "Tint", "value": 5}]);
        assert!(validate(&doc, &doc, &list));
        assert!(validate(&doc, &doc, &json!({"query": "list_groups"})));
        assert!(!validate(&doc, &doc, &json!({"query": "nope"})));
        assert_eq!(
            doc["$defs"]["Command"]["oneOf"].as_array().unwrap().len(),
            25
        );
        assert_eq!(doc["$defs"]["Query"]["oneOf"].as_array().unwrap().len(), 8);
    }
}
