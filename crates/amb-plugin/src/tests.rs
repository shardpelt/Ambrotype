// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

/// A module that returns `json` whatever the input, written in the
/// WebAssembly text format; `extra` adds instructions to `amb_run`.
fn module(json: &str, extra: &str, imports: &str) -> Vec<u8> {
    let escaped: String = json.bytes().map(|b| format!("\\{b:02x}")).collect();
    wat::parse_str(format!(
        r#"(module
            {imports}
            (memory (export "memory") 2)
            (data (i32.const 1024) "{escaped}")
            (func (export "amb_alloc") (param i32) (result i32) i32.const 8192)
            (func (export "amb_run") (param i32 i32) (result i64)
              {extra}
              i64.const 1024
              i64.const 32
              i64.shl
              i64.const {len}
              i64.or))"#,
        len = json.len()
    ))
    .unwrap()
}

fn manifest(permissions: &str) -> String {
    format!(
        r#"{{ "format": "ambrotype-plugin/1", "id": "test", "name": "Test", "version": "1.0.0",
            "permissions": {permissions},
            "params": [
              {{ "name": "strength", "label": "Strength", "type": "number", "min": 0, "max": 100, "default": 50 }},
              {{ "name": "style", "label": "Style", "type": "choice", "options": ["A", "B"], "default": "A" }},
              {{ "name": "keep", "label": "Keep", "type": "bool", "default": true }} ] }}"#
    )
}

#[test]
fn runs_a_plugin_and_returns_its_edits() {
    let wasm = module(
        r#"{"commands":[{"cmd":"set_param","name":"Exposure2012","value":0.5},{"cmd":"adjust_param","name":"Contrast2012","delta":-10}],"message":"Done"}"#,
        "",
        "",
    );
    let p = Plugin::from_parts(&manifest("[]"), &wasm).unwrap();
    let out = p.run(&Context::default(), &Map::new()).unwrap();
    assert_eq!(out.commands.len(), 2);
    assert_eq!(out.commands[0].label(), "set_param Exposure2012");
    assert_eq!(out.message.as_deref(), Some("Done"));
    assert!(out.fuel_used > 0);
}

#[test]
fn the_log_import_works() {
    let wasm = module(
        r#"{"commands":[]}"#,
        "i32.const 1024 i32.const 2 call $log",
        r#"(import "amb" "log" (func $log (param i32 i32)))"#,
    );
    if LOG_IMPORT_CRASHES {
        let err = Plugin::from_parts(&manifest("[]"), &wasm).unwrap_err();
        assert!(err.contains("rebuild"), "{err}");
        return;
    }
    let p = Plugin::from_parts(&manifest("[]"), &wasm).unwrap();
    assert_eq!(
        p.run(&Context::default(), &Map::new()).unwrap().log,
        ["{\""]
    );
}

#[test]
fn log_lines_come_back_with_the_output() {
    let wasm = module(r#"{"commands":[],"log":["one","two"]}"#, "", "");
    let p = Plugin::from_parts(&manifest("[]"), &wasm).unwrap();
    assert_eq!(
        p.run(&Context::default(), &Map::new()).unwrap().log,
        ["one", "two"]
    );
}

#[test]
fn refuses_other_imports_and_commands() {
    let wasm = module(
        "{}",
        "",
        r#"(import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32)))"#,
    );
    let err = Plugin::from_parts(&manifest("[]"), &wasm).unwrap_err();
    assert!(err.contains("fd_write"), "{err}");

    for (json, word) in [
        (
            r#"{"commands":[{"cmd":"apply_preset","path":"/etc/passwd"}]}"#,
            "apply_preset",
        ),
        (r#"{"commands":[{"cmd":"undo"}]}"#, "undo"),
        (r#"{"error":"no photo"}"#, "no photo"),
        ("not json", "isn't JSON"),
    ] {
        let p = Plugin::from_parts(&manifest("[]"), &module(json, "", "")).unwrap();
        let err = p.run(&Context::default(), &Map::new()).unwrap_err();
        assert!(err.contains(word), "{err}");
    }
}

#[test]
fn a_runaway_plugin_is_stopped() {
    let wasm = module("{}", "(loop $l br $l)", "");
    let p = Plugin::from_parts(&manifest("[]"), &wasm).unwrap();
    let err = p.run(&Context::default(), &Map::new()).unwrap_err();
    assert!(err.contains("too long"), "{err}");
}

#[test]
fn memory_is_capped() {
    // Grow by 2048 pages (128 MiB): over the cap, so memory.grow fails (-1).
    let wasm = module(
        r#"{"commands":[]}"#,
        "(if (i32.ne (memory.grow (i32.const 2048)) (i32.const -1)) (then unreachable))",
        "",
    );
    let p = Plugin::from_parts(&manifest("[]"), &wasm).unwrap();
    p.run(&Context::default(), &Map::new()).unwrap();
}

#[test]
fn a_huge_table_is_refused() {
    let wasm = module("{}", "", "(table 4000000000 funcref)");
    let p = Plugin::from_parts(&manifest("[]"), &wasm).unwrap();
    let err = p.run(&Context::default(), &Map::new()).unwrap_err();
    assert!(err.contains("couldn't start"), "{err}");
}

#[test]
fn only_plain_ids_name_a_plugin_folder() {
    for bad in ["../x", "a/b", "", ".", "..", "A", "a b"] {
        assert!(!crate::valid_id(bad), "{bad:?}");
    }
    assert!(crate::valid_id("heat-camera2"));
}

#[test]
fn input_holds_only_what_is_permitted() {
    let ctx = Context {
        settings: serde_json::json!({ "Exposure2012": 1.0 })
            .as_object()
            .cloned()
            .unwrap(),
        photo: Some(serde_json::json!({ "camera": "Nikon D750" })),
        stats: Some(Stats::from_rgb8(&[0, 0, 0], 1, 1)),
        seed: 7,
    };
    let wasm = module("{}", "", "");
    let none = Plugin::from_parts(&manifest("[]"), &wasm).unwrap();
    let input = none.input(&ctx, &Map::new()).unwrap();
    assert!(input.get("photo").is_none() && input.get("stats").is_none());
    assert_eq!(input["settings"]["Exposure2012"], 1.0);
    assert_eq!(input["params"]["strength"], 50.0);
    let all = Plugin::from_parts(&manifest(r#"["photo-info", "photo-stats"]"#), &wasm).unwrap();
    let input = all.input(&ctx, &Map::new()).unwrap();
    assert_eq!(input["photo"]["camera"], "Nikon D750");
    assert_eq!(input["stats"]["luma"][0], 1);
    // A different permission list is a different fingerprint.
    assert_ne!(none.fingerprint(), all.fingerprint());
}

#[test]
fn parameters_are_checked_and_clamped() {
    let m = Manifest::from_json(&manifest("[]")).unwrap();
    let given = serde_json::json!({ "strength": "250", "style": "B", "keep": false });
    let p = m.resolve_params(given.as_object().unwrap()).unwrap();
    assert_eq!(
        (
            p["strength"].as_f64(),
            p["style"].as_str(),
            p["keep"].as_bool()
        ),
        (Some(100.0), Some("B"), Some(false))
    );
    for bad in [
        r#"{"style": "C"}"#,
        r#"{"nope": 1}"#,
        r#"{"strength": "x"}"#,
    ] {
        let v: Value = serde_json::from_str(bad).unwrap();
        assert!(m.resolve_params(v.as_object().unwrap()).is_err(), "{bad}");
    }
    for bad in [
        r#"{"format":"ambrotype-plugin/1","id":"Bad Id","name":"x","version":"1"}"#,
        r#"{"format":"ambrotype-plugin/1","id":"x","name":"x","version":"1","wasm":"../x.wasm"}"#,
        r#"{"format":"ambrotype-plugin/1","id":"x","name":"x","version":"1","wasm":"C:x.wasm"}"#,
        r#"{"format":"ambrotype-plugin/1","id":"x","name":"x","version":"1","permissions":["network"]}"#,
        r#"{"format":"ambrotype-plugin/1","id":"x","name":"x","version":"1","params":[{"name":"a","label":"A","type":"number","min":5,"max":1,"default":2}]}"#,
    ] {
        assert!(Manifest::from_json(bad).is_err(), "{bad}");
    }
}

/// The example plugins in the repo, as built (`amb plugin build plugins/<id>`).
#[test]
fn the_example_plugins_run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let random = Plugin::load(&root.join("random-look")).unwrap();
    let ctx = Context {
        seed: 42,
        ..Context::default()
    };
    let params = serde_json::json!({ "style": "Film" });
    let out = random.run(&ctx, params.as_object().unwrap()).unwrap();
    assert!(out.commands.len() >= 7, "{:?}", out.commands);
    assert!(out.message.unwrap().starts_with("Film look"));

    let auto = Plugin::load(&root.join("auto-tone")).unwrap();
    assert_eq!(auto.manifest.permissions, [Permission::PhotoStats]);
    // A dark, flat photo.
    let rgb: Vec<u8> = (20..60u8).flat_map(|v| [v, v, v]).collect();
    let ctx = Context {
        stats: Some(Stats::from_rgb8(&rgb, 40, 1)),
        ..Context::default()
    };
    let out = auto.run(&ctx, &Map::new()).unwrap();
    let first = out.commands[0].label();
    assert!(
        first.starts_with("adjust_param Exposure2012 +"),
        "{first}: {:?}",
        out.message
    );
    // Without statistics it explains itself.
    let err = auto.run(&Context::default(), &Map::new()).unwrap_err();
    assert!(err.contains("photo-stats"), "{err}");
}

#[test]
fn sidecar_text_becomes_numbers() {
    use amb_presets::Value as V;
    let mut s = std::collections::BTreeMap::new();
    s.insert("Exposure2012".to_string(), V::Text("+0.35".into()));
    s.insert("AutoLateralCA".to_string(), V::Text("True".into()));
    s.insert("WhiteBalance".to_string(), V::Text("As Shot".into()));
    let j = Context::settings_json(&s);
    assert_eq!(
        (
            j["Exposure2012"].as_f64(),
            j["AutoLateralCA"].as_bool(),
            j["WhiteBalance"].as_str()
        ),
        (Some(0.35), Some(true), Some("As Shot"))
    );
}

#[test]
fn duotone_makes_a_colour_table() {
    let p = crate::builtin("duotone").unwrap();
    assert!(p.manifest.is_effect());
    // An effect can't be run like an action.
    assert!(p.run(&Context::default(), &Map::new()).is_err());
    let table = p.color_table(&Map::new(), 0).unwrap();
    let g = crate::effect::GRID;
    assert_eq!(table.len(), g * g * g);
    // Dark grey turns blue, light grey gold (the defaults).
    let at = |v: usize| table[v + v * g + v * g * g];
    let (dark, light) = (at(g / 5), at(g * 4 / 5));
    assert!(dark[2] > dark[0], "{dark:?}");
    assert!(light[0] > light[2], "{light:?}");
}

#[test]
fn light_leak_is_the_same_whole_or_in_parts() {
    use crate::effect::Region;
    let p = crate::builtin("light-leak").unwrap();
    let params: Map<String, serde_json::Value> =
        serde_json::from_value(serde_json::json!({ "strength": 90 })).unwrap();
    let (w, h) = (48, 40);
    let mut whole = vec![0.3f32; w * h * 3];
    let full = Region {
        x: 0,
        y: 0,
        full_width: w,
        full_height: h,
    };
    p.apply_pixels(&params, 5, &mut whole, w, h, full).unwrap();
    assert!(whole.iter().any(|v| *v > 0.31));
    // The lower half on its own (as a 1:1 view's tile would get it).
    let mut part = vec![0.3f32; w * (h / 2) * 3];
    let lower = Region { y: h / 2, ..full };
    p.apply_pixels(&params, 5, &mut part, w, h / 2, lower)
        .unwrap();
    assert_eq!(&whole[w * (h / 2) * 3..], &part[..]);
}

#[test]
fn effects_reach_the_engine_through_the_resolver() {
    use amb_engine::plugin_effects::{self, EffectEntry, Resolved};
    let resolve = crate::effect::resolver(|id| crate::find(None, id));
    let entry = |plugin: &str| EffectEntry {
        plugin: plugin.into(),
        params: Map::new(),
        amount: 100.0,
        seed: 1,
        place: None,
    };
    assert!(matches!(resolve(&entry("duotone")), Ok(Resolved::Color(_))));
    assert!(matches!(
        resolve(&entry("light-leak")),
        Ok(Resolved::Pixels(_))
    ));
    // A kaleidoscope reads the whole photo: the engine renders all of it.
    assert!(matches!(
        resolve(&entry("kaleidoscope")),
        Ok(Resolved::Whole(_))
    ));
    assert!(resolve(&entry("auto-tone")).is_err());
    assert!(resolve(&entry("not-installed")).is_err());
    // In the settings: rendered, or noted when unknown.
    plugin_effects::set_resolver(resolve);
    let mut s = std::collections::BTreeMap::new();
    s.insert(
        "amb:Effects".to_string(),
        amb_presets::Value::Text(r#"[{"plugin":"duotone","amount":80},{"plugin":"nope"}]"#.into()),
    );
    let (dev, notes) = amb_engine::pipeline::DevelopSettings::from_settings(&s);
    assert_eq!(dev.effects.len(), 1);
    assert!(notes.iter().any(|n| n.contains("nope")), "{notes:?}");
}

#[test]
fn a_task_is_a_layout_and_tools_with_no_module() {
    let trippy = crate::builtin("trippy").expect("the Trippy task is built in");
    assert!(trippy.manifest.is_task() && trippy.wasm.is_empty());
    let task = trippy.manifest.task.as_ref().unwrap();
    assert_eq!(task.label, "Trippy");
    assert!(task.tools.iter().any(|t| t.command == "trip-me" && t.big));
    assert!(
        task.tools
            .iter()
            .any(|t| t.effect == "hue-trip" && t.recipe == "Acid")
    );
    assert!(
        trippy
            .run(&Default::default(), &Default::default())
            .is_err()
    );
    // Each tool does one thing.
    let base = |tools: &str| {
        format!(
            r#"{{"format":"ambrotype-plugin/1","id":"t","name":"T","version":"1","kind":"task","task":{{"label":"T","layout":{{}},"tools":{tools}}}}}"#
        )
    };
    assert!(Manifest::from_json(&base(r#"[{"label":"A","command":"auto-edit"}]"#)).is_ok());
    let two = Manifest::from_json(&base(
        r#"[{"label":"A","command":"auto-edit","effect":"duotone"}]"#,
    ));
    assert!(two.unwrap_err().contains("one of"));
    let recipe = Manifest::from_json(&base(r#"[{"label":"A","command":"x","recipe":"Acid"}]"#));
    assert!(recipe.is_err());
    // A task's layout is an object, and only tasks have one.
    let not_object = base("[]").replace(r#""layout":{}"#, r#""layout":"builtin:classic""#);
    assert!(Manifest::from_json(&not_object).is_err());
    let action_with_task = base("[]").replace(r#""kind":"task""#, r#""kind":"action""#);
    assert!(Manifest::from_json(&action_with_task).is_err());
}

/// The parameter sets worth running: the defaults, then each choice option,
/// each bool value, and the low and high end of each number.
fn parameter_sets(manifest: &Manifest) -> Vec<Map<String, Value>> {
    let mut sets = vec![Map::new()];
    for p in &manifest.params {
        let values: Vec<Value> = match &p.kind {
            ParamKind::Choice { options, .. } => options.iter().map(|o| o.clone().into()).collect(),
            ParamKind::Number { min, max, .. } => vec![(*min).into(), (*max).into()],
            ParamKind::Bool { .. } => vec![true.into(), false.into()],
        };
        for v in values {
            let mut one = Map::new();
            one.insert(p.name.clone(), v);
            sets.push(one);
        }
    }
    sets
}

#[test]
fn built_in_effects_run_natively_as_they_do_in_the_sandbox() {
    use crate::effect::Region;
    for (manifest, id, wasm) in crate::BUILTIN {
        let native = crate::builtin(id).unwrap();
        if !native.manifest.is_effect() {
            continue;
        }
        // The same module with a custom section added: not the built-in one,
        // so it runs in the sandbox.
        let mut other = wasm.to_vec();
        other.extend([0x00, 0x02, 0x01, b'x']);
        let sandboxed = Plugin::from_parts(manifest, &other).unwrap();
        for params in parameter_sets(&native.manifest) {
            if native.manifest.effect == "color" {
                let (a, b) = (
                    native.color_table(&params, 7).unwrap(),
                    sandboxed.color_table(&params, 7).unwrap(),
                );
                let most = a
                    .iter()
                    .zip(&b)
                    .flat_map(|(x, y)| (0..3).map(move |k| (x[k] - y[k]).abs()))
                    .fold(0.0, f32::max);
                assert!(most < 1e-5, "{id} {params:?}: {most}");
                continue;
            }
            // The big one only for the defaults: the sandbox is slow.
            let sizes: &[(usize, usize)] = if params.is_empty() {
                &[(96, 300), (1, 1), (2, 2), (5, 3)]
            } else {
                &[(40, 60), (5, 3)]
            };
            for &(w, h) in sizes {
                let rgb: Vec<f32> = (0..w * h * 3)
                    .map(|i| ((i * 7919) % 101) as f32 / 100.0)
                    .collect();
                let region = Region {
                    x: 0,
                    y: 0,
                    full_width: w,
                    full_height: h,
                };
                let (mut a, mut b) = (rgb.clone(), rgb);
                let na = native.apply_pixels(&params, 7, &mut a, w, h, region);
                let nb = sandboxed.apply_pixels(&params, 7, &mut b, w, h, region);
                assert_eq!(
                    na.is_ok(),
                    nb.is_ok(),
                    "{id} {params:?} {w}x{h}: {na:?} {nb:?}"
                );
                let most = a
                    .iter()
                    .zip(&b)
                    .map(|(x, y)| (x - y).abs())
                    .fold(0.0, f32::max);
                assert!(most < 1e-4, "{id} {params:?} {w}x{h}: {most}");
            }
        }
    }
}

/// The three action plugins' source against their committed modules: the
/// same input, the same output.
#[test]
fn action_plugins_match_their_source() {
    use amb_plugin_sdk::{Input, Output};
    type Run = fn(Input) -> Result<Output, String>;
    let runs: [(&str, Run); 3] = [
        ("auto-tone", amb_plugin_auto_tone::run),
        ("random-look", amb_plugin_random_look::run),
        ("film-recipe", amb_plugin_film_recipe::run),
    ];
    let dark: Vec<u8> = (20..60u8).flat_map(|v| [v, v, v]).collect();
    let contexts = [
        Context::default(),
        Context {
            seed: 42,
            settings: serde_json::json!({"Exposure2012": 0.5})
                .as_object()
                .unwrap()
                .clone(),
            stats: Some(Stats::from_rgb8(&dark, 40, 1)),
            ..Context::default()
        },
    ];
    for (id, native) in runs {
        let plugin = crate::builtin(id).unwrap();
        for ctx in &contexts {
            for params in parameter_sets(&plugin.manifest) {
                let input = plugin.input(ctx, &params).unwrap();
                let bytes = serde_json::to_vec(&input).unwrap();
                let (out, _, _) = crate::execute(&plugin.wasm, &bytes).unwrap();
                let mut wasm: Value = serde_json::from_slice(&out).unwrap();
                let mut here = match native(serde_json::from_value(input).unwrap()) {
                    Ok(o) => serde_json::to_value(o).unwrap(),
                    Err(e) => serde_json::json!({ "error": e }),
                };
                for v in [&mut wasm, &mut here] {
                    v.as_object_mut().unwrap().remove("log");
                }
                assert_eq!(
                    wasm, here,
                    "{id} {params:?}: rebuild with `amb plugin build`"
                );
            }
        }
    }
}

#[test]
fn a_whole_photo_effect_gets_the_whole_photo_in_the_sandbox_too() {
    // Taller than one strip, so a strip at a time would break the mirror.
    let builtin = crate::builtin("kaleidoscope").unwrap();
    let plugin = crate::Plugin::from_parts(
        &serde_json::to_string(&builtin.manifest)
            .unwrap()
            .replace("\"id\":\"kaleidoscope\"", "\"id\":\"my-kaleidoscope\""),
        &builtin.wasm,
    )
    .unwrap();
    assert!(plugin.manifest.whole && crate::native::of(&plugin).is_none());
    let (w, h) = (24, 400);
    let mut rgb: Vec<f32> = (0..w * h)
        .flat_map(|i| [(i / w) as f32 / h as f32, 0.3, 0.6])
        .collect();
    let mut params = Map::new();
    params.insert("slices".into(), 2.into());
    let region = crate::effect::Region {
        x: 0,
        y: 0,
        full_width: w,
        full_height: h,
    };
    plugin
        .apply_pixels(&params, 1, &mut rgb, w, h, region)
        .unwrap();
    // Two slices mirror top and bottom round the middle.
    let red = |y: usize| rgb[(y * w + w / 2) * 3];
    for y in [5, 60, 150] {
        assert!(
            (red(y) - red(h - 1 - y)).abs() < 0.02,
            "row {y}: {} vs {}",
            red(y),
            red(h - 1 - y)
        );
    }
}

#[test]
fn a_built_in_module_with_another_manifest_is_not_native() {
    let paint = crate::builtin("paint").unwrap();
    assert!(crate::native::of(&paint).is_some());
    let mut manifest = paint.manifest.clone();
    manifest.margin = 0;
    let other = Plugin {
        manifest,
        wasm: paint.wasm.clone(),
    };
    assert!(crate::native::of(&other).is_none());
}

#[test]
fn a_plugin_folder_is_named_by_its_manifest_id() {
    let root = std::env::temp_dir().join(format!("amb-plugin-find-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("cool");
    std::fs::create_dir_all(&folder).unwrap();
    let (manifest, _, wasm) = crate::BUILTIN.iter().find(|b| b.1 == "paint").unwrap();
    std::fs::write(folder.join("plugin.json"), manifest).unwrap();
    std::fs::write(folder.join("plugin.wasm"), wasm).unwrap();
    let e = crate::find(Some(&root), "cool").unwrap_err();
    assert!(e.contains("paint") && e.contains("cool"), "{e}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_whole_photo_effect_too_big_for_the_sandbox_says_so() {
    let builtin = crate::builtin("kaleidoscope").unwrap();
    let plugin = crate::Plugin::from_parts(
        &serde_json::to_string(&builtin.manifest)
            .unwrap()
            .replace("\"id\":\"kaleidoscope\"", "\"id\":\"my-kaleidoscope\""),
        &builtin.wasm,
    )
    .unwrap();
    // 4.4 MP: its 12 bytes a pixel and the module don't fit in 64 MB.
    let (w, h) = (2300, 1900);
    let mut rgb = vec![0.5f32; w * h * 3];
    let region = crate::effect::Region {
        x: 0,
        y: 0,
        full_width: w,
        full_height: h,
    };
    let e = plugin
        .apply_pixels(&Map::new(), 1, &mut rgb, w, h, region)
        .unwrap_err();
    assert!(
        e.contains("needs the whole photo") && e.contains("limit is 4.2 MP"),
        "{e}"
    );
}

/// Z1-264: with a wide margin the strip of a big photo filled the sandbox's
/// memory, and the photo was exported without the effect.
#[test]
fn a_wide_margin_works_on_wide_photos_in_the_sandbox() {
    use crate::effect::Region;
    let native = crate::builtin("tilt-shift").unwrap();
    assert!(native.manifest.margin >= 96);
    let mut other = native.clone();
    other.manifest.id = "my-tilt-shift".into();
    assert!(crate::native::of(&other).is_none());
    // Wide enough for the photos below, tall enough for a full strip, and one
    // of several strips (Z1-282).
    for (w, h) in [(6000, 600), (9500, 600), (1000, 3000)] {
        let rgb: Vec<f32> = (0..w * h * 3)
            .map(|i| ((i * 7919) % 101) as f32 / 100.0)
            .collect();
        let region = Region {
            x: 0,
            y: 0,
            full_width: w,
            full_height: h,
        };
        let (mut a, mut b) = (rgb.clone(), rgb);
        native
            .apply_pixels(&Map::new(), 7, &mut a, w, h, region)
            .unwrap();
        other
            .apply_pixels(&Map::new(), 7, &mut b, w, h, region)
            .unwrap_or_else(|e| panic!("{w} px wide: {e}"));
        let most = (a.iter().zip(&b))
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max);
        assert!(most < 1e-4, "{w} px wide: {most}");
    }
}
