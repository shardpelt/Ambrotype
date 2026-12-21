// SPDX-License-Identifier: GPL-3.0-or-later
// The app's words (core/lang.js, docs/design/language.md): `t` and `plural` in
// English, and the made-up language `zz`, which marks every text that went
// through the table. The texts on screen without the marks are not through yet;
// that count may only fall (UNMARKED_LIMIT: lower it when you wrap texts).
// It is measured after the scripts before this one, in CI's order (panels
// they opened count); people's own words never count. The one left is the
// monitor note, a sentence from Rust (step 3 of the design).
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/language.js photo.dng

// The test's own `t` hides the app's, so the app's is `tr` here.
const tr = window.t;
const UNMARKED_LIMIT = 1;

await t.step("t and plural give English with no language", async () => {
  t.expect(lang.code === "en" && lang.texts === null, "English to start");
  t.expect(tr("Moved to the trash") === "Moved to the trash", "the text itself");
  t.expect(tr("Copied as “{name}”", { name: "a" }) === "Copied as “a”", "variables go in");
  t.expect(tr("Open##verb") === "Open", "the hint after ## is left off");
  t.expect(plural(1, "photo") === "1 photo" && plural(3, "photo") === "3 photos", "plural");
});

await t.step("zz marks the markup, t and plural", async () => {
  const before = document.querySelector("#btn-open").title;
  await langSet("zz");
  t.expect(lang.code === "zz", "zz is on");
  t.expect(tr("Open a photo").startsWith("⟦") === (lang.texts["Open a photo"] !== undefined), "t marks what is in the table");
  const title = document.querySelector("#btn-open").title;
  t.expect(!before || title.startsWith("⟦") || title === before, `a title is marked or not in the table: ${title}`);
  t.expect(plural(3, "photo") === "⟦3 photos⟧" && plural(1, "photo") === "⟦1 photo⟧", `each plural form is marked: ${plural(3, "photo")}`);
  const left = langUnmarked();
  console.log(`texts not through the table yet: ${left.length}`);
  t.expect(left.length <= UNMARKED_LIMIT, `${left.length} texts on screen are not through the table (limit ${UNMARKED_LIMIT}): ${left.slice(0, 5).join(" | ")}`);
});

await t.step("a text a script built switches language too", async () => {
  // The title holds a text t made: it is made again too.
  const title = tr("{text} ({keys})", { text: tr("All {n}", { n: 3 }), keys: "Ctrl+A" });
  const chip = el("button", { title }, tr("All {n}", { n: 3 }));
  // A tooltip of several lines, one of them not the app's words.
  const lines = el("span", { title: [tr("All {n}", { n: 3 }), "IMG_1.dng"].join("\n") });
  document.body.append(chip, lines);
  await langSet("zz");
  t.expect(lines.title === "⟦All 3⟧\nIMG_1.dng", `each line of a tooltip: ${lines.title}`);
  t.expect(chip.textContent === "⟦All 3⟧" && chip.title === "⟦⟦All 3⟧ (Ctrl+A)⟧", `made again in zz: ${chip.textContent} / ${chip.title}`);
  await langSet("en");
  t.expect(chip.textContent === "All 3" && chip.title === "All 3 (Ctrl+A)", `and back in English: ${chip.textContent} / ${chip.title}`);
  t.expect(lines.title === "All 3\nIMG_1.dng", `and back: ${lines.title}`);
  chip.remove();
  lines.remove();
  await langSet("zz");
});

// Z1-29: the panels are drawn again whenever the photo's state comes in; when
// that fell in the test language, these lines kept its marks in English.
await t.step("an empty list's line drawn in another language comes back to English", async () => {
  await t.until("the photo's state", () => ui.state, 60000);
  const list = el("ul");
  document.body.append(list);
  list.dataset.suggest = "spots";
  emptyTip(list, tr("No edits yet"));
  t.expect(list.textContent === "⟦No edits yet⟧⟦Try: spots⟧", `drawn in zz: ${list.textContent}`);
  await langSet("en");
  t.expect(list.textContent === "No edits yetTry: spots", `and back in English: ${list.textContent}`);
  list.replaceChildren();
  emptyTip(list, tr("No edits yet"));
  t.expect(list.textContent === "No edits yetTry: spots", `drawn again: ${list.textContent}`);
  list.remove();
  // A box's hint, first asked for in another language: its own, and one a
  // script puts over what the language showed.
  const box = el("input", { placeholder: "Search" });
  document.body.append(box);
  await langSet("zz");
  boxTip(box);
  t.expect(box.dataset.plain === "Search", `its English is kept: ${box.dataset.plain}`);
  box.placeholder = tr("{text}… try “{feature}”", { text: tr("Search"), feature: "spots" });
  await langSet("en");
  t.expect(box.placeholder === "Search… try “spots”", `the box's hint in English: ${box.placeholder}`);
  box.remove();
  await langSet("zz");
});

await t.step("English again: the markup too", async () => {
  await langSet("en");
  t.expect(lang.texts === null && tr("Hello") === "Hello", "back to English");
  t.expect(langUnmarked().length > 0, "there is text on screen");
  // Named, with its place: a script that builds a text while `zz` is on can leave one now and then.
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const marked = [];
  while (walk.nextNode()) {
    const n = walk.currentNode;
    if (n.nodeValue.includes("⟦")) marked.push(`${n.parentElement.closest("[id]")?.id}: ${n.nodeValue.trim()}`);
  }
  t.expect(!marked.length, `no marked text left on screen: ${marked.join(" | ")}`);
  const titled = [...document.querySelectorAll("[title]")].filter((e) => e.title.includes("⟦"));
  t.expect(!titled.length, `no marked title left: ${titled.map((e) => `${e.closest("[id]")?.id}: ${e.title}`).join(" | ")}`);
});
