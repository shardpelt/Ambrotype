// SPDX-License-Identifier: GPL-3.0-or-later
// A raw and the JPEG the camera saved with it: "Raw | JPEG" shows them side
// by side, an export is of the one clicked, and the open photo follows "JPEG
// if there is one". tools/ui-tests.sh makes the pair (.twin/twin.dng, .jpg).

await t.until("the photo", () => ui.info, 60000);
const home = ui.info.path;
const twinDir = `${dirOf(home)}${home.includes("\\") ? "\\" : "/"}.twin`;
const raw = `${twinDir}${home.includes("\\") ? "\\" : "/"}twin.dng`;
const jpeg = raw.replace(/dng$/, "jpg");
const tiles = () => [...$("library-view").querySelectorAll(".cull-tile")];
const tileOf = (path) => tiles().find((x) => x.dataset.path === path);

await t.step("JPEG if there is one: the open raw gives way to its JPEG, and back", async () => {
  if ($("strip-prefer-jpeg").checked) t.click("#strip-prefer-jpeg");
  await openPath(raw);
  await t.until("the strip", () => strip.current === raw, 30000);
  t.click("#strip-prefer-jpeg");
  await t.until("the JPEG open, so it is what exports", () => ui.info.path === jpeg && strip.current === jpeg, 60000);
  t.click("#strip-prefer-jpeg");
  await t.until("the raw open again", () => ui.info.path === raw && strip.current === raw, 60000);
});

await t.step("Raw | JPEG: both side by side, the raw as we develop it", async () => {
  const [button, middle] = [$("strip-pair"), document.querySelector(".strip-views")].map((x) => x.getBoundingClientRect());
  t.expect(button.left >= middle.right, "the button is clear of View and Slideshow");
  t.click("#strip-pair");
  await t.until("both pictures", () => tiles().length === 2 && tiles().every((x) => x.querySelector("img").naturalWidth), 60000);
  t.expect(cull.pair && tileOf(raw) && tileOf(jpeg), `the pair: ${tiles().map((x) => x.dataset.path)}`);
  const shown = tileOf(raw).querySelector("img").src;
  t.expect(shown === lib.urls.get(`${raw}|2048|true`), "the raw's own render, not the camera's picture inside it");
  t.expect(tileOf(raw).textContent.includes("Raw: twin.dng") && tileOf(jpeg).textContent.includes("JPEG: twin.jpg"), `the names: ${tiles().map((x) => x.textContent)}`);
});

await t.step("an export is of the one clicked", async () => {
  const exported = async () => {
    const was = exportFlow;
    let paths;
    exportFlow = (batch) => { paths = batch.paths; };
    try { await libraryExport(); } finally { exportFlow = was; }
    return paths.join();
  };
  tileOf(jpeg).click();
  t.expect(await exported() === jpeg, "the JPEG");
  tileOf(raw).click();
  t.expect(await exported() === raw, "the raw");
  cullArrow("ArrowRight");
  t.expect(cull.pair && cull.select === raw, "no other pair to step to");
});

await t.step("a photo without a twin says so and stays where it was", async () => {
  t.click("#lib-views [data-view=grid]");
  t.expect(!cull.pair, "the pair is over");
  await libraryOpen(home);
  await t.until("the first photo", () => ui.info.path === home, 60000);
  await cullComparePair();
  t.expect(!libraryOn() && document.body.textContent.includes(`No raw and JPEG pair for ${fileName(home)}`), "said, and still in the editor");
});
