// SPDX-License-Identifier: GPL-3.0-or-later
// A theme's extra corner sizes and its own CSS: the Van Gogh theme rounds
// dialogs more than buttons, its CSS takes the caps off headers, and another
// theme takes both away again.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/theme-css.js photo.dng

await t.step("the photo opens", async () => {
  await t.until("the photo", () => ui.info, 60000);
});

await t.step("Van Gogh's radii and CSS apply, and leave with it", async () => {
  const themes = await invoke("looks");
  const find = (id) => themes.themes.find((x) => x.id === id);
  const vg = find("builtin:van-gogh");
  t.expect(vg?.usable, "the Van Gogh theme is usable");
  applyTheme(vg.data);
  const root = getComputedStyle(document.documentElement);
  t.expect(root.getPropertyValue("--radius-pop").trim() === "10px", "radius-pop set");
  t.expect($("theme-css")?.textContent.includes("text-transform: none"), "its CSS is in the page");
  const h2 = document.querySelector("h2");
  if (h2) t.expect(getComputedStyle(h2).textTransform === "none", "headers no longer in caps");
  applyTheme(find("builtin:dark").data);
  t.expect(!$("theme-css"), "the CSS left with the theme");
  t.expect(getComputedStyle(document.documentElement).getPropertyValue("--radius-pop").trim() === "", "radius-pop unset");
  applyTheme(find(ui.looks.active_theme)?.data ?? null);
});
