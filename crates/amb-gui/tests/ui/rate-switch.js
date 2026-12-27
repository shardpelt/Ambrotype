// SPDX-License-Identifier: GPL-3.0-or-later
// A rating, label or flag pressed before the next photo's info is here lands on
// that photo, not on nothing (Z1-274).
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/rate-switch.js photo.dng
// (with a second photo: amb testimage ramp more/other.dng, next to it)

const a = await t.until("the photo", () => ui.info?.path, 60000);
const b = a.replace(/[^/]+$/, "more/other.dng");

async function open(path) {
  await openPath(path);
  await t.until("opened", () => ui.info?.path === path, 60000);
}

await t.step("rating, label and flag pressed while the panel still shows A reach B", async () => {
  await open(a);
  setRating(1);
  setLabel("Red");
  await infoQueue.last;
  const core = tauri.core;
  let release = null;
  tauri.core = { ...core, invoke: (c, args) => (c === "photo_info" ? new Promise((r) => (release = r)).then(() => core.invoke(c, args)) : core.invoke(c, args)) };
  try {
    const opened = openPath(b);
    await t.until("B open, its info on the way", () => ui.info?.path === b && release, 60000);
    setRating(3);
    setLabel("Red"); // B has none: the same label as A's must not clear it
    setFlag("pick");
    await opened;
    release();
    await infoQueue.last;
  } finally { tauri.core = core; }
  await t.sleep(200);
  const got = (await invoke("photo_info")).info;
  t.expect(got.rating === 3 && got.label === "Red" && got.flag === "pick", `B: ${got.rating} ${got.label} ${got.flag}`);
  await t.until("the panel shows it", () => infoState.path === b && infoState.info.rating === 3);
  await open(a);
  const was = (await invoke("photo_info")).info;
  t.expect(was.rating === 1 && was.label === "Red" && !was.flag, `A: ${was.rating} ${was.label} ${was.flag}`);
});

await t.step("the photo is put back", async () => {
  for (const path of [a, b]) {
    await open(path);
    await setInfo([path], { rating: 0, label: "", flag: "" });
  }
});
