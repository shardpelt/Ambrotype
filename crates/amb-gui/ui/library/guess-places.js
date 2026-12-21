// SPDX-License-Identifier: GPL-3.0-or-later
// Guess places (the Map view's bar; `amb place --guess`): photos without a
// place get one from the photos that have one, taken around the same time
// (a camera without GPS beside a phone that has it) or looking the same.
// Each guess is listed with why, ticked; nothing is written until you
// confirm. The guessing itself is amb_library::places.
"use strict";

// The guesses for `paths` (a function of its own so a UI test can stand in for the catalogue).
function guessFor(paths, within, offset) {
  return invoke("library_guess_places", { paths, within, offset });
}

// seq: each flow and each roll takes a number; only the latest answer counts, and closing the window ends them all.
const guess = { seq: 0 };

async function guessPlacesFlow() {
  const targets = selectedPhotos().length > 1 ? selectedPhotos() : lib.shown;
  if (!targets.some((p) => p.gps || p.camera_gps)) {
    return toast(t("None of these photos has a place to guess from. Place one first (drag it onto the map, or a GPX track)."), true);
  }
  const dlg = $("guess-dialog");
  const list = $("guess-list");
  let guesses = [];
  guess.seq++;
  const roll = async () => {
    $("guess-count").textContent = t("Guessing…");
    $("guess-ok").disabled = true;
    const mine = ++guess.seq;
    let found;
    try {
      found = await guessFor(targets.map((p) => p.path), Number($("guess-within").value) || 30, (Number($("guess-clock").value) || 0) * 60);
    } catch (e) {
      if (mine === guess.seq) lineError($("guess-count"), e);
      return;
    }
    if (mine !== guess.seq) return;
    guesses = found;
    const without = targets.filter((p) => !(p.gps || p.camera_gps)).length;
    $("guess-count").textContent = guesses.length
      ? t("{n} of the {without} without a place have a guess.", { n: guesses.length, without })
      : t("No guesses for the {without} without a place: none was taken near a placed one (try more minutes, or the clock), or looks the same.", { without });
    const guessRow = (g, i) => {
      const p = libPhoto(g.path);
      const row = el("label", { class: "guess-row" });
      const box = el("input", { type: "checkbox", checked: g.on !== false });
      box.dataset.i = String(i);
      box.addEventListener("change", () => { g.on = box.checked; });
      const img = el("img", { alt: "", loading: "lazy" });
      const url = p && cachedThumb(p);
      if (url) img.src = url;
      const text = el("span", { class: "guess-text" });
      text.append(el("b", {}, p?.name ?? fileName(g.path)), el("br"),
        document.createTextNode((g.by === "look" ? t("{coords} · by look: {why}", { coords: `${g.lat.toFixed(5)}, ${g.lon.toFixed(5)}`, why: g.why }) : t("{coords} · by time: {why}", { coords: `${g.lat.toFixed(5)}, ${g.lon.toFixed(5)}`, why: g.why }))));
      const change = el("button", { type: "button", class: "small", title: t("Put this one somewhere else: on a map, or by name") }, t("Change…"));
      change.addEventListener("click", async (e) => {
        e.preventDefault();
        const gps = await pickPlace([g.lat, g.lon], t("Where {name} was taken", { name: p?.name ?? fileName(g.path) }));
        if (!gps) return;
        [g.lat, g.lon] = gps.split(",").map(Number);
        g.by = "you";
        g.why = "chosen by you";
        box.checked = g.on = true;
        text.lastChild.textContent = t("{coords} · chosen by you", { coords: `${g.lat.toFixed(5)}, ${g.lon.toFixed(5)}` });
      });
      row.append(box, img, text, change);
      return row;
    };
    let shown = shownCap.groups;
    const draw = () => {
      list.replaceChildren(...guesses.slice(0, shown).map(guessRow));
      const hidden = guesses.length - shown;
      if (hidden <= 0) return;
      const more = el("button", { type: "button", class: "small" }, t("Show more ({n} more guesses)", { n: hidden }));
      more.addEventListener("click", () => {
        shown += shownCap.groups;
        draw();
      });
      list.append(more);
    };
    draw();
    $("guess-ok").disabled = !guesses.length;
  };
  $("guess-within").onchange = roll;
  $("guess-clock").onchange = roll;
  $("guess-all").onclick = () => {
    for (const g of guesses) g.on = true;
    list.querySelectorAll("input").forEach((b) => { b.checked = true; });
  };
  dlg.addEventListener("close", () => guess.seq++, { once: true }); // at once, so a reopened window is not hit later
  const asked = askDialog(dlg);
  await roll();
  const answer = await asked;
  // Its boxes keep the focus once closed, and would take the keys.
  if (dlg.contains(document.activeElement)) document.activeElement.blur();
  if (answer !== "ok") return;
  const chosen = guesses.filter((g) => g.on !== false);
  if (!chosen.length) return;
  try {
    // One write per photo: each has its own place.
    for (const g of chosen) takePlaces(await setInfo([g.path], { gps: `${g.lat.toFixed(6)},${g.lon.toFixed(6)}` }));
    toast(t("Placed {photos} by guess", { photos: plural(chosen.length, "photo") }));
    browse.map.fitted = false;
    if (browseOn()) renderBrowse();
  } catch (e) {
    showError(e);
  }
}
