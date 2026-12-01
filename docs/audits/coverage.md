# Audit coverage

Every source file, its slice in the plan ([README.md](README.md)), and when an audit read it. "Read" means read in full by the slice; "partly" means the slice read some of it or gave no file list. The lead updates the Read column from each report's "Read in full" list. A new source file gets a row when an audit notices it is missing. Line counts from 2026-11-30.

| File | Lines | Slice | Read |
|---|---|---|---|
| `crates/amb-ai/src/archive.rs` | 117 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/denoise.rs` | 435 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/faces.rs` | 258 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/hooks.rs` | 22 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/lib.rs` | 98 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/model.rs` | 257 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/net/mod.rs` | 214 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/net/plan.rs` | 700 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/net/run.rs` | 293 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/net/tests.rs` | 151 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/objects.rs` | 290 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/remove.rs` | 222 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/search.rs` | 547 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/spec.rs` | 206 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/store.rs` | 368 | S7 | read 2026-11-30 (S7) |
| `crates/amb-ai/src/tests.rs` | 148 | S7 | read 2026-11-30 (S7) |
| `crates/amb-cli/src/ai_free.rs` | 33 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/ai_label.rs` | 33 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/cleanup.rs` | 106 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/contact.rs` | 78 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/convert.rs` | 105 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/docs.rs` | 54 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/dust.rs` | 121 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/edit.rs` | 97 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/editor_control.rs` | 229 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/export_batch.rs` | 114 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/flatfield.rs` | 59 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/fuji.rs` | 100 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/keywords.rs` | 143 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/lens.rs` | 351 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/library.rs` | 789 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/look.rs` | 194 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/main.rs` | 734 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/man.rs` | 143 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/mcp.rs` | 863 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/models.rs` | 210 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/negative.rs` | 479 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/organise.rs` | 621 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/places.rs` | 172 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/plugin.rs` | 516 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/presets.rs` | 186 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/print.rs` | 84 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/progress.rs` | 18 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/render.rs` | 599 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/safety.rs` | 149 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/search.rs` | 101 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/share.rs` | 55 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/style.rs` | 138 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/sweep.rs` | 127 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/usage.rs` | 449 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/src/watermark.rs` | 122 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/ai_free.rs` | 78 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/ai_label.rs` | 67 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/code_health.rs` | 418 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/code_size.rs` | 399 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/docs_health.rs` | 161 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/dust.rs` | 132 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/explain.rs` | 44 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/export_batch.rs` | 79 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/flatfield.rs` | 101 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/fuji.rs` | 58 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/json_output.rs` | 122 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/library.rs` | 425 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/mcp.rs` | 165 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/merge.rs` | 60 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/negative.rs` | 347 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/print.rs` | 101 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/recipes.rs` | 89 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/render.rs` | 142 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/robustness.rs` | 231 | S6 | read 2026-11-30 (E7) |
| `crates/amb-cli/tests/safety.rs` | 128 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/share.rs` | 114 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/style.rs` | 115 | S6 | read 2026-11-30 (S6) |
| `crates/amb-cli/tests/watermark.rs` | 72 | S6 | read 2026-11-30 (S6) |
| `crates/amb-color/src/display.rs` | 113 | E1 | read 2026-11-30 (E1) |
| `crates/amb-color/src/icc.rs` | 261 | E1 | read 2026-11-30 (E1) |
| `crates/amb-color/src/lib.rs` | 10 | E1 | read 2026-11-30 (E1) |
| `crates/amb-color/src/matrix.rs` | 113 | E1 | read 2026-11-30 (E1) |
| `crates/amb-color/src/space.rs` | 455 | E1 | read 2026-11-30 (E1) |
| `crates/amb-color/src/temperature.rs` | 199 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/ai_free.rs` | 33 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/brush.rs` | 315 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/buffer.rs` | 156 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/calibration.rs` | 71 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/color.rs` | 564 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/crop.rs` | 269 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/curve.rs` | 131 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/dehaze/filters.rs` | 206 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/dehaze/mod.rs` | 586 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/dehaze/tests.rs` | 609 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/detail/color_nr.rs` | 437 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/detail/luminance_nr.rs` | 217 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/detail/mod.rs` | 415 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/detail/noise.rs` | 224 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/detail/sharpen.rs` | 231 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/detail/tests.rs` | 1209 | E1 | — |
| `crates/amb-engine/src/detail/util.rs` | 338 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/dng_opcodes.rs` | 425 | E1 | read 2026-11-30 (E1) |
| `crates/amb-engine/src/dust.rs` | 971 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/effects.rs` | 1969 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/fade.rs` | 369 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/filters.rs` | 305 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/flat_field.rs` | 344 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/focus.rs` | 705 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/glow/diffusion.rs` | 31 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/glow/directional.rs` | 161 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/glow/mod.rs` | 522 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/highlights.rs` | 201 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/lens/ca.rs` | 168 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/lens/camera.rs` | 381 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/lens/defringe.rs` | 293 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/lens/map.rs` | 234 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/lens/mod.rs` | 255 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/lens/tests.rs` | 561 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/lens/warp.rs` | 373 | E2 | read 2026-11-30 (E7) |
| `crates/amb-engine/src/lib.rs` | 208 | E2 | read 2026-11-30 (E2) |
| `crates/amb-engine/src/local.rs` | 1410 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/local_tone.rs` | 218 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/lut.rs` | 353 | E3 | read 2026-11-30 (E7) |
| `crates/amb-engine/src/mask/apply.rs` | 461 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/mask/geometry.rs` | 382 | E3 | read 2026-12-01 (A22) |
| `crates/amb-engine/src/mask/mod.rs` | 611 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/mask/polygon.rs` | 75 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/mask/sky.rs` | 123 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/mask/tests.rs` | 655 | E3 | — |
| `crates/amb-engine/src/matching/auto.rs` | 140 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/matching/explain.rs` | 243 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/matching/mod.rs` | 204 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/matching/solve.rs` | 458 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/matching/stats.rs` | 315 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/matching/tests.rs` | 307 | E3 | — |
| `crates/amb-engine/src/math.rs` | 91 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/merge.rs` | 677 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/negative/analysis.rs` | 319 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/negative/bleed.rs` | 56 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/negative/cast.rs` | 232 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/negative/frame.rs` | 145 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/negative/frames.rs` | 317 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/negative/meter.rs` | 40 | E3 | read 2026-11-30 (E3) |
| `crates/amb-engine/src/negative/mod.rs` | 679 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/negative/paper.rs` | 404 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/negative/readout.rs` | 202 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/negative/tests.rs` | 930 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/orientation.rs` | 66 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/output.rs` | 68 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pano/align.rs` | 525 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pano/features.rs` | 245 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pano/linalg.rs` | 237 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pano/mod.rs` | 171 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pano/render.rs` | 742 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pipeline/camera.rs` | 500 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pipeline/mod.rs` | 730 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pipeline/readout.rs` | 52 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pipeline/settings/from_settings.rs` | 435 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pipeline/settings/mod.rs` | 248 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pipeline/settings/tags.rs` | 333 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/pipeline/tests.rs` | 1407 | E4 | read 2026-11-30 (E4) |
| `crates/amb-engine/src/plan.rs` | 531 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/plugin_effects.rs` | 314 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/primaries.rs` | 219 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/profile.rs` | 1009 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/raster.rs` | 289 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/raw/metadata.rs` | 172 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/raw/mod.rs` | 661 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/raw/preview.rs` | 91 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/raw_denoise.rs` | 197 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/rcd.rs` | 460 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/retouch/heal.rs` | 323 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/retouch/inpaint.rs` | 244 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/retouch/mod.rs` | 321 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/retouch/source.rs` | 131 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/retouch/tests.rs` | 278 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/rolloff.rs` | 135 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/scopes.rs` | 111 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/sony.rs` | 382 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/stats.rs` | 206 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/subject.rs` | 169 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/table_plans.rs` | 76 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/tone.rs` | 346 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/transform.rs` | 473 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/upright.rs` | 876 | E5 | read 2026-11-30 (E5) |
| `crates/amb-engine/src/xtrans.rs` | 630 | E6 | read 2026-11-30 (E6) |
| `crates/amb-engine/tests/dust_bench.rs` | 222 | E6 | read 2026-11-30 (E6) |
| `crates/amb-engine/tests/synthetic_roundtrip.rs` | 140 | E6 | read 2026-11-30 (E6) |
| `crates/amb-export/src/border.rs` | 763 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/collage.rs` | 707 | X1 | partly 2026-11-30 (S5: tests not read) |
| `crates/amb-export/src/compare.rs` | 119 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/contact.rs` | 406 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/dng.rs` | 408 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/embed/avif.rs` | 504 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/embed/bmff.rs` | 68 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/embed/jxl.rs` | 32 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/embed/mod.rs` | 347 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/embed/tests.rs` | 172 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/exif.rs` | 577 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/fonts.rs` | 73 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/geometry.rs` | 733 | X1 | partly 2026-11-30 (S5: tests not read) |
| `crates/amb-export/src/lib.rs` | 1085 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/master.rs` | 269 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/paper.rs` | 144 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/pdf.rs` | 340 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/small.rs` | 72 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/tiff_file.rs` | 153 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/video.rs` | 435 | S5 | read 2026-11-30 (S5) |
| `crates/amb-export/src/watermark.rs` | 625 | X1 | partly 2026-11-30 (S5: tests not read) |
| `crates/amb-gpu/src/denoise.rs` | 230 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/develop.rs` | 1392 | E6 | read 2026-11-30 (E7) |
| `crates/amb-gpu/src/device.rs` | 338 | E6 | read 2026-11-30 (E7) |
| `crates/amb-gpu/src/fringe.rs` | 334 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/full.rs` | 267 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/lib.rs` | 22 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/local.rs` | 462 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/memory.rs` | 109 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/nn/kernels.rs` | 113 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/nn/mod.rs` | 21 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/nn/ops.rs` | 238 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/nn/session.rs` | 499 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/nn/tests.rs` | 160 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/blank.wgsl` | 27 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/cnr.wgsl` | 296 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/color.wgsl` | 154 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/common.wgsl` | 37 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/dehaze.wgsl` | 128 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/effects.wgsl` | 117 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/fringe.wgsl` | 278 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/grain.wgsl` | 145 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/lnr.wgsl` | 206 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/local.wgsl` | 190 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/matrix.wgsl` | 101 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/nn.wgsl` | 520 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/planes.wgsl` | 144 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/sharpen.wgsl` | 151 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/tables.wgsl` | 349 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/tone.wgsl` | 88 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/shaders/warp.wgsl` | 111 | E6 | read 2026-11-30 (E6) |
| `crates/amb-gpu/src/tables.rs` | 313 | E7 | read 2026-11-30 (E7) |
| `crates/amb-gpu/src/warp.rs` | 213 | E7 | read 2026-11-30 (E7) |
| `crates/amb-gui/build.rs` | 29 | X1 | — |
| `crates/amb-gui/src/agent_control.rs` | 362 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/assistant.rs` | 636 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/background.rs` | 243 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/borders.rs` | 153 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/checks.rs` | 468 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/collages.rs` | 499 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/appearance.rs` | 196 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/assistant.rs` | 234 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/batch.rs` | 694 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/catalog.rs` | 619 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/collage.rs` | 288 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/connect.rs` | 319 | B | read 2026-12-01 (A22) |
| `crates/amb-gui/src/commands/darkroom.rs` | 190 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/export.rs` | 647 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/features.rs` | 129 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/files.rs` | 185 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/flatfield.rs` | 41 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/hub.rs` | 241 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/keywords.rs` | 101 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/language.rs` | 16 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/library.rs` | 278 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/menu.rs` | 352 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/mod.rs` | 350 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/models.rs` | 256 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/photo.rs` | 421 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/places.rs` | 200 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/plugins.rs` | 346 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/preset_edit.rs` | 106 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/presets.rs` | 718 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/preview.rs` | 188 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/print.rs` | 92 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/safety.rs` | 71 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/sample.rs` | 76 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/select.rs` | 393 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/settings.rs` | 521 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/commands/styles.rs` | 171 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/tools.rs` | 269 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/commands/watermarks.rs` | 76 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/commands/window.rs` | 60 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/config.rs` | 236 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/error.rs` | 33 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/folder.rs` | 473 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/hub/check.rs` | 69 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/hub/kinds.rs` | 605 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/hub/mod.rs` | 442 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/hub/submit.rs` | 129 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/hub/tests.rs` | 447 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/interface.rs` | 313 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/keys.rs` | 101 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/lang.rs` | 198 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/library.rs` | 554 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/looks/check.rs` | 683 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/looks/mod.rs` | 481 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/looks/setups.rs` | 108 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/looks/tests.rs` | 294 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/main.rs` | 408 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/monitor.rs` | 194 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/plugins.rs` | 716 | B | read 2026-11-30 (B) |
| `crates/amb-gui/src/preset_files.rs` | 690 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/progress.rs` | 19 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/src/schema.rs` | 588 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/session/context.rs` | 115 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/session/mod.rs` | 564 | S2 | read 2026-12-01 (A22) |
| `crates/amb-gui/src/session/render.rs` | 542 | S2 | read 2026-11-30 (E7) |
| `crates/amb-gui/src/session/retouch.rs` | 111 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/session/tests.rs` | 549 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/session/tools.rs` | 437 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/sizes.rs` | 226 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/slideshow.rs` | 148 | S2 | read 2026-11-30 (S2) |
| `crates/amb-gui/src/state.rs` | 85 | B | read 2026-11-30 (S2) |
| `crates/amb-gui/src/uitest.rs` | 81 | S3 | read 2026-11-30 (S3) |
| `crates/amb-gui/tests/ui/agent-control.js` | 124 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/ai-free.js` | 78 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/batch-export.js` | 54 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/browse.js` | 661 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/cleanup.js` | 29 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/collage.js` | 42 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/connect.js` | 23 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/crop-curve.js` | 88 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/crop.js` | 114 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/darkroom.js` | 163 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/denoise.js` | 18 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/dialogs.js` | 78 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/explain.js` | 39 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/frame.js` | 27 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/glitch.js` | 30 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/import.js` | 57 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/insights.js` | 117 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/language.js` | 54 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/library-zoom.js` | 107 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/map-place.js` | 69 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/masks.js` | 211 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/master.js` | 40 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/merge.js` | 30 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/negative.js` | 85 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/organise.js` | 134 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/panels.js` | 101 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/photo-row.js` | 184 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/print.js` | 40 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/quick-wins.js` | 96 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/retouch.js` | 195 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/safety.js` | 28 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/scans.js` | 49 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/second-window.js` | 20 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/shortcuts.js` | 18 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/side-by-side.js` | 105 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/smoke.js` | 1044 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/split.js` | 36 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/styles.js` | 58 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/trippy.js` | 90 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/vectorscope.js` | 54 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/tests/ui/watermark.js` | 77 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/collage/collage-canvas.js` | 274 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/collage/collage-free.js` | 446 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/collage/collage-snap.js` | 68 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/collage/collage-tray.js` | 410 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/collage/collage.js` | 349 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/agent-control.js` | 118 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/app.js` | 520 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/core.js` | 226 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/icons.js` | 132 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/keys.js` | 612 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/lang.js` | 165 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/lazy.js` | 66 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/menu.js` | 180 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/photo-row.js` | 207 | U1 | read 2026-12-01 (U1) |
| `crates/amb-gui/ui/core/picker.js` | 142 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/core/pinch.js` | 66 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/core/search.js` | 364 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/core/second-window.js` | 56 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/core/tasks.js` | 361 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/core/toolbar.js` | 104 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/core/uitest.js` | 106 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/controls.js` | 282 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/curve.js` | 504 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/darkroom.js` | 219 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/explain.js` | 86 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/filmstrip.js` | 390 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/flat-field.js` | 57 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/frame.js` | 350 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/fx.js` | 209 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/history.js` | 276 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/info.js` | 195 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/meter.js` | 65 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/photo.js` | 267 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/pick-better.js` | 99 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/preset-edit.js` | 108 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/preset-grid.js` | 133 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/preset-hide.js` | 123 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/presetlib.js` | 117 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/presets.js` | 420 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/preview.js` | 571 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/print-aids.js` | 214 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/quickzoom.js` | 290 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/rows.js` | 194 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/scope.js` | 174 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/side-by-side.js` | 208 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/speed-edit.js` | 78 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/split-frames.js` | 104 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/split.js` | 90 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/styles.js` | 150 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/touch.js` | 139 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/wheels.js` | 368 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/develop/zones.js` | 128 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/dialogs/ai-free.js` | 134 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/dialogs/assistant.js` | 178 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/dialogs/borders.js` | 328 | U2 | read 2026-12-01 (U2) |
| `crates/amb-gui/ui/dialogs/connect.js` | 85 | U3 | — |
| `crates/amb-gui/ui/dialogs/export.js` | 485 | U3 | — |
| `crates/amb-gui/ui/dialogs/hub.js` | 344 | U3 | — |
| `crates/amb-gui/ui/dialogs/interfaces.js` | 66 | U3 | — |
| `crates/amb-gui/ui/dialogs/models.js` | 148 | U3 | — |
| `crates/amb-gui/ui/dialogs/monitor.js` | 47 | U3 | — |
| `crates/amb-gui/ui/dialogs/plugins.js` | 453 | U3 | — |
| `crates/amb-gui/ui/dialogs/print.js` | 140 | U3 | — |
| `crates/amb-gui/ui/dialogs/watermark-maker.js` | 249 | U3 | — |
| `crates/amb-gui/ui/help/basics.js` | 161 | U3 | — |
| `crates/amb-gui/ui/help/camsim.js` | 297 | U3 | — |
| `crates/amb-gui/ui/help/figures.js` | 159 | U3 | — |
| `crates/amb-gui/ui/help/help.js` | 138 | U3 | — |
| `crates/amb-gui/ui/help/learn.js` | 131 | U3 | — |
| `crates/amb-gui/ui/help/teach.js` | 366 | U3 | — |
| `crates/amb-gui/ui/help/tips.js` | 162 | U3 | — |
| `crates/amb-gui/ui/index.html` | 2261 | U3 | — |
| `crates/amb-gui/ui/library/batch-export.js` | 162 | U3 | — |
| `crates/amb-gui/ui/library/browse-zoom.js` | 49 | U3 | — |
| `crates/amb-gui/ui/library/browse.js` | 566 | U3 | — |
| `crates/amb-gui/ui/library/bursts.js` | 132 | U3 | — |
| `crates/amb-gui/ui/library/cleanup.js` | 217 | U3 | — |
| `crates/amb-gui/ui/library/collections.js` | 360 | U3 | — |
| `crates/amb-gui/ui/library/cull.js` | 274 | U3 | — |
| `crates/amb-gui/ui/library/denoise.js` | 88 | U3 | — |
| `crates/amb-gui/ui/library/duplicates.js` | 150 | U3 | — |
| `crates/amb-gui/ui/library/folders.js` | 269 | U3 | — |
| `crates/amb-gui/ui/library/grid-zoom.js` | 147 | U3 | — |
| `crates/amb-gui/ui/library/guess-places.js` | 81 | U3 | — |
| `crates/amb-gui/ui/library/import.js` | 280 | U3 | — |
| `crates/amb-gui/ui/library/insights.js` | 387 | U4 | — |
| `crates/amb-gui/ui/library/keyword-tree.js` | 193 | U4 | — |
| `crates/amb-gui/ui/library/libmenus.js` | 64 | U4 | — |
| `crates/amb-gui/ui/library/library-actions.js` | 564 | U4 | — |
| `crates/amb-gui/ui/library/library-grid.js` | 475 | U4 | — |
| `crates/amb-gui/ui/library/library.js` | 557 | U4 | — |
| `crates/amb-gui/ui/library/lightroom.js` | 154 | U4 | — |
| `crates/amb-gui/ui/library/lrcat.js` | 105 | U4 | — |
| `crates/amb-gui/ui/library/map-pins.js` | 65 | U4 | — |
| `crates/amb-gui/ui/library/map-touch.js` | 122 | U4 | — |
| `crates/amb-gui/ui/library/organise.js` | 338 | U4 | — |
| `crates/amb-gui/ui/library/place-field.js` | 136 | U4 | — |
| `crates/amb-gui/ui/library/place-names.js` | 48 | U4 | — |
| `crates/amb-gui/ui/library/place-picker.js` | 117 | U4 | — |
| `crates/amb-gui/ui/library/safety.js` | 151 | U4 | — |
| `crates/amb-gui/ui/library/slideshow.js` | 445 | U4 | — |
| `crates/amb-gui/ui/library/viewer-zoom.js` | 206 | U4 | — |
| `crates/amb-gui/ui/looks/blocks.js` | 90 | U4 | — |
| `crates/amb-gui/ui/looks/columns.js` | 240 | U4 | — |
| `crates/amb-gui/ui/looks/editor-inspector.js` | 298 | U4 | — |
| `crates/amb-gui/ui/looks/editor-keys.js` | 201 | U4 | — |
| `crates/amb-gui/ui/looks/editor.js` | 511 | U4 | — |
| `crates/amb-gui/ui/looks/layout.js` | 410 | U4 | — |
| `crates/amb-gui/ui/looks/looks-dialog.js` | 310 | U4 | — |
| `crates/amb-gui/ui/style.css` | 1763 | U4 | — |
| `crates/amb-gui/ui/tools/crop.js` | 539 | U4 | — |
| `crates/amb-gui/ui/tools/croptool.js` | 413 | U5 | — |
| `crates/amb-gui/ui/tools/guided.js` | 224 | U5 | — |
| `crates/amb-gui/ui/tools/mask-draw.js` | 206 | U5 | — |
| `crates/amb-gui/ui/tools/mask-panel.js` | 373 | U5 | — |
| `crates/amb-gui/ui/tools/mask-polygon.js` | 89 | U5 | — |
| `crates/amb-gui/ui/tools/masks.js` | 564 | U5 | — |
| `crates/amb-gui/ui/tools/select.js` | 400 | U5 | — |
| `crates/amb-gui/ui/tools/spots-dust.js` | 45 | U5 | — |
| `crates/amb-gui/ui/tools/spots.js` | 656 | U5 | — |
| `crates/amb-gui/ui/tools/toolblocks.js` | 84 | U5 | — |
| `crates/amb-gui/ui/tools/trip.js` | 99 | U5 | — |
| `crates/amb-gui/ui/viewer.html` | 22 | U5 | — |
| `crates/amb-gui/ui/viewer/viewer.js` | 104 | U5 | — |
| `crates/amb-gui/ui/widgets-demo.html` | 110 | U5 | — |
| `crates/amb-gui/ui/widgets.css` | 74 | U5 | — |
| `crates/amb-lens/src/geometry.rs` | 299 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/src/interp.rs` | 154 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/src/lcp.rs` | 706 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/src/lensfun.rs` | 704 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/src/lib.rs` | 105 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/src/model.rs` | 670 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/src/names.rs` | 223 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/src/xml.rs` | 158 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/tests/profiles.rs` | 655 | E7 | read 2026-11-30 (E7) |
| `crates/amb-lens/tests/real_db.rs` | 154 | E7 | read 2026-11-30 (E7) |
| `crates/amb-library/src/ai_free.rs` | 71 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/catalog/mod.rs` | 661 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/catalog/prints.rs` | 132 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/catalog/query.rs` | 126 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/catalog/search.rs` | 153 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/catalog/tests.rs` | 482 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/collections.rs` | 339 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/contact.rs` | 124 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/duplicates.rs` | 473 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/files.rs` | 619 | A | read 2026-11-30 (S1) |
| `crates/amb-library/src/flat_fields.rs` | 96 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/folder.rs` | 318 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/gpx.rs` | 194 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/import/eject.rs` | 216 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/import/mod.rs` | 144 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/import/plan.rs` | 155 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/import/run.rs` | 243 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/import/source.rs` | 125 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/import/template.rs` | 130 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/import/tests.rs` | 451 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/info.rs` | 242 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/insights/advice.rs` | 928 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/insights/mod.rs` | 292 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/keywords/mod.rs` | 462 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/keywords/tests.rs` | 229 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/lensdb.rs` | 200 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/lib.rs` | 74 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/lightroom.rs` | 377 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/look.rs` | 113 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/lrcat.rs` | 1045 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/places.rs` | 612 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/src/roots.rs` | 110 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/safety/backup.rs` | 230 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/safety/checksums.rs` | 196 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/safety/mod.rs` | 105 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/safety/space.rs` | 66 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/safety/tests.rs` | 226 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/search.rs` | 135 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/smart.rs` | 505 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/styles.rs` | 212 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/virtual_copy.rs` | 63 | A21 | read 2026-12-01 (A21) |
| `crates/amb-library/src/watermarks.rs` | 232 | S1 | read 2026-11-30 (S1) |
| `crates/amb-library/tests/speed.rs` | 180 | A21 | read 2026-12-01 (A21) |
| `crates/amb-ops/src/ai_label.rs` | 119 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/burst.rs` | 443 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/cleanup.rs` | 411 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/convert.rs` | 441 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/darkroom/mod.rs` | 220 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/darkroom/pick.rs` | 141 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/darkroom/ring.rs` | 135 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/darkroom/strip.rs` | 110 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/darkroom/tests.rs` | 327 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/darkroom/wedge.rs` | 179 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/darkroom/zone.rs` | 149 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/denoise.rs` | 92 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/dust.rs` | 298 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/export_batch.rs` | 598 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/flat_field.rs` | 76 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/frames.rs` | 314 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/lib.rs` | 21 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/merge.rs` | 475 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/negative.rs` | 364 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/object/geometry.rs` | 289 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/object/mod.rs` | 116 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/object/remove.rs` | 201 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/object/select.rs` | 138 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/object/tests.rs` | 160 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/object/words.rs` | 224 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/print.rs` | 372 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/render.rs` | 261 | S4 | read 2026-11-30 (E7) |
| `crates/amb-ops/src/replay.rs` | 296 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/snap.rs` | 157 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/src/style.rs` | 121 | S4 | read 2026-11-30 (S4) |
| `crates/amb-ops/tests/ai_free.rs` | 187 | S4 | read 2026-12-01 (A22) |
| `crates/amb-plugin-sdk/src/lib.rs` | 584 | S8 | read 2026-11-30 (S8) |
| `crates/amb-plugin/src/effect.rs` | 340 | S8 | read 2026-11-30 (S8) |
| `crates/amb-plugin/src/fuji.rs` | 840 | S8 | read 2026-11-30 (S8) |
| `crates/amb-plugin/src/lib.rs` | 515 | B | read 2026-11-30 (S8) |
| `crates/amb-plugin/src/manifest.rs` | 471 | S8 | read 2026-11-30 (S8) |
| `crates/amb-plugin/src/native.rs` | 39 | S8 | read 2026-11-30 (S8) |
| `crates/amb-plugin/src/photo.rs` | 77 | S8 | read 2026-11-30 (S8) |
| `crates/amb-plugin/src/tests.rs` | 436 | S8 | read 2026-11-30 (S8) |
| `crates/amb-plugin/tests/builtin.rs` | 34 | X1 | — (S8 did not read it) |
| `crates/amb-presets/src/ai_free.rs` | 221 | S7 | read 2026-12-01 (A22) |
| `crates/amb-presets/src/amount.rs` | 135 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/files.rs` | 97 | S7 | read 2026-12-01 (A22) |
| `crates/amb-presets/src/lib.rs` | 238 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/linked.rs` | 121 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/lrtemplate.rs` | 452 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/masks.rs` | 694 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/registry.rs` | 184 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/report.rs` | 231 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/retouch.rs` | 238 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/stocks.rs` | 187 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/value.rs` | 147 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/xmp.rs` | 417 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/src/xmp_writer.rs` | 281 | S7 | read 2026-11-30 (S7) |
| `crates/amb-presets/tests/parse_fixtures.rs` | 65 | S7 | read 2026-11-30 (S7) |
| `crates/amb-protocol/src/card.rs` | 177 | A21 | read 2026-12-01 (A21) |
| `crates/amb-protocol/src/catalog.rs` | 346 | A21 | read 2026-12-01 (A21) |
| `crates/amb-protocol/src/command.rs` | 337 | A21 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/compact.rs` | 321 | A21 | read 2026-12-01 (A21) |
| `crates/amb-protocol/src/convert.rs` | 429 | S1 | read 2026-11-30 (S1) |
| `crates/amb-protocol/src/edit.rs` | 213 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/guides.rs` | 205 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/lib.rs` | 104 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/masks/describe.rs` | 145 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/masks/fields.rs` | 627 | S1 | read 2026-11-30 (S1) |
| `crates/amb-protocol/src/masks/mod.rs` | 540 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/masks/tests.rs` | 422 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/reference.rs` | 221 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/schema.rs` | 570 | S1 | read 2026-11-30 (S1) |
| `crates/amb-protocol/src/sidecar/mod.rs` | 267 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/sidecar/read.rs` | 235 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/sidecar/tests.rs` | 401 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/sidecar/write.rs` | 584 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/sidecar/write/names.rs` | 137 | S1 | read 2026-11-30 (S1) |
| `crates/amb-protocol/src/spots.rs` | 672 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/state/files.rs` | 261 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/state/mod.rs` | 397 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/state/plan.rs` | 449 | S1 | read 2026-11-30 (S1) |
| `crates/amb-protocol/src/state/query.rs` | 140 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/src/state/snapshots.rs` | 105 | A22 | read 2026-12-01 (A22) |
| `crates/amb-protocol/tests/protocol.rs` | 1014 | A22 | read 2026-12-01 (A22) |
| `crates/amb-testkit/src/dng.rs` | 331 | E7 | read 2026-11-30 (E7) |
| `crates/amb-testkit/src/lib.rs` | 540 | E7 | read 2026-11-30 (E7) |
| `crates/amb-testkit/src/patterns.rs` | 343 | E7 | read 2026-11-30 (E7) |
| `examples/interfaces/minimal/app.js` | 105 | U5 | — |
| `examples/interfaces/minimal/index.html` | 24 | U5 | — |
| `examples/interfaces/minimal/style.css` | 17 | U5 | — |
| `plugins/auto-tone/src/lib.rs` | 161 | S8 | read 2026-11-30 (S8) |
| `plugins/duotone/src/lib.rs` | 71 | S8 | read 2026-11-30 (S8) |
| `plugins/film-recipe/src/lib.rs` | 513 | S8 | read 2026-11-30 (S8) |
| `plugins/glitch/src/blocks.rs` | 167 | S8 | read 2026-11-30 (S8) |
| `plugins/glitch/src/lib.rs` | 263 | S8 | read 2026-11-30 (S8) |
| `plugins/glitch/src/shift.rs` | 241 | S8 | read 2026-11-30 (S8) |
| `plugins/glitch/src/sort.rs` | 142 | S8 | read 2026-11-30 (S8) |
| `plugins/halftone/src/lib.rs` | 186 | S8 | read 2026-11-30 (S8) |
| `plugins/halftone/src/rainbow.rs` | 88 | S8 | read 2026-11-30 (S8) |
| `plugins/halftone/src/screens.rs` | 178 | S8 | read 2026-11-30 (S8) |
| `plugins/heat-camera/src/lib.rs` | 107 | S8 | read 2026-11-30 (S8) |
| `plugins/holographic/src/lib.rs` | 145 | S8 | read 2026-11-30 (S8) |
| `plugins/hue-trip/src/lib.rs` | 92 | S8 | read 2026-11-30 (S8) |
| `plugins/kaleidoscope/src/lib.rs` | 175 | S8 | read 2026-11-30 (S8) |
| `plugins/light-leak/src/lib.rs` | 131 | S8 | read 2026-11-30 (S8) |
| `plugins/paint/src/lib.rs` | 325 | S8 | read 2026-11-30 (S8) |
| `plugins/random-look/src/lib.rs` | 312 | S8 | read 2026-11-30 (S8) |
| `plugins/tilt-shift/src/lib.rs` | 105 | S8 | read 2026-11-30 (S8) |
| `tools/code-metrics.py` | 151 | S8 | read 2026-11-30 (S8) |
| `tools/lang-table.py` | 128 | S8 | read 2026-11-30 (S8) |
| `tools/lightroom-kit/ambrotype-kit.lrplugin/Info.lua` | 16 | S8 | read 2026-11-30 (S8) |
| `tools/lightroom-kit/ambrotype-kit.lrplugin/Kit.lua` | 203 | S8 | read 2026-11-30 (S8) |
| `tools/lightroom-kit/ambrotype-kit.lrplugin/ReadSliders.lua` | 81 | S8 | read 2026-11-30 (S8) |
| `tools/lightroom-kit/ambrotype-kit.lrplugin/RunSession.lua` | 225 | S8 | read 2026-11-30 (S8) |
| `tools/lightroom-kit/test-plugin.lua` | 380 | S8 | read 2026-11-30 (S8) |
| `tools/sync-hub.py` | 66 | S8 | read 2026-11-30 (S8) |
