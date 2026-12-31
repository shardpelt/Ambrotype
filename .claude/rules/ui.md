---
paths:
  - "**/crates/amb-gui/ui/**"
  - "**/crates/amb-gui/tests/ui/**"
---

# The UI

Section 5 of [docs/codestyle.md](../../docs/codestyle.md), which holds what every change needs.

## 5. The UI

Plain scripts in one shared scope, no build step. That only works with discipline:

- **One file per feature,** in its part's folder, starting with a comment that says what it holds. Its state is one object (`const clean = { … }`), not loose `let`s. Its functions carry the feature's name (`cleanMark`, not `mark`). **(test: top-level names are unique; no top-level `let`)**
- **It ends with one `wire…` function** that attaches its listeners. **(test: it is called)**
- **Use the helpers in `core.js`:** `$`, `invoke`, `el` (builds an element), `store` (saved values), `toast`, `showError`, `status`, `askYes`, `askDialog` (a dialog's answer; Escape is always empty), `lineError` (an error in a dialog's own line; it gives the line the class `line-error`, which the UI tests watch for text in, so route every error line through it; `showError` is the toast), `plural`, `setInfo` (rating, flag, label), `fileName`, `dirOf`, `svgNode` (one of our own SVG drawings as nodes), `setPicture` and `dropPicture` (show or clear an `img`, freeing the object URL it held). The older idioms they replace (`document.createElement(…)`, `Object.assign(document.createElement(…))`, `toast(String(e), true)`, `….textContent = String(e)`, `localStorage` directly, `innerHTML`) are counted, and every count is zero. **(test)** Don't name a local `el`: it hides the shared one. `el`'s attributes are attributes, not properties: `class`, not `className`; text as a child, not `textContent`; `"false"` as a string where the attribute must say false (`spellcheck`).
- **Shared parts, not copies:** a sideways row of photos is `photoRow` (`crates/amb-gui/ui/core/photo-row.js`); a map is `crates/amb-gui/ui/library/map-touch.js`; every zoom (the wheel, a trackpad pinch, Ctrl + wheel, two-finger scroll) comes through `wirePinchZoom` (`crates/amb-gui/ui/core/pinch.js`; `wheelScrolls` where a plain wheel should scroll, as in the library's grid), and Ctrl + / − / 0 are the `zoom-in`, `zoom-out` and `zoom-fit` key actions in every view. Zooming a picture in the library (the viewer, Loupe, Compare) is `makeZoom` (`crates/amb-gui/ui/library/viewer-zoom.js`). Loading pictures as they come near the view is `nearView` and `loadQueue` (`crates/amb-gui/ui/core/lazy.js`). A button that is off while its work runs is `withBusy` (`crates/amb-gui/ui/core/core.js`). Ctrl- and Shift-click selection over a list is `pickPath` (`core/core.js`). A change to a photo's info or edit reaches the views through `photoChanged` (`core/core.js`), never by calling a view's update. A second copy of a part that exists is a bug: use the part, or extend it. **(review; a test counts four of them: `new IntersectionObserver(` outside `lazy.js`, a sideways-scrolling rule other than `.photo-row`, a wheel listener outside `pinch.js`, and a `-progress` event emitted without `throttled`, and the counts may only fall)**
- **Words built in a script go through `t()`** (`t("Moved to the trash")`, `plural(n, "photo")`): the English text is the key, and nothing is added to a language file by hand ([docs/design/language.md](../../docs/design/language.md)). A data list's label is written `tKey("Square")` and shown with `t(item.label)`; a settings' word (from the registry) is shown with `t(c.label)` too. People's own words (file, preset, folder names) are never looked up: their element gets `translate="no"`. After adding one, run `python3 tools/lang-table.py`, which updates the table of words. **(test: the table is current)**
- **Every delete asks first** with `askYes` (files, saved presets, styles, sizes, templates…), so neither a slip nor an AI agent driving the editor deletes without a yes. **(test: `every_delete_asks_first`)**
- **Text from a file or a person** goes in with `textContent` or as a child of `el`, never through `innerHTML`.
- **Settings are drawn from the schema.** No range, default, step or label of a setting is typed into a script. **(review; a test for mask effects)**
- **Every action is a key action,** so search, the shortcut list and the menu all find it. The app teaches by showing: a feature nobody can stumble on is not finished.
- **Markup:** a dialog's ids start with its feature (`clean-dialog`, `clean-find`). No `style="…"`. **(test: ids are unique; no inline styles)**
- **CSS:** colours, radii and spacing come from the theme's variables (`var(--…)`), so every theme works. A rule that two dialogs need is written once, for a shared class.
- **Long work:** the Rust side emits `<feature>-progress` with `[done, total]`; the button is disabled while it runs; an error shows in the dialog, not only as a toast.
- **A new file** starts like the others:
  - `// SPDX-License-Identifier: GPL-3.0-or-later`;
  - two to four comment lines saying what it holds;
  - `"use strict";` **(test)**.
