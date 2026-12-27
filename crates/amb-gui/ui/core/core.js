// SPDX-License-Identifier: GPL-3.0-or-later
// The editor's shared helpers, loaded before every other script: the
// backend (`invoke`), elements by id (`$`), the shared state (`ui`), notes
// (`toast`, `status`), questions (`askYes`), building elements (`el`) and
// paths (`fileName`, `folderName`, `dirOf`).
"use strict";

const tauri = window.__TAURI__;
const invoke = (cmd, args) => tauri.core.invoke(cmd, args);
const $ = (id) => document.getElementById(id);

const ui = {
  panels: [],            // editor schema
  defs: new Map(),       // setting name -> its control definition (from the schema)
  historyNames: new Map(), // setting name -> its name in History, where the label alone is ambiguous
  looks: null,           // layouts and themes (src/looks/), with the active ids
  layout: null,          // the active layout (layout.js renders it)
  histogram: null,       // the last histogram, redrawn when the theme or layout changes
  keybindings: {},       // shortcuts the user changed (keys.js has the defaults)
  controls: new Map(),   // name -> { def, input, number, label, select, check }
  settings: {},          // committed settings (from the Rust state)
  info: null,            // photo info
  overrides: {},         // values being dragged, not yet committed
  runChain: Promise.resolve(), // the last `run`, so edits reach Rust and the page in key order
  runWaiting: 0,         // `run`s not finished yet
  opening: 0,            // counts openPath calls: only the newest still to start is opened
  openChain: Promise.resolve(), // the last open
  wanted: null,          // the path asked for last, while it opens
  active: null,          // the setting whose slider is held (holdWhileDragging)
  before: false,
  // Before / after split with a draggable bar (split.js).
  split: false,
  hslTab: "Hue",
  // `uncropped`: the shown preview is the whole photo (what the crop tool draws on).
  preview: { inFlight: false, dirty: false, draft: false, url: null, uncropped: false, failed: [] },
  presets: [],
  zoom: { on: false, cx: 0.5, cy: 0.5, meta: null, pan: null },
  picking: false,
  clipping: false,
  curve: null,
  wheels: null,
  // Crop tool: `start` is the committed rectangle when the tool opened;
  // `aspect` the lock ("free", "original", "4:5", "size:<id>"), `swapped` its X.
  crop: { on: false, tool: null, start: null, enabled: false, aspect: "original", swapped: false, angleSign: 1 },
  sizes: [],             // size presets (built-in, then the user's)
  exportCropAspect: 1,
};

function toast(text, error = false) {
  const t = $("toast");
  t.textContent = text;
  t.classList.toggle("error", error);
  t.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => (t.hidden = true), error ? 6000 : 3000);
}

// The end of a "saved" message for effects that failed, so the file lacks
// them; empty without one. A message with it is shown as an error.
function notRendered(lines) {
  return lines.length ? `; ${t("not rendered: {parts}", { parts: lines.join(", ") })}` : "";
}

// Show `url` in `img` and free the object URL it showed before (a picture's memory
// is held until its URL is revoked).
function setPicture(img, url) {
  const old = img.src;
  img.src = url;
  if (old && old !== url && old.startsWith("blob:")) URL.revokeObjectURL(old);
}

// Free `img`'s object URL and empty it.
function dropPicture(img) {
  const old = img.src;
  img.removeAttribute("src");
  if (old?.startsWith("blob:")) URL.revokeObjectURL(old);
}

// An error from a command, as a red toast.
function showError(e) {
  toast(tError(String(e)), true);
}

// An error from a command, in a dialog's own status line. The one way an error reaches
// a line. It gives the line the class `line-error` (red), and the UI tests watch for
// text in that class, so they see it like a toast, whatever helper wrote it. The class
// goes when anything else is written into the line.
const lineWatch = new WeakMap();
function lineError(line, e) {
  lineWatch.get(line)?.disconnect();
  line.textContent = tError(String(e));
  line.classList.add("line-error");
  // Observing starts after our own write, so only a later one clears the class.
  const watch = new MutationObserver(() => {
    line.classList.remove("line-error");
    watch.disconnect();
  });
  watch.observe(line, { childList: true, characterData: true, subtree: true });
  lineWatch.set(line, watch);
}

// Run `fn` with `button` disabled; an error shows in `line` (the dialog's status line).
// Gives true when `fn` finished, false when it threw.
async function withBusy(button, line, fn) {
  button.disabled = true;
  try {
    await fn();
    return true;
  } catch (e) {
    lineError(line, e);
    return false;
  } finally {
    button.disabled = false;
  }
}

// Like withBusy (but the button stays live), for a job the editor can stop (editor command stop_job, `kind`): while `fn`
// runs the button says Stop, and a click ends the job instead of starting it again.
async function withStop(button, line, kind, fn) {
  const label = button.textContent;
  const stop = (e) => {
    e.stopImmediatePropagation();
    invoke("stop_job", { kind }).catch(() => {});
  };
  button.textContent = t("Stop");
  button.addEventListener("click", stop, true);
  try {
    await fn();
    return true;
  } catch (e) {
    lineError(line, e);
    return false;
  } finally {
    button.removeEventListener("click", stop, true);
    button.textContent = label;
  }
}

// The app's words (docs/design/language.md): the English text is the key.
// `t("Moved to the trash")` gives its translation in the chosen language, or
// the text itself; `{name}` takes `vars.name`. `t("Open##verb")` tells two
// meanings of one text apart: from `##` on is never shown. State: core/lang.js.
// What it gives is remembered, so a switch of language changes it on screen
// too, with the values `t` made in them (`t("{a}: {b}", { a: t("…") })`).
// The language's text for `text`, or null. Own keys only: "constructor" is a word, not a function.
function tLook(text) {
  return lang.texts && Object.hasOwn(lang.texts, text) ? lang.texts[text] : null;
}

// An error's words as they are: looked up whole, never cut at `##` (a path may hold it).
const tError = (text) => tLook(text) ?? text;

function t(text, vars) {
  let out = tLook(text) ?? text.split("##")[0];
  if (vars) out = out.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? vars[k] : m));
  langMade(out, () => t(text, vars && langAgainAll(vars)));
  return out;
}

// A text kept in a data list and shown later through `t(item.label)`:
// `tKey("Square")` puts it in the table and gives it back unchanged.
const tKey = (text) => text;

// "1 photo", "3 photos": `many` defaults to `one` + "s". Looked up as
// "{n} photo|{n} photos"; a language lists its forms split by "|", in the
// order zero, one, two, few, many, other, leaving out those it lacks.
function plural(n, one, many = `${one}s`) {
  const forms = tLook(`{n} ${one}|{n} ${many}`)?.split("|");
  const i = forms ? lang.plurals.indexOf(lang.rules.select(n)) : 0;
  const out = forms ? forms[Math.min(Math.max(i, 0), forms.length - 1)].replace("{n}", n) : `${n} ${n === 1 ? one : many}`;
  langMade(out, () => plural(n, one, many));
  return out;
}

// The status bar's text. With the bar hidden (Settings → General), a
// message shows briefly over the photo instead, unless it's `routine`
// (preview sizes and times).
function status(text, routine = false) {
  $("status").textContent = text;
  if (routine || !document.body.classList.contains("status-off") || !text) return;
  const note = $("status-note");
  note.textContent = text;
  note.hidden = false;
  clearTimeout(note.timer);
  note.timer = setTimeout(() => (note.hidden = true), 3500);
}

// Opens a <dialog> modally; resolves to its returnValue once closed. The value
// is reset first: Escape closes without setting one, and would repeat the last.
function askDialog(dlg) {
  dlg.returnValue = "";
  const closed = new Promise((resolve) => dlg.addEventListener("close", () => resolve(dlg.returnValue), { once: true }));
  dlg.showModal();
  return closed;
}

// Yes or no, in the system's own dialog. (The page's confirm() can't be used:
// the dialog plugin turns it into a call that fails.)
async function askYes(message) {
  // Counted, so a test can tell nothing asks at the first start.
  ui.asked = (ui.asked ?? 0) + 1;
  // An action an AI agent started (agent-control.js) says so: the person decides.
  if (typeof agent !== "undefined" && agent.running > 0) message = `${t("An AI agent asked for this.")}\n\n${message}`;
  try {
    return await window.__TAURI__.dialog.ask(message, { title: "Ambrotype", kind: "warning" });
  } catch (e) {
    showError(e);
    return false;
  }
}

// A photo by path in one step, not a scan: `index` ({}) keeps a Map of the
// `list` it was built from, rebuilt when the list is replaced or changes length.
function photoByPath(index, list, path) {
  if (index.of !== list || index.n !== list.length) {
    index.of = list;
    index.n = list.length;
    index.map = new Map();
    for (const p of list) if (!index.map.has(p.path)) index.map.set(p.path, p);
  }
  return index.map.get(path);
}

// A change to photos' info (rating, label, flag, keywords, …), sent one at
// a time in the order made: each answer carries the photos' whole info, so a
// slower answer landing after a newer one would show older values (two keys
// pressed quickly). Resolves to the changed photos' updates; a photo that
// couldn't be written shows its error and doesn't stop the others.
const infoQueue = { last: Promise.resolve() };
function setInfo(paths, change) {
  const write = infoQueue.last.then(async () => {
    const r = await invoke("library_set_info", { paths, change });
    if (r.errors.length) showError(r.errors[0]);
    return r.updates;
  });
  infoQueue.last = write.catch(() => {});
  return write;
}

// A photo's info or edit changed: every view that shows it (the library's
// grid and cull tiles, the filmstrip, the viewer) updates its own copy and
// cell. `changes` holds only the fields that changed; null means none.
function photoChanged(path, changes) {
  document.dispatchEvent(new CustomEvent("photo-changed", { detail: { path, changes } }));
  secondRefresh();
}

// Ctrl- and Shift-click selection over `order` (paths, as shown), on any
// { selected: Set, anchor } (the library's `lib`, the filmstrip's `strip`).
// how: "only" (a plain click), "toggle" (Ctrl/⌘), "range" (Shift: from the
// anchor, or from `from` when there is none, to `path`; the anchor stays).
// A range with no start in `order` acts as "only".
function pickPath(state, order, path, how = "only", from = null) {
  const start = order.indexOf(state.anchor ?? from);
  const end = order.indexOf(path);
  if (how === "range" && start >= 0 && end >= 0) {
    for (const p of order.slice(Math.min(start, end), Math.max(start, end) + 1)) state.selected.add(p);
    state.anchor ??= order[start];
    return;
  }
  if (how === "toggle") {
    if (state.selected.has(path)) state.selected.delete(path);
    else state.selected.add(path);
  } else state.selected = new Set([path]);
  state.anchor = path;
}

// The page's own storage (localStorage), which can be missing or full:
// reads give `fallback` when there's nothing or it can't be read, and
// failed writes are dropped. get/set store JSON; text/setText plain text.
const store = {
  get(key, fallback = null) {
    try {
      const text = localStorage.getItem(key);
      return text === null ? fallback : JSON.parse(text);
    } catch {
      return fallback;
    }
  },
  set(key, value) {
    try { localStorage.setItem(key, JSON.stringify(value)); } catch {}
  },
  text(key, fallback = null) {
    try { return localStorage.getItem(key) ?? fallback; } catch { return fallback; }
  },
  setText(key, text) {
    try { localStorage.setItem(key, text); } catch {}
  },
  remove(key) {
    try { localStorage.removeItem(key); } catch {}
  },
};

function el(tag, attrs = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "class") e.className = v;
    else if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (v === true) e.setAttribute(k, "");
    else if (v !== false && v != null) e.setAttribute(k, v);
  }
  for (const c of children) if (c != null) e.append(c);
  return e;
}

// One of our own drawings (an SVG written in a script) as nodes. Never for
// text from a file or a person: that goes in with `el` or `textContent`.
const svgNode = (markup) => document.createRange().createContextualFragment(markup);

const fileName = (p) => p.replace(/^.*[\\/]/, "");
const dirOf = (p) => p.replace(/[\\/][^\\/]*$/, "");
// A folder's own name, also when the path ends with a slash.
const folderName = (p) => p.split(/[\\/]/).filter(Boolean).pop();

// A scroll bar shows for a moment while its box scrolls (style.css), also
// with the wheel when the pointer isn't over the bar's box any more.
const scrollTimers = new WeakMap();
document.addEventListener("scroll", (e) => {
  const box = e.target === document ? document.documentElement : e.target;
  if (!(box instanceof Element)) return;
  box.classList.add("scrolling");
  clearTimeout(scrollTimers.get(box));
  scrollTimers.set(box, setTimeout(() => box.classList.remove("scrolling"), 800));
}, { capture: true, passive: true });
