// SPDX-License-Identifier: GPL-3.0-or-later
// "Why these changes": after Auto or Match look, a small card over the
// photo's corner with a line for each setting that moved and the reason
// Rust worked out (`reasons` from auto_settings and match_look). Hovering a
// line lights its slider. Esc, × or the next edit closes it; Settings (or
// "Don't show again") turns it off, and the key action reopens the last one.
"use strict";

const EXPLAIN_PREF = "amb.explain";

const explain = { reasons: [], title: "", card: null };

// On unless turned off.
const explainWanted = () => store.text(EXPLAIN_PREF) !== "0";

// "Shadows +30", or "Temperature 5200" where the old value isn't known.
function explainHead(r) {
  const def = ui.controls.get(r.setting)?.def;
  const label = def ? t(def.label) : r.setting;
  const delta = Math.round((r.to - r.from) * 100) / 100;
  if (!delta) return `${label} ${Math.round(r.to * 100) / 100}`;
  return `${label} ${delta > 0 ? "+" : ""}${delta}`;
}

function explainClose() {
  if (!explain.card) return false;
  explain.card.remove();
  explain.card = null;
  return true;
}

// Called by setState: an edit after the card was shown closes it.
function explainStateChanged() {
  explainClose();
}

function explainDraw() {
  explainClose();
  const lines = explain.reasons.map((r) => {
    const line = el("div", { class: "explain-line" }, el("b", {}, explainHead(r)), `— ${r.why}`);
    line.addEventListener("mouseenter", () => {
      const row = teachRow(r.setting);
      if (row && row.offsetParent !== null) glow(row);
    });
    return line;
  });
  const head = el("div", { class: "explain-head" }, el("strong", {}, `${explain.title}: ${t("Why these changes")}`),
    el("button", { type: "button", class: "small", title: t("Close (Esc)"), onclick: explainClose }, "×"));
  const off = el("button", { type: "button", class: "small", onclick: () => { explainSet(false); explainClose(); } }, t("Don't show again"));
  explain.card = el("div", { class: "explain-card", id: "explain-card" }, head, ...lines, el("div", { class: "explain-foot" }, off));
  $("viewer").append(explain.card);
}

// The reasons of a change that was just made (shown after its state is in,
// so that state change doesn't close the card).
function explainShow(reasons, title) {
  if (!reasons?.length) return;
  explain.reasons = reasons;
  explain.title = title;
  if (!explainWanted()) return;
  explainDraw();
}

// The key action: the last card again, even when it is turned off.
function explainLast() {
  if (!explain.reasons.length) {
    toast(t("Nothing to explain yet: run Auto or Match look first."));
    return;
  }
  explainDraw();
}

function explainSet(on) {
  store.setText(EXPLAIN_PREF, on ? "1" : "0");
  const box = $("settings-explain");
  if (box) box.checked = on;
}

function wireExplain() {
  const box = $("settings-explain");
  box.checked = explainWanted();
  box.addEventListener("change", () => {
    explainSet(box.checked);
    if (!box.checked) explainClose();
  });
}
