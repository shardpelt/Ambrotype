// SPDX-License-Identifier: GPL-3.0-or-later
// The Keywords dialog (library → Organise ▾ → Keywords…): the keywords as a
// tree with counts, and rename, merge, move under another, synonyms and
// remove for the ticked rows. Synonyms also widen the library's search box
// (`kwtMatches`). The work is `amb_library::keywords`.
"use strict";

const kwt = {
  tree: [],               // the nodes from `keywords_tree`
  folded: new Set(),      // paths of nodes shown closed
  aliases: new Map(),     // lower-case path -> synonyms, for the search box
};

// Depth classes stop at this one; deeper rows indent no further.
const KWT_MAX_DEPTH = 6;

async function kwtOpen() {
  $("lib-organise-menu").open = false;
  $("keywords-dialog").showModal();
  await kwtRender();
}

// Read the catalogue's tree (after a change), then draw it.
async function kwtRender() {
  // Read the ticks before the hint replaces the rows that hold them.
  const ticked = new Set(kwtChecked());
  $("keywords-list").replaceChildren(el("p", { class: "hint" }, t("Reading the catalogue…")));
  kwt.tree = await invoke("keywords_tree").catch((e) => (showError(e), []));
  kwtDraw(ticked);
}

// Draw the cached tree (typing in the filter, folding): no catalogue read.
function kwtDraw(ticked = new Set(kwtChecked())) {
  const list = $("keywords-list");
  const filter = $("keywords-filter").value.trim().toLowerCase();
  const rows = [];
  const walk = (nodes, depth) => {
    for (const n of nodes) {
      // A filter shows the matches and the ways down to them, folds ignored.
      const shown = !filter || kwtHas(n, filter);
      if (!shown) continue;
      rows.push(kwtRow(n, depth, ticked.has(n.path), !!filter));
      if (n.children.length && (filter || !kwt.folded.has(n.path))) walk(n.children, depth + 1);
    }
  };
  walk(kwt.tree, 0);
  list.replaceChildren(...rows);
  if (!rows.length) list.replaceChildren(el("p", { class: "hint" }, kwt.tree.length ? t("No keyword matches.") : t("No keywords yet.")));
  kwtButtons();
}

// Whether a node, what is under it or a synonym has `text` in it.
function kwtHas(n, text) {
  return n.name.toLowerCase().includes(text) || n.synonyms.some((s) => s.toLowerCase().includes(text)) || n.children.some((c) => kwtHas(c, text));
}

function kwtRow(n, depth, checked, filtering) {
  const row = el("label", { class: `keyword-row kw-d${Math.min(depth, KWT_MAX_DEPTH)}`, "data-path": n.path });
  const fold = el("button", { type: "button", class: "kw-fold", title: t("Fold or unfold"), disabled: n.children.length && !filtering ? null : "" },
    n.children.length ? (kwt.folded.has(n.path) && !filtering ? "▸" : "▾") : "");
  fold.addEventListener("click", (ev) => {
    ev.preventDefault();
    if (kwt.folded.has(n.path)) kwt.folded.delete(n.path);
    else kwt.folded.add(n.path);
    kwtDraw();
  });
  const box = el("input", { type: "checkbox", value: n.path });
  box.checked = checked;
  box.addEventListener("change", kwtButtons);
  const name = el("span", { translate: "no" }, n.name);
  if (n.synonyms.length) name.append(el("span", { class: "hint", translate: "no" }, ` (${n.synonyms.join(", ")})`));
  row.append(fold, box, name, el("span", { class: "hint" }, n.count));
  return row;
}

const kwtChecked = () => [...$("keywords-list").querySelectorAll("input:checked")].map((b) => b.value);

// A node by its path, in the tree last read.
function kwtNode(path, nodes = kwt.tree) {
  for (const n of nodes) {
    if (n.path === path) return n;
    const inside = path.toLowerCase().startsWith(`${n.path.toLowerCase()}|`) ? kwtNode(path, n.children) : null;
    if (inside) return inside;
  }
  return null;
}

// Everything above the last part of a path.
const kwtParent = (path) => path.split("|").slice(0, -1).join("|");

function kwtButtons() {
  const n = kwtChecked().length;
  const sel = selectedPhotos().length;
  $("keywords-add").disabled = !n || !sel;
  $("keywords-add").textContent = sel ? t("Add to {n} selected", { n: sel }) : t("Add to the selection");
  $("keywords-rename").disabled = n === 0;
  $("keywords-rename").textContent = n > 1 ? t("Merge {n} into…", { n }) : t("Rename…");
  $("keywords-move").disabled = n !== 1;
  $("keywords-synonyms").disabled = n !== 1;
  $("keywords-remove").disabled = n === 0;
}

// Run a change on the library, then show what it did.
async function kwtRun(command, args, done) {
  try {
    const r = await invoke(command, args);
    status(done(r.changed));
    if (r.errors.length) showError(r.errors[0]);
    await kwtLoadAliases();
    await kwtRender();
    await reloadLibraryView();
    if (ui.info) loadInfo();
  } catch (e) {
    showError(e);
  }
}

async function kwtRename() {
  const from = kwtChecked();
  if (!from.length) return;
  const quoted = from.map((k) => `“${k.replaceAll("|", " > ")}”`).join(", ");
  const typed = await askName(from.length > 1 ? t("Merge keywords") : t("Rename keyword"),
    t("Every photo with {keywords} gets this keyword instead, in its sidecar. A name stays where it is; a path (Places > Europe) puts it there.", { keywords: quoted }),
    from.length > 1 ? from[0].replaceAll("|", " > ") : kwtNode(from[0])?.name ?? from[0]);
  if (!typed) return;
  // A name alone keeps the (first) keyword's parent.
  const separated = /[|>]/.test(typed);
  const to = separated ? typed : [kwtParent(from[0]), typed].filter(Boolean).join("|");
  await kwtRun("keywords_rename", { from, to }, (n) => t("Changed on {photos}", { photos: plural(n, "photo") }));
}

async function kwtMove() {
  const [path] = kwtChecked();
  if (!path) return;
  const under = await askName(t("Move keyword"),
    t("Put “{keyword}” and what is under it under this keyword (Places > Europe). Empty: at the top.", { keyword: path.replaceAll("|", " > ") }),
    kwtParent(path).replaceAll("|", " > "), true);
  if (under === null) return;
  await kwtRun("keywords_move", { path, under }, (n) => t("Moved on {photos}", { photos: plural(n, "photo") }));
}

async function kwtSynonyms() {
  const [path] = kwtChecked();
  if (!path) return;
  const words = await askName(t("Synonyms"),
    t("Other words that find “{keyword}” when typed in the search box, separated by commas. They stay in Ambrotype's settings, not in the photos.", { keyword: path.replaceAll("|", " > ") }),
    kwtNode(path)?.synonyms.join(", ") ?? "", true);
  if (words === null) return;
  try {
    await invoke("keywords_synonyms", { path, words: words.split(",").map((w) => w.trim()).filter(Boolean) });
    await kwtLoadAliases();
    await kwtRender();
  } catch (e) {
    showError(e);
  }
}

async function kwtRemove() {
  const paths = kwtChecked();
  if (!paths.length) return;
  const quoted = paths.map((k) => `“${k.replaceAll("|", " > ")}”`);
  if (!(await askYes(paths.length === 1
    ? t("Remove {keywords} and what is under it from every photo that has it?", { keywords: quoted[0] })
    : t("Remove {keywords} and what is under them from every photo that has them?", { keywords: quoted.join(", ") })))) {
    return;
  }
  await kwtRun("keywords_remove", { paths }, (n) => t("Removed on {photos}", { photos: plural(n, "photo") }));
}

async function kwtLoadAliases() {
  const all = await invoke("keywords_aliases").catch(() => ({}));
  kwt.aliases = new Map(Object.entries(all));
}

// The lower-case names of the keywords `text` is a synonym of: worked out once per
// search text (by `applyView`), not once per photo.
function kwtAliasNames(text) {
  const names = new Set();
  for (const [path, words] of kwt.aliases) {
    if (words.some((w) => w.toLowerCase().includes(text))) names.add(path.split("|").pop().toLowerCase());
  }
  return names;
}

// Whether the library search box's `text` (lower case) finds the photo: in
// its name, keywords, text, place, camera or lens, or a keyword it is a
// synonym of (`aliasNames`, from `kwtAliasNames(text)`).
function kwtMatches(p, text, aliasNames = kwtAliasNames(text)) {
  const fields = [p.name, ...p.keywords, p.title, p.caption, p.city, p.state, p.country, p.camera, p.lens];
  if (fields.some((f) => f?.toLowerCase().includes(text))) return true;
  return aliasNames.size > 0 && p.keywords.some((k) => aliasNames.has(k.toLowerCase()));
}

function wireKeywordTree() {
  $("lib-keyword-list").addEventListener("click", kwtOpen);
  $("keywords-filter").addEventListener("input", () => kwtDraw());
  $("keywords-rename").addEventListener("click", kwtRename);
  $("keywords-move").addEventListener("click", kwtMove);
  $("keywords-synonyms").addEventListener("click", kwtSynonyms);
  $("keywords-remove").addEventListener("click", kwtRemove);
  $("keywords-add").addEventListener("click", async () => {
    await libraryChange({ add_paths: kwtChecked() });
    await kwtRender();
  });
  $("keywords-close").addEventListener("click", () => $("keywords-dialog").close());
  kwtLoadAliases();
}
