// SPDX-License-Identifier: GPL-3.0-or-later
//! The tool list `amb mcp` offers: each tool's name, what it does and its
//! arguments, as the MCP client reads them (`tools/list`). The calls are in `mcp.rs`.

use serde_json::{Value, json};

use crate::editor_control;
use crate::mcp_list::LIST_LIMIT_MAX;

pub(crate) fn tools() -> Value {
    let photo = json!({ "type": "string", "description": "Path of the photo (raw, JPEG, ...) or of a virtual copy's .xmp" });
    let mut list = json!([
        {
            "name": "describe_photo",
            "description": "Camera, lens, exposure and capture time of a photo, its rating, flag, label and keywords, and its current edit: the settings that differ from the defaults, masks, spots, corrected red eyes, and settings that don't render yet.",
            "inputSchema": { "type": "object", "properties": { "photo": photo }, "required": ["photo"] },
        },
        {
            "name": "edit_photo",
            "description": "Apply edit commands to a photo's XMP sidecar as one undoable step: set_param, adjust_param, reset_param, reset_group, reset_all, apply_preset, add_mask, set_mask, paint_mask, remove_mask, duplicate_mask, move_mask, add_spot, set_spot, remove_spot, add_red_eye, set_red_eye, remove_red_eye, save_snapshot, apply_snapshot, rename_snapshot, delete_snapshot, undo, redo. Values outside a setting's range are clamped and reported. Give either commands (JSON) or do, a compact line such as \"exp=+0.5 con+=10 hl=-40 reset:hsl\" (Name=v, Name+=d, Name-=d, reset:X, preset:PATH[@amount], sky:Name=v,… for a sky mask with those sliders (subject:, background:, people: likewise), snap:N, load:N, undo, redo; short names temp tint exp con hl sh wh bl tex cla deh vib sat sharp nr cnr vig grain). With do (or brief) the reply lists only the net changes. Use dry_run first and show the user the diff. An edit that adds the photo's first AI part is refused until you ask the user and send it again with ai_ok.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "photo": photo,
                    "commands": { "type": "array", "items": { "type": "object" }, "description": "Commands, e.g. [{\"cmd\":\"set_param\",\"name\":\"Exposure2012\",\"value\":0.5}]. Schema: `amb protocol schema command`." },
                    "do": { "type": "string", "description": "The edits as one compact line instead of commands, e.g. \"exp=+0.5 con+=10\"." },
                    "dry_run": { "type": "boolean", "description": "Report the changes without writing (default false)." },
                    "brief": { "type": "boolean", "description": "Reply with the net changes only (default: true with do, false with commands)." },
                    "ai_ok": { "type": "boolean", "description": "The person said yes to the photo's first AI part (an AI mask, AI Denoise…). Without it such an edit is refused: ask them first (default false)." },
                },
                "required": ["photo"],
            },
        },
        {
            "name": "query_photo",
            "description": "Read-only questions about a photo's edit: get_param, list_params (optionally by group), describe (a setting's documentation and value), list_groups, list_masks, list_spots, list_red_eyes, list_snapshots.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "photo": photo,
                    "queries": { "type": "array", "items": { "type": "object" }, "description": "Queries, e.g. [{\"query\":\"list_params\",\"group\":\"tone\"}]." },
                },
                "required": ["photo", "queries"],
            },
        },
        {
            "name": "render_preview",
            "description": "Render the photo with its current edit (or with a preset instead) and return a JPEG to look at, with the as-shot white balance and any settings that don't render yet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "photo": photo,
                    "long_edge": { "type": "integer", "minimum": 256, "maximum": 2048, "description": "Size of the preview's long edge in pixels (default 1024)." },
                    "preset": { "type": "string", "description": "Render with this preset or sidecar file instead of the photo's own edit (nothing is written)." },
                    "amount": { "type": "number", "minimum": 0, "maximum": 200, "description": "The preset's Amount in percent (default 100)." },
                },
                "required": ["photo"],
            },
        },
        {
            "name": "photo_stats",
            "description": "The photo developed small (with its edit, or a preset instead) as a few numbers, a cheap check before or instead of render_preview: CIE L* percentiles (p1..p99) and mean, clipped shadows and highlights (% of pixels, per channel), the midtone colour cast (a*, b*: + is magenta, + is warm) and mean chroma.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "photo": photo,
                    "preset": { "type": "string", "description": "Measure with this preset or sidecar file instead of the photo's own edit (nothing is written)." },
                    "amount": { "type": "number", "minimum": 0, "maximum": 200, "description": "The preset's Amount in percent (default 100)." },
                },
                "required": ["photo"],
            },
        },
        {
            "name": "match_look",
            "description": "Find the settings that make the photo look like reference images (JPEGs, or raws with their edits): white balance, tone, the parametric tone curve, Clarity/Texture, Vibrance/Saturation, Color Grading shadow/highlight tints and the Color Mixer (HSL per colour), solved by measuring small renders (no AI involved). Returns the changes; with apply they are written as one undoable step. Show the user the changes before applying.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "photo": photo,
                    "references": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Paths of the reference images." },
                    "parts": { "type": "array", "items": { "type": "string", "enum": ["wb", "tone", "curve", "detail", "color", "grading", "hsl"] }, "description": "What may change (default: all)." },
                    "apply": { "type": "boolean", "description": "Write the changes to the photo's edit (default false)." },
                },
                "required": ["photo", "references"],
            },
        },
        {
            "name": "export_photo",
            "description": "Export the photo with its edit to a file (JPEG, PNG, TIFF, WebP, AVIF or EXR, from the extension). Refuses to overwrite an existing file unless overwrite is true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "photo": photo,
                    "out": { "type": "string", "description": "The file to write, e.g. /photos/out/IMG_1.jpg" },
                    "long_edge": { "type": "integer", "minimum": 16, "maximum": 65535, "description": "Resize so the long edge is at most this many pixels." },
                    "quality": { "type": "integer", "minimum": 1, "maximum": 100, "description": "JPEG/AVIF quality (default 100)." },
                    "color_space": { "type": "string", "enum": ["srgb", "p3", "adobergb", "prophoto", "rec2020"] },
                    "overwrite": { "type": "boolean" },
                },
                "required": ["photo", "out"],
            },
        },
        {
            "name": "list_photos",
            "description": "A page of the photos in a folder (raws and rendered images; a raw's same-name JPEG is left out), in path order, with virtual copies, ratings, flags, labels, keywords and whether they are edited. Reply: total, offset, photos, and next_offset when there are more: ask again with it as offset. A page of many keywords ends before the limit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folder": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": LIST_LIMIT_MAX, "description": "Photos to return (default 200). The reply's total says how many there are." },
                    "offset": { "type": "integer", "minimum": 0, "description": "Photos to skip, in path order (default 0)." },
                },
                "required": ["folder"],
            },
        },
        {
            "name": "set_photo_info",
            "description": "Set a photo's rating (0-5, 0 clears), colour label (Red, Yellow, Green, Blue, Purple, or \"\" to clear), flag (pick, reject, or \"\" to clear), keywords, title, caption, creator and copyright (\"\" clears), written to its sidecar where Lightroom reads them and embedded in exports.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "photo": photo,
                    "rating": { "type": "integer", "minimum": 0, "maximum": 5 },
                    "label": { "type": "string" },
                    "flag": { "type": "string", "enum": ["pick", "reject", ""] },
                    "add_keywords": { "type": "array", "items": { "type": "string" } },
                    "remove_keywords": { "type": "array", "items": { "type": "string" } },
                    "title": { "type": "string", "description": "\"\" clears it." },
                    "caption": { "type": "string" },
                    "creator": { "type": "string", "description": "Several separated by \"; \"." },
                    "copyright": { "type": "string" },
                },
                "required": ["photo"],
            },
        },
        {
            "name": "ai_models",
            "description": "The local AI models behind the subject, background and people masks. action list (default): each task's models (only freely licensed ones), their licence, size, speed, and which is installed and in use. install: download one (tell the user its size first). use: make an installed one its task's model. remove: delete one. Bigger models give finer edges but are slower.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "install", "use", "remove"] },
                    "id": { "type": "string", "description": "The model's id, from list" },
                },
            },
        },
        {
            "name": "settings_reference",
            "description": "The settings an edit can use: without a group, the list of groups; with a group (e.g. tone, color_grading, hsl, local), each setting's name, range, default, status and meaning.",
            "inputSchema": { "type": "object", "properties": { "group": { "type": "string" } } },
        },
    ]);
    if let Some(tools) = list.as_array_mut() {
        tools.extend(editor_control::tools());
    }
    list
}
