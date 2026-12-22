// SPDX-License-Identifier: GPL-3.0-or-later
// Library → Organise: rename the open photo (it reopens under its new
// name), undo, and the duplicates, keywords and missing-photo dialogs.
// Clean up, Connect an AI app and AI Denoise have their own scripts.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/organise.js photo.dng

const first = await t.until("the photo", () => ui.info?.path, 60000);

await t.step("the library shows the photo", async () => {
  await toggleLibrary(true);
  await t.until("the grid", () => libPhoto(first));
  select(first, "only");
});

await t.step("a folder that can't be read is told, and the others still show", async () => {
  const dir = lib.dir;
  $("toast").hidden = true;
  await loadLibrary(dir, ["/no-such-folder"]);
  await t.until("the message", () => !$("toast").hidden && $("toast").textContent.includes("no-such-folder"));
  t.expect(libPhoto(first), "the other folder's photos");
  await loadLibrary(dir, []);
  $("toast").hidden = true;
}, { expectError: /no-such-folder/ });

await t.step("Rename shows the new name and reopens the photo, Undo puts the name back", async () => {
  t.click("#lib-organise-menu summary");
  t.click("#lib-rename");
  await t.until("the dialog", () => $("files-dialog").open);
  $("files-template").value = "renamed-{seq}";
  await planFiles();
  t.expect(org.plan.length === 1 && org.plan[0].to.endsWith("renamed-0001.dng"), "the new name in the plan");
  t.click("#files-go");
  await t.until("the open photo renamed", () => ui.info?.path.endsWith("renamed-0001.dng"));
  await undoMove();
  await t.until("the old name", () => ui.info?.path === first);
}, {
  // A failure between rename and undo must not leave the next steps on the new name.
  cleanup: async () => {
    if (ui.info?.path.endsWith("renamed-0001.dng")) {
      await undoMove();
      await t.until("the old name back", () => ui.info?.path === first);
    }
  },
});

let dragSaved = null;
await t.step("dragging a photo onto a folder moves it, Undo brings it back", async () => {
  select(first, "only");
  const dir = first.replace(/[\\/][^\\/]*$/, "");
  const dest = `${dir}/more`;
  // The panel lists the library folders, not a folder opened alone: show these.
  const saved = dragSaved = { roots: tree.roots, folders: tree.folders, open: new Set(tree.open) };
  tree.roots = [{ path: dir, offline: false }];
  tree.folders = [{ folder: dest, photos: 1 }];
  tree.open = new Set([dir]);
  renderFolderTree();
  const row = await t.until("the more folder row", () => [...$("tree-list").querySelectorAll(".tree-row")].find((r) => r.dataset.path === dest));
  const data = new DataTransfer();
  data.setData("text/x-amb-photo", first);
  const over = new DragEvent("dragover", { dataTransfer: data, bubbles: true, cancelable: true });
  row.dispatchEvent(over);
  t.expect(over.defaultPrevented && row.classList.contains("drop-target"), "the row accepts the photo");
  row.dispatchEvent(new DragEvent("drop", { dataTransfer: data, bubbles: true, cancelable: true }));
  await t.until("the photo in more", () => ui.info?.path === `${dest}/test.dng` && !libPhoto(first));
  t.expect(!row.classList.contains("drop-target"), "the highlight gone");
  t.expect(org.last?.length >= 1 && org.last.every(([, to]) => to.startsWith(dest)) && !$("lib-undo-move").hidden, "every file of the photo moved, Undo offered");
  await undoMove();
  await t.until("the photo back", () => ui.info?.path === first && libPhoto(first));
  Object.assign(tree, saved);
  renderFolderTree();
}, {
  // A failure after the move must not leave test.dng in more/ for the next steps and scripts.
  cleanup: async () => {
    if (ui.info?.path !== first && org.last?.length && !$("lib-undo-move").hidden) {
      await undoMove();
      await t.until("the photo back", () => ui.info?.path === first && libPhoto(first));
    }
    if (dragSaved) { Object.assign(tree, dragSaved); renderFolderTree(); }
  },
});

await t.step("Trash with a refused path still moves the rest and reloads the grid", async () => {
  // A virtual copy is the throwaway: the shared test photo is never trashed.
  const copy = await invoke("create_virtual_copy", { path: first });
  await reloadLibraryView();
  await t.until("the copy in the grid", () => libPhoto(copy));
  const dir = first.replace(/[\\/][^\\/]*$/, "");
  const real = window.askYes;
  window.askYes = async () => true;
  try {
    t.expect(await trashPhotos([copy, `${dir}/not-a-photo.txt`]), "the call went through");
  } finally {
    window.askYes = real;
  }
  await t.until("the copy gone from the grid", () => !libPhoto(copy));
  t.expect(libPhoto(first), "the test photo stays");
}, { expectError: /file not moved to the trash/ });

await t.step("one photo has no duplicates", async () => {
  t.click("#lib-duplicates");
  t.click("#dupes-find");
  await t.until("an answer", () => $("dupes-status").textContent.startsWith("Nothing"), 60000);
  $("dupes-dialog").close();
});

await t.step("Keywords and Find missing photos open", async () => {
  t.click("#lib-keyword-list");
  await t.until("the keyword list", () => $("keywords-dialog").open && !$("keywords-list").textContent.includes("Reading"));
  $("keywords-dialog").close();
  t.click("#lib-missing");
  await t.until("the answer", () => $("missing-status").textContent && !$("missing-status").textContent.startsWith("Looking"));
  t.log($("missing-status").textContent);
  $("missing-dialog").close();
});

await t.step("recent keywords add to the selection in one click", async () => {
  select(first, "only");
  await libraryChange({ add_keywords: ["ui-test"] });
  await libraryChange({ remove_keywords: ["ui-test"] });
  const chip = await t.until("the recent chip", () => [...document.querySelectorAll("#lib-tag-recent .tag-recent")].find((b) => b.textContent === "+ ui-test"));
  chip.click();
  await t.until("the keyword back", () => libPhoto(first).keywords.includes("ui-test"));
  t.click("#lib-keyword-list");
  await t.until("the list", () => [...document.querySelectorAll("#keywords-list input")].some((b) => b.value === "ui-test"));
  $("keywords-dialog").close();
  await libraryChange({ remove_keywords: ["ui-test"] });
});

await t.step("keywords show as a tree, and renaming a parent renames its children", async () => {
  select(first, "only");
  await libraryChange({ add_keywords: ["ui-a > ui-b > ui-c"] });
  await t.until("the path on the photo", () => libPhoto(first).keywords.includes("ui-c"));
  t.click("#lib-keyword-list");
  const row = (path) => document.querySelector(`#keywords-list .keyword-row[data-path="${path}"]`);
  await t.until("the nested keyword", () => row("ui-a|ui-b|ui-c"));
  t.expect(row("ui-a|ui-b|ui-c").className.includes("kw-d2"), "the third level indented");
  // Folding hides what is under it.
  row("ui-a").querySelector(".kw-fold").click();
  await t.until("folded", () => row("ui-a") && !row("ui-a|ui-b"));
  row("ui-a").querySelector(".kw-fold").click();
  await t.until("unfolded", () => row("ui-a|ui-b"));
  await invoke("keywords_rename", { from: ["ui-a|ui-b"], to: "ui-a|ui-x" });
  await kwtRender();
  t.expect(row("ui-a|ui-x|ui-c") && !row("ui-a|ui-b"), "the child under the new name");
  await invoke("keywords_synonyms", { path: "ui-a|ui-x|ui-c", words: ["ui-alias"] });
  await kwtLoadAliases();
  t.expect(kwtMatches(libPhoto(first), "ui-alias"), "a synonym finds the photo");
  await invoke("keywords_remove", { paths: ["ui-a"] });
  await invoke("keywords_synonyms", { path: "ui-a|ui-x|ui-c", words: [] });
  await kwtLoadAliases();
  $("keywords-dialog").close();
  await reloadLibraryView();
});

await t.step("the top bar hides and comes back at the top edge", async () => {
  const bar = document.querySelector(".topbar");
  t.key("Ctrl+Shift+T");
  await t.until("hidden", () => bar.getBoundingClientRect().bottom <= 1);
  $("topbar-edge").dispatchEvent(new MouseEvent("mouseenter"));
  await t.until("shown while pointed at", () => bar.getBoundingClientRect().top >= 0);
  t.key("Ctrl+Shift+T");
  await t.until("back", () => !document.body.classList.contains("topbar-off"));
  t.expect($("settings-topbar").checked, "Settings to say it shows");
});

await t.step("Settings has the two background boxes, on, and they persist", async () => {
  const idx = $("settings-auto-index"), pre = $("settings-prefetch");
  await t.until("the boxes loaded", () => idx.checked && pre.checked);
  idx.checked = false;
  idx.dispatchEvent(new Event("change"));
  await t.until("saved off", async () => !(await invoke("library_background")).auto_index);
  t.expect((await invoke("library_background")).prefetch_thumbnails, "the other stays on");
  idx.checked = true;
  idx.dispatchEvent(new Event("change"));
  await t.until("saved on", async () => (await invoke("library_background")).auto_index);
});

// Review 5 (U4-9): kwtRender emptied the list before it read the ticks, so a
// change (Add to the selection, Synonyms…) unticked every keyword.
await t.step("a ticked keyword stays ticked when the list is read again", async () => {
  select(first, "only");
  await libraryChange({ add_keywords: ["ui-tick"] });
  t.click("#lib-keyword-list");
  const box = () => document.querySelector('#keywords-list input[value="ui-tick"]');
  await t.until("the keyword", () => box());
  box().checked = true;
  await kwtRender();
  t.expect(box()?.checked, "still ticked after the list is read again");
}, {
  cleanup: async () => {
    $("keywords-dialog").close();
    await libraryChange({ remove_keywords: ["ui-tick"] });
  },
});
