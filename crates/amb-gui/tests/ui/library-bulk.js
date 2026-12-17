// SPDX-License-Identifier: GPL-3.0-or-later
// The library's keys, plans and bulk jobs under slow or failing answers
// (audit rows U3-13, U4-4 to U4-8, U4-10, U4-12): auto-advance with two
// quick keys, a plan answered out of order, templates asking before they go,
// "Show" in Check library, Reload in a Lightroom collection, stacking and
// rejecting in chunks that stop with a count, Paste settings with a failure,
// and the advice box of Insights.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/library-bulk.js photo.dng

const first = await t.until("the photo", () => ui.info?.path, 60000);
const realSetInfo = window.setInfo;
const realAsk = window.askYes;
const copies = [];
// Put back what a step replaced, whatever it did.
const restore = () => {
  window.setInfo = realSetInfo;
  window.askYes = realAsk;
};

await t.step("the library shows the photo and two virtual copies", async () => {
  await toggleLibrary(true);
  await t.until("the grid", () => libPhoto(first));
  for (let i = 0; i < 2; i++) copies.push(await invoke("create_virtual_copy", { path: first }));
  await reloadLibraryView();
  await t.until("the copies in the grid", () => copies.every((c) => libPhoto(c)));
});

await t.step("two quick rating keys with auto-advance land on two photos", async () => {
  store.setText("amb.autoAdvance", "1");
  const order = lib.shown.map((p) => p.path);
  select(order[0], "only");
  window.setInfo = async (...a) => (await t.sleep(300), realSetInfo(...a));
  // Both writes are sent at once (setInfo is called before either answers).
  rateKey(3);
  rateKey(4);
  restore();
  await t.until("both rated", () => libPhoto(order[0]).rating === 3 && libPhoto(order[1]).rating === 4);
  store.setText("amb.autoAdvance", "");
  await setInfo(order.slice(0, 2), { rating: 0 });
});

await t.step("a plan answered late does not replace a newer one", async () => {
  select(first, "only");
  await organiseFlow("rename");
  await t.until("the dialog", () => $("files-dialog").open);
  // The first plan is for 50,000 paths (slow), the second for one (fast): it
  // answers first, and the old one must not take its place afterwards.
  const one = org.paths;
  org.paths = Array.from({ length: 50000 }, () => first);
  $("files-template").value = "old-{seq}";
  const slow = planFiles();
  org.paths = one;
  $("files-template").value = "new-{seq}";
  await Promise.all([slow, planFiles()]);
  t.expect(org.plan.length === 1 && org.plan[0].to.endsWith("new-0001.dng"), `the newer plan stays: ${org.plan[0]?.to}`);
  t.expect(!$("files-go").disabled, "Rename is on for the plan shown");
  $("files-dialog").close();
});

await t.step("a metadata template asks before it is replaced or deleted", async () => {
  await metaTemplatesFlow();
  const f = $("meta-form").elements;
  const NAME = "ui-test-template";
  const mine = () => org.templates.find((x) => x.name === NAME);
  // The form clears after a save: fill it again each time.
  const save = (copyright, remove) => {
    f.name.value = NAME;
    f.copyright.value = copyright;
    return saveMetaTemplate(remove);
  };
  await save("one");
  t.expect(mine()?.copyright === "one", "a new name saves without a question");
  const asked = [];
  let answer = false;
  window.askYes = async (m) => (asked.push(m), answer);
  try {
    await save("two");
    t.expect(asked.length === 1 && mine().copyright === "one", "a no keeps the old template");
    await save("two", true);
    t.expect(asked.length === 2 && mine(), "a no keeps it from going");
    answer = true;
    await save("two");
    t.expect(mine().copyright === "two", "a yes replaces it");
    await save("two", true);
    t.expect(!mine(), "a yes deletes it");
  } finally {
    restore();
  }
  $("meta-dialog").close();
});

await t.step("Show in Check library brings the photo into view", async () => {
  const shown = [];
  const real = window.revealPhoto;
  window.revealPhoto = (...a) => shown.push(a);
  try {
    await safeShow(first);
  } finally {
    window.revealPhoto = real;
  }
  t.expect(shown.length === 1 && shown[0][0] === first && shown[0][1] === "center", "the grid scrolls to it");
});

await t.step("Reload in a Lightroom collection reloads it, and its grid has no folder tiles", async () => {
  const real = window.showLightroomCollection;
  const seen = [];
  window.showLightroomCollection = async (c, name) => seen.push([c.catalogue, name]);
  lib.lightroom = { catalogue: "/x/cat.lrcat", name: "Trip" };
  try {
    $("lib-reload").click();
  } finally {
    window.showLightroomCollection = real;
  }
  t.expect(seen.length === 1 && seen[0][1] === "Trip", "Reload shows the collection, not the old folder");
  lib.dirs = [{ path: "/x/old", name: "old" }];
  renderLibrary();
  t.expect(lib.dirs.length === 0, "the old folder's tiles are gone");
  lib.lightroom = null;
  await loadLibrary(dirOf(first));
  await t.until("the folder again", () => libPhoto(first));
});

await t.step("stacking stops at the first error, says how far it got, and shows progress", async () => {
  const messages = { toasts: [], status: [] };
  const realToast = window.toast;
  const realStatus = window.status;
  window.toast = (m, bad) => messages.toasts.push([m, bad]);
  window.status = (m) => messages.status.push(m);
  let calls = 0;
  window.setInfo = async () => (++calls === 5 ? Promise.reject("the drive is gone") : []);
  try {
    const items = [0, 1, 2, 3].map((i) => [[[`/x/${i}-a.dng`], [`/x/${i}-b.dng`]], `s${i}`]);
    const done = await stackGroups(items);
    t.expect(done === 2, `two groups done: ${done}`);
    t.expect(messages.toasts.length === 1 && messages.toasts[0][0] === "Stacked 2 of 4; stopped at the drive is gone", `one message: ${messages.toasts[0]?.[0]}`);
    messages.status.length = 0;
    calls = -1000;
    const many = Array.from({ length: 450 }, (_, i) => [[[`/x/${i}-a.dng`], [`/x/${i}-b.dng`]], `s${i}`]);
    t.expect(await stackGroups(many) === 450, "all 450 done");
    t.expect(messages.status.join("|") === "0 of 450|200 of 450|400 of 450", `progress every 200: ${messages.status.join("|")}`);
  } finally {
    window.toast = realToast;
    window.status = realStatus;
    restore();
  }
});

await t.step("Best, reject the rest asks first, and a failed chunk says how far it got", async () => {
  const [a, b] = [first, copies[0]];
  dupes.groups = [{ photos: [a, b] }];
  const asked = [];
  window.askYes = async (m) => (asked.push(m), false);
  try {
    await dupesReject([0]);
  } finally {
    restore();
  }
  t.expect(asked.length === 1 && asked[0].includes("1 photo") && !libPhoto(b).flag, `asked, and nothing flagged: ${asked[0]}`);
  const toasts = [];
  const realToast = window.toast;
  window.toast = (m) => toasts.push(m);
  let calls = 0;
  window.setInfo = async () => (++calls === 3 ? Promise.reject("no space") : []);
  try {
    const keep = Array.from({ length: 250 }, (_, i) => `/x/${i}.dng`);
    t.expect(!(await flagPickReject(keep, ["/x/r.dng"])), "false on a failure");
  } finally {
    window.toast = realToast;
    restore();
  }
  t.expect(toasts.length === 1 && toasts[0] === "Flagged 250 of 251; stopped at no space", `the count: ${toasts[0]}`);
});

await t.step("Paste settings does not mark a failed photo as changed", async () => {
  lib.copied = first;
  const gone = "/x/gone.dng";
  // A photo that is not on disk is in the grid and selected.
  lib.shown.push({ ...libPhoto(copies[1]), path: gone, name: "gone.dng" });
  select(copies[0], "only");
  lib.selected.add(gone);
  const changed = [];
  const listen = (e) => changed.push(e.detail.path);
  document.addEventListener("photo-changed", listen);
  try {
    const flow = libraryPasteSettings();
    await t.until("the dialog", () => $("paste-dialog").open);
    $("paste-dialog").querySelector('button[value="ok"]').click();
    await flow;
  } finally {
    document.removeEventListener("photo-changed", listen);
    lib.shown = lib.shown.filter((p) => p.path !== gone);
    lib.selected.delete(gone);
  }
  t.expect(changed.includes(copies[0]) && !changed.includes(gone), `changed: ${changed.join(", ")}`);
}, { expectError: /Pasted onto 1 photo; 1 failed/ });

await t.step("Insights fills the advice box drawn again while the answer is on its way", async () => {
  const photos = Array.from({ length: 3 }, (_, i) => ({ path: `/x/${i}.dng`, captured: null }));
  const [one, two] = [el("div"), el("div")];
  // Both start before the first answer: the second box must still get it.
  await Promise.all([insightNotes(photos, one), insightNotes(photos, two)]);
  t.expect(two.textContent && two.textContent === one.textContent, `the newer box has the advice or why not: ${two.textContent}`);
});

await t.step("clean up", async () => {
  restore();
  for (const c of copies) await invoke("delete_virtual_copy", { path: c });
  await reloadLibraryView();
});
