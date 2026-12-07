# Lightroom Classic's interface, and what it has that we don't

Dated 2026-12-07. Lightroom Classic 16.0.1 on Windows, walked through during the trial ([lightroom-trial-plan.md](../lightroom-trial-plan.md)): its seven modules, its menus in Library and Develop, and the two shortcut lists it shows itself (Help → Module Shortcuts). Only synthetic test photos were on screen.

How to read it:

- It is written in our own words. Names of panels, menu items and keys are Lightroom's, because that is what a person coming from it will look for. No screenshot, icon or text of Adobe's is kept.
- "Ours" was checked by searching [FEATURES.md](../FEATURES.md), [GAPS.md](../GAPS.md), [ROADMAP.md](../ROADMAP.md) and the editor's scripts for the feature's name. "Not found" means that search found nothing, not that someone tried the editor.
- Seen and not seen: where a column ran past the screen (Library's Publish Services, the lower panels of Book, Slideshow, Print and Web), and for solo mode and the slider keys in section 4's last row, the text is from memory of earlier versions.
- Why: the owner likes how clean and quick it feels while holding so much, and wants a layout and theme in its manner later, and its keys as a choice. Sections 6 and 7 say what those would need.

## 1. The frame

Every module uses the same frame, so learning one teaches the rest.

| Where | What is there |
|---|---|
| Top | The menu bar. Under it a thin band: the owner's name on the left (the identity plate), the seven module names on the right as plain words, the current one brighter. |
| Left column | Panels for where things come from: a small picture of the photo, then sources and saved things (folders, collections, presets, templates). |
| Right column | Panels for what you do to the selection: histogram, then settings. |
| Centre | The photo or the grid, on mid grey. A one-line toolbar sits under it, a one-line filter bar above it in Library. |
| Bottom | The filmstrip, with one line above it: second-window buttons, grid, back and forward, the source's path with counts ("Folder: name, 3 photos, 1 selected, file name") as a menu of recent sources, and a filter on the right. |
| Feet of the columns | Two wide buttons that never move: Import and Export (Library, left), Copy and Paste (Develop, left), Sync or Previous, and Reset (right). |

Each of the four edges folds away with a click on the small triangle in its middle, or with Tab (both sides) and Shift+Tab (all four).

What makes it feel calm:

- **A panel is one line until opened.** A panel's header is a word and a triangle: right-aligned in the right column, left-aligned in the left, so the eye runs down one edge. Develop shows ten words, not a hundred sliders.
- **One stack, one scroll.** No tabs inside a column. Solo mode (from a header's menu) keeps one panel open at a time.
- **A control is a dim label, a thin line and a number.** No box round a slider, no icon per slider. The number is at the right edge and is typed into in place. Sub-headings inside a panel are a dim centred word.
- **Greys only.** No accent colour to speak of: the active thing is brighter text. What is off is dimmer, not hidden, so nothing jumps.
- **Tools open in place.** Crop, Remove, Red Eye and Masking are a strip of small icons under the histogram; choosing one opens its options there and pushes the panels down. Only the Masks list floats.
- **Each panel has an eye on its header** (Develop) that turns its whole effect off and on.
- **The screen holds the frequent things; the menus hold everything.** Each module brings its own menus (section 3).
- **Single letters do the common things** (section 4), and hovering a preset shows it on the photo before a click.

## 2. The modules

**Library.**
- Left: Navigator (with Fit, 100 % and a zoom menu), Catalog (All Photographs, All Synced Photographs, Quick Collection, Previous Import), Folders (per drive, with free space and a filter box), Collections (with a filter box and smart collections), Publish Services.
- Right: Histogram (with the photo's ISO, focal length, aperture and shutter under it), Assisted Culling, Assisted Culling Info, Quick Develop, Keywording, Keyword List, Metadata (a menu of field sets, and "Target Photo" or "Selected Photos").
- Centre: the filter bar (Text, Attribute, Metadata, None, and saved filters) over the grid.
- Toolbar: Grid, Loupe, Compare, Survey and People buttons, the painter (a spray can that puts a keyword, label, rating, flag, settings or rotation on every photo it is dragged over), the sort order, the thumbnail size.
- Quick Develop: a saved preset, the white balance and Auto, then pairs of step buttons (a small and a large step down and up) for Exposure, Clarity and Vibrance and more, which add to each selected photo's own value.
- Assisted Culling (new in this version): tick what makes a keeper (subject in focus, with a sharpness slider; eyes in focus; eyes open) and what makes a reject (exposure problems, misfires, documents), review Selects, Rejects or All, then Auto-Stack and Apply Batch Actions. The Info panel shows the photo's scores.

**Develop.**
- Left: Navigator, Presets (with an Amount slider for the applied one, groups that fold), Snapshots, History, Collections.
- Right: Histogram or Vectorscope, the tool strip (Edit, Crop, Remove, Red Eye, Masking), then Basic, Tone Curve (with a Refine Saturation slider and a Point Curve menu), Color Mixer, Color Grading, Detail, Lens Corrections, Transform (six Upright buttons, seven sliders, Constrain Crop), Lens Blur, Effects (Post-Crop Vignetting, Grain, Glow), Calibration.
- Toolbar: the view (one photo, Reference, Before and After in four arrangements), Soft Proofing, Focus Points (the camera's focus points over the photo).

**Map.** A map with a location filter (Visible On Map, Tagged, Untagged), a search box, a map style menu, a key to the pin colours. Left: Saved Locations, Collections. Right: the location fields of the metadata.

**Book.** Pages as spreads; Book Settings (a printing service, PDF or JPEG; size, cover, paper), Auto Layout from a preset, Page (numbers, add a page), Guides, and further panels for cells, text, type and background. Exports a PDF or sends the book to the printing service.

**Slideshow.** One slide with its guides; Template Browser on the left; Options (zoom to fill, stroke border, cast shadow), Layout (margins), Overlays (identity plate, watermark, rating stars, text), then backdrop, titles, music and playback. Exports a PDF or a video.

**Print.** The page with rulers; Layout Style (one photo or a contact sheet, a picture package, a custom package), Image Settings, Layout (margins, rows and columns, cell size), Guides, Page (identity plate, watermark, page info), Print Job (to a printer or to a JPEG, resolution, sharpening, colour management).

**Web.** A gallery as it will look; four gallery styles with templates, Site Info, Color Palette, Appearance, Image Info, Output Settings, Upload Settings. Exports a folder or uploads by FTP.

## 3. The menus

File, Edit, Window and Help are in every module; the ones between change.

- **File:** new, open, recent, optimise and rename a catalogue; import photos, import from another catalogue; tethered capture; auto import from a watched folder; import profiles and presets; export, export with the previous settings, export with a preset, export as a catalogue; email photos; the plug-in manager and plug-in extras; the Quick Collection (show, save, clear, set as target); library filters; print.
- **Edit:** undo, redo; select all, none, invert, only the active photo, deselect the active photo, the flagged ones; select by flag, rating or colour label; preferences, catalogue settings, identity plate, watermarks.
- **Library** (Library): new collection, smart collection, set and folder; find; Assisted Culling; filters (on or off, by preset, flag, rating, label, kind, metadata); show photos in subfolders; refine photos; rename; convert to DNG; flat-field correction; find all missing photos; validate DNG files; synchronise folder; find faces again; previews (build standard, 1:1, smart; discard); find previous process photos; previous and next selected photo.
- **Photo:** add to the Quick Collection; open in Loupe; show in Explorer; go to its folder; lock to the second monitor; open in Reference view; edit in another app; photo merge (HDR, panorama, HDR panorama); Enhance; stacking; people; virtual copies; rotate and flip; flag, rating, colour label; auto advance; keywords; clear history; develop settings; remove from the catalogue, delete rejected photos.
- **Metadata** (Library): a keyword shortcut and painting; keyword sets and colour label sets; copy, paste and sync metadata; auto sync; metadata presets; edit the capture time and put it back; save metadata to the file, read it from the file; update a DNG's preview; import, export and purge keywords.
- **View** (Library): toolbar and filter bar; zoom; grid size; sort; Grid, Loupe, Compare, Survey, People, Duplicates; straight to a Develop tool (crop, spot removal, masking, white balance, guided upright); view options, grid style, loupe info, loupe overlay (grid, guides, a layout image); mirror image mode.
- **Develop** (Develop): new snapshot, new preset, clear history, previous and next photo.
- **Settings** (Develop): reset; update to the current process version, choose a process version; proof; copy, paste, paste from previous; sync settings, copies and snapshots; match total exposures; update AI settings; delete empty masks; auto sync; auto white balance, auto settings, black and white, HDR edit mode; reset crop, crop as shot, constrain aspect, crop to the same aspect, rotate the crop's aspect; copy settings between Before and After, swap them.
- **Tools** (Develop): crop, red eye, remove and its options; masking, a new mask of each kind (subject, sky, background, people, landscape, objects; brush, linear, radial; colour, luminance and depth range), add to, subtract from or intersect a mask; guided upright; the white balance, fringe colour and point colour pickers; target adjustment; overlays for tools, the crop guide and masks.
- **View** (Develop): toolbar; zoom; Loupe, Reference view, Before and After; soft proofing; clipping; loupe info and overlay; view options; straight to a Library view.
- **Window:** impromptu slideshow; panels (which are shown); screen mode; lights out; secondary display; back and forward; the seven modules; back to the previous module.
- **Help:** what's new, help, a tutorial, tips per module, the module's shortcuts, account, updates, system info.
- **Preferences** has nine tabs: General, Presets, External Editing, File Handling, Interface, Performance, Lightroom Sync, Display, Network.

## 4. Its keys, beside ours

From its own shortcut lists and menus (Windows; Control is Command on a Mac). "Ours" is the default in `crates/amb-gui/ui/core/keys.js`.

| Lightroom | Does | Ours |
|---|---|---|
| G, E, C | Grid, Loupe, Compare | the same |
| N, O | Survey, People | no such views; O is Select object |
| D | Develop | Ctrl+Alt+2 only |
| Ctrl+Alt+1…7 | The modules | Ctrl+Alt+1…5, our tabs |
| Ctrl+Alt+Up | Back to the previous module | Alt+Left |
| F, Shift+F, Ctrl+Alt+F | Full-screen preview, next screen mode, normal | F shows the photo alone; no screen modes |
| L, Ctrl+Shift+L | Lights out, dim | none; L is Level in the crop tool, Ctrl+Shift+L edits the layout |
| Tab, Shift+Tab | Side panels, all panels | F7, F8, F6, Ctrl+Shift+T |
| T | The toolbar | T is Touch |
| \ | Filter bar (Library); before and after (Develop) | before and after |
| J, Ctrl+J | Grid cell style (Library), clipping (Develop); view options | J is clipping; no view options |
| I, Ctrl+I | Next info overlay; show or hide it | I is the loupe |
| Z, Ctrl+=, Ctrl+-, Ctrl+Alt+0 | Zoom, in, out, 100 % | Z or Space, Ctrl+=, Ctrl+-, Ctrl+0 fits |
| Y, Alt+Y | Before and After side by side, above and below | Y |
| S | Soft proofing | the same |
| Shift+R | Reference view | none; Shift+R is the radial mask |
| 1–5, 0, 6–9 | Rating, none, colour labels | the same |
| Shift+1–5, Shift+6–9 | The same, then the next photo | none (auto advance is a switch) |
| [ and ] | Rating down, up | none |
| P, X, U | Pick, reject, no flag | the same |
| `, Ctrl+Up, Ctrl+Down | Flag on or off, a step up, a step down | none |
| B, Ctrl+B, Ctrl+Shift+B | Add to the target collection, show it, clear it | B only |
| Ctrl+Shift+I | Import | the same |
| Ctrl+Shift+E, Ctrl+E | Export; edit in Photoshop | Ctrl+E exports; Ctrl+Alt+E edits in another app |
| Ctrl+[ and Ctrl+] | Rotate | the same |
| Ctrl+S | Save metadata to the file | saves the sidecar |
| Ctrl+G, Ctrl+Shift+G | Stack, unstack | the same |
| Ctrl+R, F2, Backspace | Show in Explorer, rename, remove | no keys |
| Ctrl+Shift+C, Ctrl+Shift+V | Copy, paste settings | the same |
| Ctrl+Left, Ctrl+Right | Previous, next photo | Left, Right |
| Ctrl+L, Ctrl+F | Filters on or off; the search field | Ctrl+L is Appearance; Ctrl+K searches everything |
| Ctrl+K | The keyword field | K |
| Ctrl+' | Virtual copy | the same |
| Ctrl+N, Ctrl+Shift+N | New snapshot, new preset | no key; the same |
| Ctrl+Enter, Ctrl+P | Impromptu slideshow, print | the same |
| Ctrl+A, Ctrl+D, / | All, none, deselect the active one | the first two |
| Ctrl+U, Ctrl+Shift+U | Auto settings, auto white balance | Ctrl+U |
| V, Shift+H | Black and white, HDR edit mode | V is the viewer; none |
| R, X | Crop, turn the crop's aspect | the same |
| Q, Shift+T | Remove, next Remove kind | Q |
| Ctrl+Tab | Next Upright mode | none |
| Shift+W | Masking | M |
| M, Shift+M, K | Linear, radial, brush mask | L, Shift+R, B, inside Masks |
| Shift+J, Shift+Q, Shift+D | Colour, luminance, depth range mask | none |
| O, H | Mask overlay, pins | O; none |
| W, Ctrl+Alt+P | White balance picker, point colour picker | W; none |
| , and . then - and = | Choose a Basic slider, change it | the same |

So about half are ours already. The clashes to settle for a Lightroom key set are D, K, L, M, N, O, T, V, F, I, Tab and Ctrl+E, Ctrl+K, Ctrl+L.

## 5. What it has that we don't

Not found in ours, and worth having (roughly in order of value for the work):

| Lightroom's | What it is for | Note |
|---|---|---|
| Survey view | Lay out the selected few and drop them one by one until the keeper is left | A view in the library, beside Compare |
| Reference view | Edit one photo beside another that doesn't change | A mode in Develop; pairs with Match look |
| Quick Develop | Nudge many photos by the same step from their own values, without opening them | Relative steps are the point: ours copies absolute settings |
| Auto Sync, and Sync with a choice of settings | Edit one photo and the selected others follow; or push chosen settings to them after | Ours copies and pastes |
| Match Total Exposures | Even out a bracket or a series shot on changing light | One command over a selection |
| The painter | Drag across the grid to put a keyword, label, rating or settings on photos | Quick for sorting a shoot |
| Solo mode and a panel's eye | One panel open at a time; a whole panel's effect off and on | Small, and much of the calm |
| Lights out | Dim or black out everything but the photo | A mode |
| Info overlays | Two lines of chosen facts over the photo, cycled with one key | Ours has an info panel |
| Loupe overlays | A grid, movable guides, or a layout picture over the photo | For composing to a page |
| Focus points | The camera's focus points drawn on the photo | Needs each maker's notes |
| Edit capture time | Shift a shoot's times (wrong clock, time zone) | With "put it back" |
| Keyword sets, label sets, metadata presets | Nine keywords on keys; names for the five colours; a saved set of copyright and contact fields | Small |
| Auto import | A watched folder is imported as files arrive | Also what tethering needs |
| Select by flag, rating or label; refine photos | Selection commands | Small |
| Export with previous, export as a catalogue | One key to repeat an export; hand a subset to someone with its edits | Small; medium |
| Update AI settings | Find again the AI masks that an edit made stale | Ours finds an AI mask again when it renders, so there may be nothing to add: check |
| Mirror image mode | Show photos flipped, for a sitter used to a mirror | Tiny |
| Smart previews | Edit while the drive with the originals is unplugged | Large |

On the roadmap or in GAPS already: tethered shooting (`tethering`), people by face (`face-grouping`), face-part and landscape masks (`face-part-masks`, `masks-ai-quality`), depth range masks, Point Color (`point-color`), Lens Blur and Super Resolution, generative remove (`generative-tools`), red eye (`red-eye`), HDR output, a slideshow as a video and a web gallery (`share-gallery-export`), printer and paper soft proof (`film-print-proof`), Glow from Lightroom's presets (`glow-styles`).

Not for us as it stands: the Book module with a printing service, publish services and cloud sync, comments, Firefly.

Ours has, and Lightroom doesn't: search over every command, layouts and themes, the film tab, collage, edit replay, AI-free mode, an agent protocol and `amb`.

## 6. A layout and theme in its manner

The layout is mostly a file, as the built-in ones are (`crates/amb-gui/data/hub/looks/layouts/`, changed in the hub repo):

- Left column: presets, snapshots, history. Right column: the histogram, then one stack in Lightroom's order (Basic, Tone Curve, Color Mixer, Color Grading, Detail, Lens Corrections, Transform, Effects, Calibration), no tabs, all folded but Basic.
- A short toolbar, since the menus and Search hold the rest.
- The filmstrip at the bottom.

What a layout file can't say today, to check when it is built: the two fixed buttons at a column's foot (Copy and Paste; Previous and Reset), a header's eye for a whole panel, solo mode, headers aligned to the outer edge, tools opening at the top of the right column, a toolbar under the photo instead of above, and the source line over the filmstrip.

The theme must be ours. [legal.md](../legal.md) rules out Adobe's logos, icons, artwork and colour scheme, so: our own neutral greys (our Neutral grey and Graphite themes are near), our icons, our fonts. What may be shared is the idea: no accent colour, dim labels, brighter text for what is active, thin sliders without boxes, mid grey round the photo.

Its name should say what it is for without being Adobe's mark as a product name: "Switcher" or "Darkroom classic", with "for people coming from Lightroom Classic" in its description, as [customization-and-hub.md](../design/customization-and-hub.md) already plans a "Lightroom-like" layout.

## 7. Its keys as a choice

Shortcuts can already be changed, saved and loaded (Settings). So a Lightroom key set is one saved set that ships with the app, and a choice in Settings ("Keys: Ambrotype, or as in Lightroom Classic"):

- It changes only the rows of section 4 that differ and that we have an action for: D for Develop, Shift+W for Masks, M, Shift+M and K for the linear, radial and brush masks, Ctrl+Shift+E for Export, Ctrl+E for Edit in, Tab and Shift+Tab for the columns, Ctrl+Left and Ctrl+Right for the photo before and after, Ctrl+K for keywords.
- Keys of ours that Lightroom uses for something else move or lose their key in that set: V (the viewer), T (Touch), L (Level in crop), O (Select object), I (the loupe), Ctrl+K (Search), Ctrl+L (Appearance). Search needs a key in both sets.
- Keys for things we lack (N, Shift+R, L for lights out, the range masks) come with those features.
- The shortcut list (Shift+?) and the menus already read the keys in use, so they would show the chosen set.

## 8. For the owner to decide

1. Whether the layout and the key set are one choice ("coming from Lightroom Classic") or two.
2. The layout's and theme's name.
3. Which of section 5's rows go on the roadmap, and in which order. The first six are the ones a Lightroom user would miss in a week's work.
