// SPDX-License-Identifier: GPL-3.0-or-later
// The Presets panel (favourites, hover preview, right-click menu), saving a
// preset, Auto, Surprise me and Match look.
"use strict";

// One choice for every preset: from the original (the default), or on top
// of the edit (they chain, as in Lightroom). "The original" resets the look groups
// first and keeps what belongs to this photo: crop, spots, masks, geometry
// and a film negative's conversion. Kept on this computer.
function presetsFromOriginal() {
  return $("preset-from-original").checked;
}

// The commands that apply a preset, by that choice; one undo step.
async function presetCommands(path, extra = {}) {
  const apply = { cmd: "apply_preset", path, amount: Number($("preset-amount").value), ...extra };
  if (!presetsFromOriginal()) return [apply];
  if (!ui.pasteGroups) ui.pasteGroups = await invoke("paste_groups");
  const resets = ui.pasteGroups.filter((g) => g.default && g.name !== "negative").map((g) => ({ cmd: "reset_group", group: g.name }));
  return [...resets, apply];
}

// Quietly: the photo and History show what it did.
async function applyPreset(p) {
  run(presetCommands(p.path), `Preset: ${p.name}`, { quiet: true });
}

function wirePresetOriginal() {
  const box = $("preset-from-original");
  // On unless turned off (a new key: before, off was the default).
  box.checked = store.text("amb.presetsOnTop") !== "1";
  box.addEventListener("change", () => {
    store.setText("amb.presetsOnTop", box.checked ? "" : "1");
  });
}

async function loadPresetFavourites() {
  try {
    ui.presetFavourites = new Set(await invoke("preset_favourites"));
  } catch {
    ui.presetFavourites = new Set();
  }
}

async function togglePresetFavourite(p) {
  const on = !ui.presetFavourites?.has(p.path);
  try {
    await invoke("set_preset_favourite", { path: p.path, on });
    await loadPresetFavourites();
    renderPresets();
  } catch (e) {
    showError(e);
  }
}

async function applyPresetToFolder(p) {
  const paths = folderPhotos();
  if (!paths.length) return;
  status(t("Applying \"{name}\" to {n} photos…", { name: p.name, n: paths.length }));
  const at = ui.info?.path;
  const commands = await presetCommands(p.path);
  const r = await aiAsking((aiOk) => invoke("apply_to_photos", { paths, label: `preset ${p.name} on the folder`, commands, aiOk }));
  if (!r) return status(t("Ready"));
  // The person may have moved to another photo meanwhile: its state is not r.state.
  if (ui.info?.path === at) {
    if (r.state) setState(r.state);
    requestPreview(false);
    loadFolder(at, true);
  }
  const photos = plural(r.changed.length, "photo");
  toast(r.errors.length ? t("\"{name}\" applied to {photos}; {n} failed: {why}", { name: p.name, photos, n: r.errors.length, why: r.errors[0] }) : t("\"{name}\" applied to {photos}", { name: p.name, photos }), r.errors.length > 0);
}

// One tickable row for a settings group: the list of "Apply some of its
// settings…" and the groups of the Edit dialog (preset-edit.js).
function presetGroupRow(g, checked) {
  return el("label", { class: "inline-check" }, el("input", { type: "checkbox", value: g.name, checked }), el("span", {}, t(g.label)));
}

// Apply a preset's settings from some groups only (Lightroom's "Apply
// preset settings: …"); the other groups stay as they are.
async function applyPresetPartly(p) {
  if (!ui.info) return;
  const path = ui.info.path;
  if (!ui.pasteGroups) ui.pasteGroups = await invoke("paste_groups");
  const dlg = $("paste-dialog");
  dlg.querySelector("h2").textContent = t("Apply “{name}”", { name: p.name });
  dlg.querySelector("button.primary").textContent = t("Apply");
  $("paste-what").textContent = t("Only the ticked groups' settings come from the preset; the rest of the edit stays as it is.");
  const list = $("paste-groups");
  list.replaceChildren(...ui.pasteGroups.map((g) => presetGroupRow(g, ui.presetGroups?.has(g.name) ?? true)));
  const choice = await askDialog(dlg);
  dlg.querySelector("h2").textContent = t("Paste settings");
  dlg.querySelector("button.primary").textContent = t("Paste");
  if (choice !== "ok") return;
  const groups = [...list.querySelectorAll("input:checked")].map((b) => b.value);
  ui.presetGroups = new Set(groups);
  if (!groups.length) return;
  run([{ cmd: "apply_preset", path: p.path, amount: Number($("preset-amount").value), include_groups: groups }], `Preset (part): ${p.name}`, { path });
}

// Hovering a preset shows the photo with it, as Lightroom's Navigator does;
// nothing is applied until it's clicked.
const hoverPreset = { timer: 0, shown: false, token: 0 };
function presetHover(p) {
  hoverPreview(p && (() => presetCommands(p.path)));
}

// The photo as `commands()` would make it, after a moment's hover; null
// takes the preview off. Also the Trippy task's effect buttons (tasks.js).
function hoverPreview(commands) {
  clearTimeout(hoverPreset.timer);
  const token = ++hoverPreset.token;
  if (!commands) {
    if (hoverPreset.shown) {
      hoverPreset.shown = false;
      ui.overrides = {};
      requestPreview(false);
    }
    return;
  }
  if (!ui.info || ui.active || ui.crop.on) return;
  hoverPreset.timer = setTimeout(async () => {
    try {
      const overrides = await invoke("trial_overrides", { commands: await commands() });
      if (token !== hoverPreset.token) return;
      ui.overrides = overrides;
      hoverPreset.shown = true;
      requestPreview(false);
    } catch {
      // A preset (or effect) that can't be read just isn't previewed.
    }
  }, 180);
}

// Offer a preset to the hub as a pull request on GitHub (a GitHub account is
// needed there). Only for presets you made: bought ones aren't yours to share.
async function sharePresetToHub(p) {
  if (!(await askYes(t("Share “{name}” with everyone on the Ambrotype hub? Only share presets you made yourself: bought or downloaded ones usually may not be passed on. GitHub opens; you need an account there.", { name: p.name })))) return;
  try {
    const how = await invoke("preset_submit", { path: p.path, name: p.name });
    toast(how === "link"
      ? t("GitHub is open with the preset filled in: press Commit changes, then Create pull request.")
      : t("The preset is too big for a link: GitHub is open on the hub's upload page, and the file is shown in its folder. Drag it in, then Propose changes."));
  } catch (e) {
    showError(e);
  }
}

// The open photo's edit as a one-click preset (src/preset_files.rs `save_preset`),
// effects (amb:Effects) included; `group` fills the dialog's Group. Returns the
// saved preset's entry, when it went into the app's presets folder.
async function savePresetFlow(name = "", group = null) {
  // A preset of that name is there: ask, then save again with `replace`. Null when they say no.
  const call = async (cmd, args) => {
    try {
      return await invoke(cmd, { ...args, replace: false });
    } catch (e) {
      if (!/^a preset called “.*” already exists$/.test(String(e))) throw e;
      if (!(await askYes(t("{error}. Replace it?", { error: String(e) })))) return null;
      return invoke(cmd, { ...args, replace: true });
    }
  };
  if (!ui.info) return toast(t("Open a photo first."), true);
  const dlg = $("save-preset-dialog");
  const f = dlg.querySelector("form");
  f.preset_name.value = name;
  if (group != null) f.preset_group.value = group;
  const asked = askDialog(dlg);
  f.preset_name.focus();
  const choice = await asked;
  if (choice !== "ok" && choice !== "to") return;
  try {
    if (choice === "to") {
      // Into a folder of the user's (a synced one): it joins the preset folders.
      let last = null;
      last = store.text("amb.presetSaveDir");
      const list = await call("save_preset_to", { name: f.preset_name.value, group: f.preset_group.value, dir: last });
      if (!list) return;
      ui.presets = list;
      const saved = ui.presets.find((p) => p.name === f.preset_name.value.trim());
      if (saved) store.setText("amb.presetSaveDir", dirOf(saved.path));
      renderPresets();
      const name = f.preset_name.value.trim();
      toast(saved ? t("Saved the preset “{name}” in {dir}", { name, dir: dirOf(saved.path) }) : t("Saved the preset “{name}”", { name }));
      return;
    }
    const saved = await call("save_preset", { name: f.preset_name.value, group: f.preset_group.value });
    if (!saved) return null;
    ui.presets = saved;
    renderPresets();
    toast(t("Saved the preset “{name}” (in {group})", { name: f.preset_name.value.trim(), group: f.preset_group.value.trim() || t("Yours") }));
    const group = f.preset_group.value.trim() || "Yours";
    return ui.presets.find((p) => p.name === f.preset_name.value.trim() && p.group === group) ?? null;
  } catch (e) {
    showError(e);
  }
}

// A pasted Fujifilm-style recipe as a preset in the Fuji group (src/commands/presets.rs
// `fuji_recipe`); applied to the open photo straight away.
async function fujiRecipeFlow() {
  const dlg = $("fuji-dialog");
  const f = dlg.querySelector("form");
  // The open photo's camera picks the sensor when it's a Fujifilm.
  const camera = ui.info?.camera || "";
  if (/fujifilm/i.test(camera) && !f.fuji_sensor.dataset.touched) {
    const model = camera.replace(/fujifilm/i, "").trim();
    f.fuji_sensor.dataset.camera = model;
  }
  const asked = askDialog(dlg);
  f.fuji_text.focus();
  const choice = await asked;
  if (choice !== "ok" || !f.fuji_text.value.trim()) return;
  try {
    const sensor = f.fuji_sensor.value || f.fuji_sensor.dataset.camera || null;
    const r = await invoke("fuji_recipe", { text: f.fuji_text.value, sensor, name: f.fuji_name.value });
    ui.presets = r.presets;
    renderPresets();
    const notes = r.notes.length ? ` ${r.notes.join(". ")}.` : "";
    toast(t("Made the preset “{name}” (Fuji, {sensor}).{notes}", { name: r.name, sensor: r.sensor, notes }));
    const made = ui.presets.find((p) => p.path === r.path);
    if (made && ui.info) await applyPreset(made);
    f.fuji_text.value = "";
    f.fuji_name.value = "";
  } catch (e) {
    showError(e);
  }
}

// Auto, as Lightroom's: the tone sliders (Basic's Auto button) or the
// white balance (WB: Auto), worked out on a small copy, one undo step.
async function autoFlow(tone, white) {
  if (!ui.info) return;
  const at = ui.info.path;
  status(tone ? t("Auto tone…") : t("Auto white balance…"));
  $("busy").hidden = false;
  try {
    const { commands, reasons } = await invoke("auto_settings", { tone, white });
    if (white && !commands.some((c) => c.name === "Temperature" || c.name === "IncrementalTemperature")) {
      // Too little grey to judge the light by: keep the camera's.
      commands.push({ cmd: "set_param", name: "WhiteBalance", value: "Auto" });
      if (!tone) toast(t("Too little grey in this photo to judge the light by, so Auto keeps the camera's white balance."));
    }
    if (!(await run(commands, tone ? "Auto" : "Auto white balance", { path: at }))) return;
    explainShow(reasons, tone ? t("Auto") : t("Auto white balance"));
  } catch (e) {
    // Refused because another photo was opened meanwhile: nobody waits for it.
    if (ui.info?.path === at) showError(e);
  } finally {
    $("busy").hidden = true;
    status("");
  }
}

// Auto edit: a starting point for the whole photo in one undo step. Auto
// tone and white balance, the lens profile and colour fringes, a little
// vibrance, and a crooked horizon levelled (cropped to fit) when the photo
// has clear lines and no crop yet. The toast says what it did.
async function autoEditFlow() {
  if (!ui.info) return toast(t("Open a photo first."), true);
  if (ui.crop.on) await exitCrop(true);
  const at = ui.info.path;
  status(t("Auto edit…"));
  $("busy").hidden = false;
  const btn = $("btn-auto");
  if (btn) btn.disabled = true;
  try {
    const did = [];
    const { commands, reasons } = await invoke("auto_settings", { tone: true, white: true });
    if (commands.some((c) => /Exposure|Contrast|Highlights|Shadows|Whites|Blacks/.test(c.name))) did.push(t("tone"));
    if (commands.some((c) => c.name === "Temperature" || c.name === "IncrementalTemperature")) did.push(t("white balance"));
    const set = (name, value) => commands.push({ cmd: "set_param", name, value });
    if (!currentValue("LensProfileEnable")) set("LensProfileEnable", true);
    if (!currentValue("AutoLateralCA")) set("AutoLateralCA", true);
    if (!currentValue("Vibrance")) {
      set("Vibrance", 15);
      did.push(t("vibrance"));
    }
    did.push(t("lens corrections"));
    if (!currentValue("HasCrop")) {
      const a = await invoke("level_angle").catch(() => null);
      if (a != null && Math.abs(a) >= 0.2) {
        const st = await invoke("crop_state");
        const rect = AmbCrop.straighten(st.rect, Math.max(-45, Math.min(45, a)), ui.info.width, ui.info.height, st.angle_sign);
        commands.push(...(await invoke("crop_commands", { rect })));
        did.push(t("levelled {angle}°", { angle: `${a > 0 ? "+" : ""}${a.toFixed(1)}` }));
      }
    }
    if (!(await run(commands, "Auto edit", { path: at }))) return;
    explainShow(reasons, t("Auto edit"));
    toast(t("Auto edit: {did}. A starting point to adjust; Undo (Ctrl+Z) takes it all back.", { did: did.join(", ") }));
  } catch (e) {
    if (ui.info?.path === at) showError(e);
  } finally {
    $("busy").hidden = true;
    if (btn) btn.disabled = !ui.info;
    status("");
  }
}

// Surprise me: six random looks from the Random look plugin as
// thumbnails; clicking one applies it (one undo step). Seeds are shown so
// a look can be found again.
// Each opening of the dialog counts up, so a roll still running from an
// earlier opening drops its looks instead of replacing the new ones.
const surprise = { opening: 0 };

async function surpriseFlow() {
  if (!ui.info) return toast(t("Open a photo first."), true);
  const opening = ++surprise.opening;
  const path = ui.info.path;
  const current = () => opening === surprise.opening;
  const dlg = $("surprise-dialog");
  const grid = $("surprise-grid");
  let seed = Math.floor(Math.random() * 1e9);
  let busy = false;
  // A typed seed starts the looks again from it; "More" goes on from the last.
  const roll = async (fresh = true) => {
    if (busy || !current()) return;
    const typed = $("surprise-seed").value.trim();
    if (fresh && typed !== "" && Number.isInteger(Number(typed)) && Number(typed) >= 0) seed = Number(typed);
    busy = true;
    $("surprise-more").disabled = true;
    $("surprise-status").textContent = t("Making looks…");
    try {
      const variants = await invoke("surprise", {
        seed,
        count: 6,
        params: {
          style: $("surprise-style").value,
          strength: Number($("surprise-strength").value),
          colour: $("surprise-colour").checked,
          tone: $("surprise-tone").checked,
          finish: $("surprise-finish").checked,
        },
      });
      seed += variants.length;
      if (!current()) return;
      grid.replaceChildren(...variants.map((v) => {
        const b = el("button", { type: "button", title: t("Seed {seed}", { seed: v.seed }) });
        const img = el("img");
        img.src = v.image;
        img.alt = t("Look {seed}", { seed: v.seed });
        const label = el("span", {}, t("seed {seed}", { seed: v.seed }));
        b.append(img, label);
        b.addEventListener("click", async () => {
          dlg.close("cancel");
          await run(v.commands, `Surprise me (seed ${v.seed})`, { path });
        });
        return b;
      }));
      $("surprise-status").textContent = t("Click a look to apply it. Each is an ordinary edit you can keep tweaking, and Undo takes it back.");
    } catch (e) {
      if (current()) lineError($("surprise-status"), e);
    } finally {
      busy = false;
      if (current()) $("surprise-more").disabled = false;
    }
  };
  $("surprise-more").onclick = () => roll(false);
  for (const id of ["surprise-style", "surprise-colour", "surprise-tone", "surprise-finish", "surprise-seed", "surprise-strength"]) $(id).onchange = () => roll();
  grid.replaceChildren();
  dlg.showModal();
  roll();
}

// Match look: pick reference photos, find settings for their look, show
// them on the photo, and apply them as one undo step.
async function matchFlow() {
  if (!ui.info) return toast(t("Open a photo first."), true);
  const path = ui.info.path;
  const refs = await invoke("pick_references");
  if (!refs.length) return;
  const dlg = $("match-dialog");
  styles.matchRefs = refs;
  const names = refs.map(fileName);
  $("match-refs").textContent = t("{refs}: {names}", { refs: plural(refs.length, "reference"), names: names.join(", ") });
  const table = $("match-lines");
  table.hidden = true;
  table.replaceChildren();
  $("match-apply").disabled = true;
  $("match-find").disabled = false;
  $("match-status").textContent = t("Measures how light, warm and colourful the references are, then finds the settings that give this photo the same. The photo shows the result before you apply it.");
  let proposal = null;
  const preview = (commands) => {
    ui.overrides = {};
    for (const c of commands) ui.overrides[c.name] = c.value;
    requestPreview(false);
  };
  const find = async () => {
    const parts = [...dlg.querySelectorAll(".match-parts input:checked")].map((i) => i.value);
    if (!parts.length) return toast(t("Choose at least one part to match."), true);
    $("match-find").disabled = true;
    $("match-apply").disabled = true;
    $("match-status").textContent = t("Finding settings…");
    try {
      const found = await invoke("match_look", { references: refs, parts });
      // Cancelled meanwhile: the late result must not paint a look that is not applied.
      if (!dlg.open) return;
      proposal = found;
      table.replaceChildren(...proposal.lines.map((l) => {
        const tr = el("tr");
        for (const cell of [t(l.label), l.before, "→", l.after]) {
          const td = el("td", {}, cell);
          tr.append(td);
        }
        return tr;
      }));
      table.hidden = !proposal.lines.length;
      const closer = proposal.before > 0 ? Math.round(100 * (1 - proposal.after / proposal.before)) : 0;
      $("match-status").textContent = proposal.lines.length
        ? t("{settings}; the look is {closer}% closer ({renders} test renders).", { settings: plural(proposal.lines.length, "setting"), closer, renders: proposal.renders })
        : t("The photo already matches: nothing to change.");
      $("match-apply").disabled = !proposal.commands.length;
      preview(proposal.commands);
    } catch (e) {
      lineError($("match-status"), e);
    } finally {
      $("match-find").disabled = false;
    }
  };
  $("match-find").onclick = find;
  const asked = askDialog(dlg);
  find();
  const choice = await asked;
  ui.overrides = {};
  if (choice === "ok" && proposal) {
    if (!(await run(proposal.commands, "Match look", { path }))) return;
    explainShow(proposal.reasons, t("Match look"));
  } else requestPreview(false);
}

async function loadPresets(add = false) {
  try {
    ui.presets = await invoke(add ? "add_preset_folder" : "presets");
    if (!ui.presetFavourites) await loadPresetFavourites();
    await loadPresetHidden();
    renderPresets();
  } catch (e) {
    showError(e);
  }
}
