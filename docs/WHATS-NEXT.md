# What's next

A short running list, kept up to date as work lands. Newest decisions first. Everything planned, in order, is in [ROADMAP.md](ROADMAP.md); what's missing is in [GAPS.md](GAPS.md). Projects we researched, and when we last checked them, are in [research/watchlist.md](research/watchlist.md).

## Waiting on the owner

0. **Sample photos from your Fujifilm** (owner, 2026-11-11): a few raws if you have them, JPEGs are fine too (JPEGs show the library, Insights and the look presets well; raws are needed only for the raw pipeline and Convert raws). For the README screenshots and the sample photo.
1. **v0.1.0:** try the editor on a Mac and once on Windows (the list is in ROADMAP.md's v0.1 checklist), then say go: tag, check the draft release, publish, and point the README at it.
2. **Auto Density and Auto Grade on real negatives:** try both switches (Negative panel, beside Auto) on a roll. If they look right, they become Auto's default.
3. **GPU speed:** export a 24 MP raw on the Mac with and without `AMB_GPU=off` (both are tiled or whole as the GPU's memory allows). And AI on the GPU: time Select object's first click and an AI Remove with and without `AMB_AI_GPU=off` (Settings → AI models says where they run).
4. **Your sample raw** to replace the stand-in sample photo, after the release.
5. **The first language** (2026-11-25): which language comes first, and who checks the draft. Every text is ready to translate, but no language file exists yet (`first-language`).
6. **The audit and fix run** (2026-11-30, going on 2026-12-21; where it stands is in [audits/README.md](audits/README.md)): what it needs from you is listed here as it comes up.
   - **Your call (Z1-4):** the largest picture we open is 400 megapixels, which needs about 5 GB of memory. Lower it to about 150, or keep it for big scans and panoramas? We suggest keeping it.
   - **Your call (Z1-110):** when a Hub item or a theme fails its check ("Can't be installed: …"), should the UI tests count that as an error, as they do for a plugin?
   - **Your call (A21-5, Z1-142):** before Import's Move, or a move to another drive, deletes an original, the copy is read back from the disk. On an NTFS or exFAT drive under Linux with the FUSE drivers, and on a Mac, that read may come from memory instead, so a disk that stored a wrong byte goes unnoticed. Keep the original there and say so (we suggest this), or delete it and say the copy wasn't proven?
   - **Your call (S8-9):** a task plugin's button runs any editor action at one click ("Pink sky" could reject the photo); its real action shows only in the tooltip and in Plugins. [design/plugin-kinds.md](design/plugin-kinds.md) says tasks need no approval. Keep it so, or ask before an action that changes ratings, flags or files?
   - **Your call:** the rules proposed for codestyle.md at the end of [audits/to-fix.md](audits/to-fix.md).
   - **Your call:** should an export with an AI edit carry an AI mark of our own (see [design/ai-free.md](design/ai-free.md), "Not yet")?
7. **The Lightroom trial is over** (2026-12-07): everything that needs Lightroom is collected, Lightroom is closed and its catalogue is copied beside the renders. Left for you: uninstall it and cancel the plan. Keep `D:\lr-out`, its copy `E:\lr-out-copy` and `E:\lr-kit` until the fitting is done ([lightroom-trial-plan.md](lightroom-trial-plan.md), Finish as run: what is kept, what each set is for, what was not collected).
8. **Coming from Lightroom Classic** (2026-12-07): a name for the layout and theme in its manner, whether its keys come with it as one choice, and which of the things it has and we don't go on the roadmap ([research/18](research/18-lightroom-classic-interface.md) §5 and §8).

## Up next

The order is [ROADMAP.md](ROADMAP.md)'s. The first open rows:

- **The first language file** (`first-language`): once the owner picks the language, a small model drafts `data/lang/<code>.json` (the photography terms with it), a person checks
- **The fitting** (`fit-model-constants` and the other rows of ROADMAP §5 that the trial fed): compare Lightroom's renders with ours and fit our numbers, on the owner's computer only, from `D:\lr-out` and `E:\lr-kit` ([lightroom-trial-plan.md](lightroom-trial-plan.md), Finish as run, says which session is for what). The release `amb.exe` there predates 2026-12-06's fixes, and a build needs Visual Studio Build Tools repaired (they lost `lib` and `include` on 2026-12-06). In hand: the angles Upright finds, measured 2026-12-14, next steps in §6 Results, 20

Not ready yet (need a decision before a brief):

- **Rust's words** (`language-table` step 3): how errors carry a code and their values; the settings' texts per language wait on the first language ([design/language.md](design/language.md))

## Recently done

The newest 15. Older ones are in [CHANGELOG.md](CHANGELOG.md): look there for anything not listed here. When a new line goes in, move the oldest there.

- 2026-12-20: **Mask overlay as an outline, and out of the way of a slider** (masks): Masks → **Outline** (Shift+O) draws the shown mask as a thin red line, so the edit inside it stays visible; the red also hides while a develop slider is held and comes back on release.
- 2026-12-20: **Folders with virtual copies open in linear time** (E2-8, round 3): `virtual_copy_of` keeps each folder's raw listing while the folder's mtime is unchanged, so every caller shares it; the catalogue's `records` and `amb mcp`'s `list_photos` no longer list the folder per copy.
- 2026-12-19: **Masks and zoom from a tester's notes** (bugs): a mask's eye box hides and shows the mask again (a click on it did nothing), the red mask overlay no longer colours the histogram and the vectorscope, and a trackpad pinch on a zoomed photo scales the sharp view smoothly instead of blinking and reloading at each step.
- 2026-12-16: **Two red errors that weren't** (bugs): renaming, moving or trashing the open photo no longer shows "no photo open", and Ctrl+Z with nothing left to undo does nothing instead of showing an error. The UI tests now fail when the editor shows an error a step didn't expect, which is how both were found.
- 2026-12-15: **Reset all, and History for an edit from before** (bug): a photo whose edit came from an older version or from Lightroom, with no History of ours, showed "Original" and "No edits yet" over its edit. History now starts at "Earlier edits", and **Reset all** (Edit menu, Ctrl+Shift+R; `amb do photo reset:all`) takes any edit back to the defaults in one step that Undo brings back.
- 2026-12-13: **The parametric curve's splits as Lightroom's** (part of `fit-model-constants`): a preset that moves the splits under the tone curve now tones as in Lightroom (a quarter of the error it had), and `amb do` takes values with spaces in them, such as a flat-field profile's path on a Mac.
- 2026-12-13: **Red eye and pet eye** (`red-eye`, done): Red eye (Shift+E) makes a flash's red pupils, or a pet's glowing eyes, dark: click each one, or drag over it. Pupil size and Darken as in Lightroom, and eyes fixed in Lightroom now show. `amb red-eye` does the same. No AI; the look is ours ([design/red-eye.md](design/red-eye.md)).
- 2026-12-13: **Texture and Clarity with Lightroom's own kind of filter** (`local-laplacian`, done): both now bring out or soften detail as Lightroom's do, on the CPU and the GPU; Clarity +100 does twice as much of Lightroom's change as before without a bright or dark rim along strong edges, and negative Clarity leaves deep shadows alone and no longer darkens the photo. Photos edited with either look different, as Lightroom shows them ([lightroom-findings.md](lightroom-findings.md))
- 2026-12-13: **The vignette's every style and slider as Lightroom's** (part of `fit-model-constants`): Amount, Midpoint, Roundness, Feather, Highlights and the three styles, on the CPU and the GPU. Its worst errors fell from 12 to 3 ΔE00 ([lightroom-findings.md](lightroom-findings.md))
- 2026-12-13: **Sharpening and noise reduction as Lightroom's** (part of `fit-model-constants`): sharpening did a tenth to a quarter of Lightroom's and now does 75 to 100 %, without wide halos; Color noise reduction works from its first steps. Both show in the preview as they will in the export. Every raw edit looks crisper than before, as sharpening is on by default ([lightroom-findings.md](lightroom-findings.md))
- 2026-12-13: **Dehaze as Lightroom's, both ways** (part of `fit-model-constants`): +50 is 2.2 ΔE00 from Lightroom's (was 3.3), +100 4.2 (was 7.5), and adding haze fits better too ([lightroom-findings.md](lightroom-findings.md))
- 2026-12-13: **Shadow Tint as Lightroom's** (part of `fit-model-constants`): the Calibration panel's last slider raises the photo's black in green or magenta as Lightroom does; before, it had a third of the effect ([lightroom-findings.md](lightroom-findings.md))
- 2026-12-13: **The Calibration panel as Lightroom's**: the Red, Green and Blue Hue and Saturation sliders do what Lightroom's do (median ΔE00 1.1–1.8 at ±100 on raws, was 1.6–3.3; raising a saturation was less than half as strong). Presets with teal and orange built there look right now.
- 2026-12-13: **Adobe Color and Lightroom's other raw looks** (`base-look`, done; `fit-preset-amount`, done): photos and presets that name Adobe Color, Landscape, Monochrome, Neutral, Portrait or Vivid now render with it, from our own fit (median ΔE00 0.4–1.3, was 1.2–3.0), and so do 26 Camera Matching profiles on six cameras. They are in the Profile menu. Creative looks (Artistic, Vintage, …) still need their tables decoded ([lightroom-trial-plan.md](lightroom-trial-plan.md) §6 Results, 13c)
- 2026-12-13: **Raws take Lightroom's colours** (`base-look`, part 2): hues, saturation and white balance now match Adobe Standard's on ten cameras (median ΔE00 0.45–1.4 at As Shot; far white balances were 4 to 6 off and are now 1 to 1.7), and other cameras come closer too; As Shot reads the same kelvin as Lightroom on those ten. Existing raw edits look a little different: less saturated, yellow-greens most ([lightroom-trial-plan.md](lightroom-trial-plan.md) §6 Results, 13b)
