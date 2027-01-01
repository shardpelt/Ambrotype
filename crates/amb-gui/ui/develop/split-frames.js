// SPDX-License-Identifier: GPL-3.0-or-later
// Split into frames (amb_ops::frames): a scan of a half-frame pair or a strip
// shot in one go becomes one photo per frame. The dialog shows the scan with
// the frames found drawn on it; Split crops the open photo to the first frame
// (one undo step) and makes a virtual copy, with the same edit, for each of
// the others. Opened from the Film Negative panel or the key action.
"use strict";

const split = {
  seq: 0,       // the newest search asked for; older answers are dropped
  frames: [],   // the crops found: [left, top, right, bottom] fractions
};

// The frame count asked for: a whole number, or null for Auto.
function splitCount() {
  const n = Math.round(Number($("split-count").value));
  return $("split-layout").value === "strip" && n >= 1 ? n : null;
}

async function splitOpen() {
  if (!ui.info) return toast(t("Open a photo first."), true);
  if (!$("split-dialog").open) $("split-dialog").showModal();
  await splitFind();
}

// Look for the frames with the choices as they are, and draw them.
async function splitFind() {
  const seq = ++split.seq;
  const layout = $("split-layout").value;
  $("split-count").disabled = layout !== "strip";
  $("split-go").disabled = true;
  $("split-status").textContent = t("Looking for frames…");
  let found;
  try {
    found = await invoke("negative_split_preview", { layout, count: splitCount() });
  } catch (e) {
    if (seq !== split.seq) return;
    split.frames = [];
    $("split-stage").hidden = true;
    lineError($("split-status"), e);
    return;
  }
  if (seq !== split.seq) return;
  split.frames = found.frames;
  splitDraw(found);
}

// The scan with a numbered box over each frame found.
function splitDraw({ image, frames, boxes: places }) {
  const img = $("split-img");
  img.src = image;
  const boxes = places.map(([l, top, r, b], i) => {
    const box = el("div", { class: "split-box" }, el("span", {}, String(i + 1)));
    box.style.setProperty("--x", `${l * 100}%`);
    box.style.setProperty("--y", `${top * 100}%`);
    box.style.setProperty("--w", `${(r - l) * 100}%`);
    box.style.setProperty("--h", `${(b - top) * 100}%`);
    return box;
  });
  $("split-stage").replaceChildren(img, ...boxes);
  $("split-stage").hidden = false;
  const many = frames.length >= 2;
  $("split-go").disabled = !many;
  $("split-status").textContent = many
    ? t("Found {n}. The photo keeps frame 1; the others become virtual copies.", { n: plural(frames.length, "frame") })
    : t("Found only one frame. Try Half-frame pair, or give the number of frames.");
}

// The crop of one frame, as commands.
function splitCropCommands([l, top, r, b]) {
  const set = (name, value) => ({ cmd: "set_param", name, value });
  return [
    set("HasCrop", true),
    set("CropLeft", l),
    set("CropTop", top),
    set("CropRight", r),
    set("CropBottom", b),
    { cmd: "reset_param", name: "CropAngle" },
  ];
}

// Copies first, from the edit as it is, then the photo takes frame 1.
async function splitGo() {
  const [first, ...rest] = split.frames;
  if (!first || !rest.length || !ui.info) return;
  const path = ui.info.path;
  const ok = await withBusy($("split-go"), $("split-status"), async () => {
    await invoke("negative_split_copies", { crops: rest });
    if (!(await run(splitCropCommands(first), t("Split into frames"), { path }))) return;
    $("split-dialog").close();
    if (lib.dir) await loadLibrary(lib.dir);
    await loadFolder(path, true);
    status(t("Split into {n}", { n: plural(split.frames.length, "frame") }));
  });
  if (!ok) $("split-go").disabled = false;
}

function wireSplitFrames() {
  $("split-layout").addEventListener("change", () => splitFind());
  $("split-count").addEventListener("change", () => splitFind());
  $("split-go").addEventListener("click", () => splitGo());
  $("split-cancel").addEventListener("click", () => $("split-dialog").close());
  $("split-dialog").addEventListener("close", () => { split.seq++; });
}
