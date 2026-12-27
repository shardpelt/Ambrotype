// SPDX-License-Identifier: GPL-3.0-or-later
// Film scan: the Flat-field row of the Film Negative panel. A profile made from
// a shot of the bare light source evens out the light of a copy stand or light
// panel (amb:FlatField holds its path). The row's menu lists the saved
// profiles, "None", and "Make from a shot…"; the key action does the last.
"use strict";

const flat = { profiles: [] };
const FLAT_MAKE = "\u0000make";

async function flatRefresh() {
  try {
    flat.profiles = await invoke("flat_fields_list");
  } catch {
    flat.profiles = [];
  }
  syncControls();
}

// None, the saved profiles, the edit's own if it's elsewhere, then making one.
function flatFillOptions(select, current) {
  const options = [["", t("None")], ...flat.profiles.map((p) => [p.path, p.name, true])];
  if (current && !flat.profiles.some((p) => p.path === current)) options.push([current, fileName(String(current)).replace(/\.json$/i, ""), true]);
  options.push([FLAT_MAKE, t("Make from a shot…")]);
  const want = options.map(([v, text]) => `${v}\u0001${text}`).join("\n");
  if (select.dataset.options !== want) {
    select.replaceChildren(...options.map(([v, text, own]) => el("option", { value: JSON.stringify(v), translate: own ? "no" : null }, text)));
    select.dataset.options = want;
  }
}

// A choice in the row: a profile, none, or making one.
async function flatCommit(value) {
  if (value === FLAT_MAKE) {
    syncControls();
    return flatMakeFlow();
  }
  if (!value) return run([{ cmd: "reset_param", name: "amb:FlatField" }]);
  run([{ cmd: "set_param", name: "amb:FlatField", value }]);
}

// Pick a shot of the bare light, make a profile named after its file, and put it on the photo.
async function flatMakeFlow() {
  if (!ui.info) return;
  const path = ui.info.path; // the profile goes on this photo
  try {
    const shot = await invoke("pick_flat_shot");
    if (!shot) return;
    status(t("Measuring the light…"));
    const made = await invoke("make_flat_field", { shot, name: fileName(shot).replace(/\.[^.]*$/, "") });
    await flatRefresh();
    status(t("Flat-field profile “{name}” made.", { name: made.name }));
    run([{ cmd: "set_param", name: "amb:FlatField", value: made.path }], null, { path });
  } catch (e) {
    status("");
    showError(e);
  }
}
