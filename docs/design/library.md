# The library

Status: built (2026-10-08). Asked for while preparing a 630-photo shoot: rate, label and tag many photos at once, and give a whole series the same edit.

![The library: the folder as a grid, four photos selected, their shared rating, label and keyword in the panel](../images/library.png)

## What it is

- **A folder as a grid.** The Library button (or G) swaps the editor for a grid of the open photo's folder, or any folder you choose. G again, Esc, Enter or a double-click goes back to the editor; Enter and double-click open that photo.
- **The files are the library.** Everything is read from and written to the photos' XMP sidecars, the files Lightroom and Bridge use. There is no database to import into or keep in sync.
- **The catalogue only remembers** (2026-10-15): what was read from each photo (its sidecar's rating, label, flag, keywords and metadata, whether it's edited, and the raw header's capture time, camera, lens and exposure) is kept in `catalog.sqlite` in the config folder, keyed by path and checked against the photo's and sidecar's size and modified time. A changed file, by us or another app, is read again; deleting the catalogue loses nothing. A folder of 3000 raws opens in about 0.1 s instead of 5 s once it has been shown (`amb catalog scan` on 4 Linux cores).
- **Thumbnails** are the camera's embedded previews first (quick). Photos with edits then get a render of their edit, one at a time, cached until the raw or its sidecar changes. The filmstrip does the same.

## What you can do

- **Only the library** (2026-10-23): the editor's top bar (its name, editing tools, undo, crop and the rest) goes while the library shows. The task switcher (Library · Develop · Color · …) sits at the start of the library's own bar, and ⚙ at its end opens Settings.
- **A quiet screen** (2026-10-20): filters and sort sit under **Filter ▾** in the bar (it shows how many are on), Import and From Lightroom under **Import ▾**. The panel shows only what the selection can use: nothing selected leaves just a hint and the collections, and rarer actions (merges, negative roll, plugins, stacks, virtual copies) are under **More**. The Folders panel and the right panel fold away with ‹ › or Ctrl (⌘)+[ and Ctrl+], as the editor's columns do, remembered on this computer.
- **Organising lives here** (2026-10-20): the built-in editing layouts leave out Rating & keywords, as they're for organising, not for editing colour; their keys (1–5, 6–9, P, X, U) still work on the open photo, and the filmstrip's bar shows the open photo's stars to click (2026-10-23). Film lab and Collage prep keep the panel.
- **Folders | All photos** (top of the Folders panel, 2026-10-23): like a phone's gallery, every photo the library knows in one timeline, newest first (the Timeline view and the date scrubber work on it), or a folder at a time. Ctrl (⌘)-click more folders in the tree to show them together; Ctrl-click one again to leave it out. **Subfolders** in the bar takes in every folder under the one shown, and a slideshow then runs through all of them; `amb slideshow DIR --subfolders` does the same from a terminal.
- **Rated photos, best first** (Show list): All photos with one star or more, sorted by rating, highest first. Filter ▾ then narrows it to the stars wanted (★★★★ and up, say).

- **Find:** sort by name, capture time, rating or "edited first" (and reverse), filter by rating, colour label, flag and edited or not, and search names and keywords.
- **Select:** click, Shift-click for a range, Ctrl (⌘)-click for more; arrow keys move (Shift extends); Ctrl+A all shown, Ctrl+D none.
- **Rate, label and tag the selection:**
  - 1–5 rate and 0 clears; 6–9 set Red, Yellow, Green or Blue, and the same key again removes it (Lightroom's keys)
  - the panel shows what the selection shares: keywords on every photo (× removes from all) and on some of them (+ adds to the rest)
  - several keywords at once, with commas; the recent keywords sit under the box as buttons, one click adding one to every selected photo (2026-10-23). Organise → Keywords… can also give ticked keywords to the selection
  - P flags a pick, X a reject, U removes the flag (Lightroom's keys); rejected photos are dimmed
  - written to each photo's `.xmp` at once: `xmp:Rating`, `xmp:Label`, `dc:subject`, and the flag (below)
- **Look closer** (Lightroom's culling views, buttons in the bar):
  - **One photo large** (E): the grid zoomed all the way in, one photo per row; press again to go back. ← → step through the shown photos.
  - **Compare** (C): the select on the left, a candidate on the right (the first two selected, or the photo after the select). ← → change the candidate, ↓ swaps the two, ↑ makes the candidate the select and brings the next photo in.
  - Compare zooms as the viewer does: the wheel or a pinch at the pointer, a click for 100 % there and back, drag to move, Ctrl + − 0; ← → step and show the whole photo again. Compare's two photos zoom and move together.
  - Compare splits side by side or above and below, the candidate either way round (the buttons at its top; kept on this computer). Survey (the selection tiled) was taken out on 2026-11-11: compare and the grid did its job.
  - In compare, rating, label and flag keys and the panel act on the active photo, framed in the accent colour, as in Lightroom. Enter or a double-click opens it in the editor; G or Esc goes back to the grid.
  - Large previews are the camera's embedded preview at 1024 or 2048 pixels, then the edit's render for edited photos (both cached).
- **Virtual copies** (Ctrl+', or Make a virtual copy in the panel): a second edit of the same photo, listed right after it as "IMG_0001.nef · Copy 2" (below).
- **Copy and paste an edit** (Lightroom's Sync): Copy settings on one photo (Ctrl+Shift+C), select others, Paste settings (Ctrl+Shift+V).
- **Run a plugin…** on the selection: each photo gets the plugin's result for its own settings ([ai/plugins.md](../ai/plugins.md)).
  - you choose the setting groups; crop, transform, masks and retouching are off by default
  - a ticked group becomes exactly the source's: settings the source doesn't have go back to their defaults
  - it runs as protocol commands: the open photo gets one undo step, the others their sidecars
- **Export the selection** with the export dialog's choices (sizes, borders, sharpening, metadata), one file each into a folder, each with its own edit, rating, label and keywords.
- **Make a collage** with the selection in the collage maker's tray.
- **Merge to HDR** two or more bracketed raws into one floating-point DNG next to them ([hdr-merge.md](hdr-merge.md)).
- **Merge to Panorama** two or more overlapping raws into one DNG next to them ([panorama.md](panorama.md)).
- **Import** (Import… in the bar, or Ctrl+Shift+I anywhere): copy photos from a card or folder into the library (below).
- **Subfolders:** tick Subfolders in the bar to show the folder's subfolders too; their photos are named with their folder (`2026-07/IMG_1.nef`).
- **Several folders:** + in the bar shows another folder with the one shown; their photos are named with their folder (`trip/IMG_1.nef`). "N more ×" goes back to the first folder alone, and Folder… starts again. After an import into dated folders, all of them are shown.
- **All photos** (Show → All photos): every photo in the catalogue, from every folder shown so far, newest first. The search box finds names, keywords, titles, captions, cameras and lenses. `amb catalog find` searches it from the command line.
- **Smart collections** (Show → New smart collection…): photos chosen by rules, worked out each time from the catalogue, in the folders you name and their subfolders. Over folders the catalogue has read whole (library folders), the list comes from the catalogue and no folder is walked (`smart::from_catalog`). Rules: rating, colour label, flag, keyword, file name, edited, capture date, camera, lens, ISO and focal length; all or any of them. Each is a small JSON file beside the collections (`amb_library::smart`). Edit rules… and Delete collection… in the panel; ↻ works them out again.
- **Live folders:** the library's folders and the filmstrip's are watched (`notify`); photos added, removed or renamed outside the app show up within a second, keeping the selection. Sidecar writes don't count, so our own saves don't reload anything.
- **Collections:** the menu next to Folder… shows a collection instead of the folder. The panel adds the selection to a collection (or a new one); B adds the selection, or the open photo in the editor, to the last collection used, like Lightroom's quick collection. Viewing a collection, the panel can remove photos from it (the files stay), rename it or delete it. **Collection set…** files it under a set (Lightroom's collection sets), and the menu groups collections by set; the set is a `set` name in the collection's file.

- **Title, caption, creator and copyright** (under the keywords, in the library panel and in the editor): Lightroom's Metadata panel fields, kept in the sidecar as `dc:title`, `dc:description`, `dc:creator` and `dc:rights` and embedded in exports (EXIF ImageDescription, Artist and Copyright, and XMP). A creator and copyright replace the camera's own; "Copyright only" exports keep them. In the library the panel shows what the selection shares, or "(mixed)".

The rating, label, flag and keyword keys work in the editor too, on the open photo. Its rating block has the label swatches and the flag buttons.

## Library folders

Folders, or whole drives, that the catalogue keeps indexed (photo manager track, step 1; started 2026-10-19). The list is the user's, in `library-folders.json` in the config folder (`amb_library::roots`); the catalogue stays a cache.

- `amb catalog add DIR` / `remove DIR` changes the list; a folder inside one already listed adds nothing.
- `amb catalog index` reads every library folder: new and changed photos are read, photos gone are forgotten, with progress. A folder that can't be reached (an unplugged drive) is left alone: its photos stay listed, offline.
- `amb catalog folders` lists each folder with its photo count, marked offline where it can't be reached: what the folder tree will show.
- **In the editor** (2026-10-20): a **Folders** panel left of the grid lists the library folders and their subfolders with photo counts (+ adds one, × removes it and its photos from the catalogue; the files stay). Clicking a folder shows it, with Subfolders as ticked. The library folders are indexed in the background a few seconds after the start (progress under the tree), and checked every 30 seconds for a drive that came back, which is then indexed again.
- **Offline:** a folder that can't be reached is greyed out and marked offline. Showing it lists its photos from the catalogue, with their cached thumbnails in grey; opening one in the editor says to plug the drive in. When the drive is back, the folder is shown from it again.
- New photos: a folder on screen is watched, so photos added show within a second (↻ reads it again by hand). Library folders not on screen catch up at the next start or when their drive comes back.
- **Very large folders** (2026-10-20): the grid draws only the rows on screen and a few around them (6000 photos scroll like 60), and keeps the pictures of the last 3000 photos shown. The thumbnail cache on disk is kept within 2 GB: at each start the thumbnails shown least lately go first (an offline photo whose thumbnail went shows a blank frame until its drive is back).

## Timeline and map

Other ways to browse what the library shows (a folder, a collection or All photos, after the filters), as views next to Grid and Compare (2026-10-23; `ui/library/browse.js`).

- **Timeline:** the years as bars, and the chosen year as twelve month calendars. A day with photos shows the first one's thumbnail and how many there are. Clicking a day or a month name shows just those photos in the grid, and a date chip in the bar (`14 July 2026 ×`) shows all dates again. Double-clicking a year, or **Show all of 2026**, shows the year.
- **Scrubber:** sorted by capture time, the grid has a strip on its right edge with the years. Dragging along it jumps through the photos and says which month you're at.
- **Map:** the photos with a place, as pins; close ones are grouped with a count. Hover a pin for a thumbnail, click to select its photos (Ctrl for more), double-click to zoom in (or open a single photo). Drag to pan, the wheel zooms, **Fit** shows every pin.
  - **Where places come from:** the camera's GPS (read into the catalogue), or a place set here. Set places go into the sidecar as Lightroom writes them (`exif:GPSLatitude`, `exif:GPSLongitude`, "DDD,MM.mmmmmmK"), and win over the camera's. Exports with all metadata write them as EXIF GPS.
  - **Placing by hand:** photos without a place are in a tray under the map: drag one onto the map (the whole selection moves together if it's selected). Or select photos and right-click where they were taken. **Remove place** takes a set place out again (the camera's own GPS stays).
  - **Moving a pin:** drag a pin of one photo (`ui/library/map-pins.js`); where it is let go is saved as the photo's place, as a typed place is. A press that moves under a few pixels is still a click. Pins of several photos don't drag.
  - **Place names** (**Add place names**, or `amb place --names`): the city, state and country of each photo's place are looked up on OpenStreetMap's Nominatim (`amb_library::places::add_names`) and written to the sidecar as `photoshop:City`, `photoshop:State`, `photoshop:Country` and `Iptc4xmpCore:CountryCode`, the fields Lightroom and IPTC use (`amb-protocol`'s `PhotoInfo`). Only when asked (the editor asks first), at most one request a second, and places within about 100 m share one answer. Photos with a City or Country are skipped unless asked to redo. Search finds a photo by its city, state or country, and the viewer's info panel shows "City, Country" under the place.
  - **From a GPX track** (**Match GPX track…**): each photo's capture time is looked up on the track (`amb_library::gpx`). Cameras write local time without a zone and GPX keeps UTC, so it asks how many hours the camera's clock was ahead of UTC (guessed from this computer's time zone on that date). Between two track points the place is interpolated; a photo more than 5 minutes from any point isn't placed. Photos that already have a place keep it. It works on the selection, or on every photo shown.
  - **Map images** are OpenStreetMap's, only when turned on (Settings → General, or the button on the map), since fetching them tells openstreetmap.org which area you look at. Off, the map is a plain grid of latitudes and longitudes with the pins on it. The images are credited on the map, with a link to OpenStreetMap's copyright page.

## File care

**Organise** in the library bar (2026-10-23; `amb_library::files`, `ui/library/organise.js`). A photo's files move together: the raw, its same-name JPEG, its sidecar and its virtual copies, as Import groups them.

- **Move to a folder…**, **Rename…** and **Sort into dated folders…** act on the selected photos (dated folders: all shown when none is selected). Each shows every new name first. Names come from Import's tokens (`{yyyy}`, `{seq}`, `{camera}`, …); a folder template's `/` makes subfolders. Nothing is overwritten: a taken name gets `-2`, `-3`. Across drives a file is copied, checked, then removed. If one of a photo's files can't move, the others go back.
- **Drag photos onto a folder** in the Folders panel (the selection goes together) to move them with their sidecars, JPEG twins and virtual copies. Hovering a closed folder opens it. No dialog: Undo the last move puts them back.
- **Undo the last move** puts the files of the last move or rename back.
- **Delete…** moves the selected photos with all their files to the system's trash: the freedesktop.org trash on Linux (the drive's own `.Trash-<uid>` for other drives), the Finder's on macOS, the Recycle Bin on Windows.
- The open photo is saved first, and reopened from its new place. The catalogue and every collection follow the moves.
- **Find missing photos…** lists photos the catalogue knows whose file is gone from a folder that can be reached (moved or deleted outside Ambrotype). **Look in a folder…** finds them there and in its subfolders by name and size, and follows them. A name found twice with that size is left alone.
- **Keywords…** shows every keyword in the catalogue as a tree (2026-11-29: Lightroom's `lr:hierarchicalSubject` paths, `Places|Europe|Rotterdam`; `>` works when typing) with how many photos have each. Tick some to give them to the selected photos, or to rename them, merge them into one, move one under another or remove them, in every photo's sidecar. **Synonyms…** are other words a search finds the keyword by; they are kept in `keywords.json` in the config folder, never in sidecars. A path is `PhotoInfo::keyword_paths`; the flat `keywords` (`dc:subject`) stay the list everything uses, and adding a path adds each part as a keyword, as Lightroom does. Writing, an empty `keyword_paths` keeps the file's paths whose last part is still a keyword; a list replaces them (read, change, write), which is how a rename drops the old path. Code: `crates/amb-library/src/keywords/`, `crates/amb-gui/ui/library/keyword-tree.js`.
- **Metadata templates…** keep a title, caption, creator, copyright and keywords to give many photos at once (Lightroom's metadata presets). Empty fields leave the photos' own; keywords are added. They are kept in the settings file.

From the command line (2026-10-23): `amb move`, `amb rename`, `amb sort` and `amb trash` (with `--dry-run` to see the plan), `amb keywords` (`tree`, `rename`, `move`, `remove`, `synonyms`), `amb catalog missing` and `amb catalog relink DIR`; `amb tag` and `amb info` for ratings, labels, flags, keywords, metadata and places on many photos at once; `amb place --gpx`, `amb duplicates` and `amb collection`. Code: `crates/amb-cli/src/organise.rs`.

## Safety

**Check library…** in Organise ▾ (2026-11-29; `amb_library::safety`, `ui/library/safety.js`, `amb safety`). Photos are only read.

- **Verify files** hashes each photo (SHA-256) and keeps the hash with the file's size and modified time in the catalogue's `checksums` table, which is not a cache: a catalogue version bump keeps it. Size and time the same but different bytes: **damaged** (no app that edits a file leaves its date alone). Size or time changed: an edit by some app, so the checksum is kept again. A file gone from a folder that can be reached is **missing**; photos on a drive that is not plugged in are left out. Looks at one folder or the whole catalogue; "only files not checked for 30 days" skips recent checks. A file that can't be read through counts as damaged.
- **Check a backup…** finds each photo in the backup folder by file name and size, then compares the bytes with the catalogue's checksum (the file's, when it has none current). A damaged original does not make a good backup look bad. Same name and size but other bytes: different.
- **Space** adds up the catalogue's file sizes by folder, year and camera, biggest first, without reading the disk.
- **The catalogue's own backup:** on opening, if the newest copy in `backups/` beside the catalogue is over 7 days old (and the catalogue has photos), it is copied there as `catalog-YYYY-MM-DD.db` with SQLite's `VACUUM INTO`; the newest 5 stay. `amb safety backup-catalogue` does it by hand.

Hashing happens without the catalogue locked; results are written 200 photos at a time. Stop ends a check after the file under way.

## Slideshow

In the library only: Ctrl+Enter, ▶ Slideshow in the library bar, or Library → Slideshow. It shows the photos in the grid (or the selected ones, if more than one), each as its large thumbnail with its edit. Settings, kept on this computer: seconds per photo, shuffle, full screen, and the change (straight cut, fade, slide, slow zoom, through black, or a random one of those each time). Space pauses, ← → step, Esc or a click ends it; moving the mouse shows a small bar with the same buttons.

From a terminal, `amb slideshow PHOTO|DIR... [--seconds N] [--shuffle] [--effect E] [--window]` opens the editor straight into one (`ambrotype --slideshow …`, `crates/amb-gui/src/slideshow.rs`); when it ends, the library shows that folder. It finds the editor next to `amb`, or through `AMB_EDITOR`.

## Duplicates and bursts

**Organise → Duplicates and bursts…** looks among the photos shown, or the selected ones (2026-10-23; `amb_library::duplicates`, `ui/library/duplicates.js`).

- **Same file:** identical bytes, such as a card imported twice under other names. Only files of equal size are read whole and hashed (SHA-256), so this stays quick.
- **Alike:** pictures whose fingerprints are close: a 64-bit difference hash of a small grey copy of the camera's preview. That finds the same shot resized or re-saved, and frames of one scene. *Nearly identical*, *Alike* and *Loosely alike* allow 3, 6 or 10 of 64 bits to differ.
- **Burst:** photos from one camera, each taken within a few seconds of the one before (2 by default; 0 leaves bursts out).
- Of identical files, only one takes part in looking for alike pictures and bursts, so a copy doesn't pull its group into another.
- **The best first** (★): a pick before others and a reject last, then the highest rating, an edit, the sharpest picture (the spread of a Laplacian over a small copy), the larger file, the plainer name. Click another photo to keep it instead.
- **Per group, or all at once:** **Stack** puts a group into one stack with the best on top; **Reject the rest** flags the best as a pick and the others as rejects (nothing is deleted; Filter → Rejected shows them). **Show** selects the group in the grid.
- What was measured is kept in the catalogue (`prints`) while each file is unchanged, so looking again is quick. Virtual copies are left out: they share their photo's file.

## Import

Lightroom's Import "Copy", without a catalogue. The dialog (and `amb import SOURCE DEST`) shows what will happen before anything is copied.

- **From and into:** a card or folder (with its subfolders, such as `DCIM/100CANON`), and a destination folder, remembered for next time.
- **Folders:** by date (`2026/2026-10-10`), by month, one folder per day, straight into the destination, or your own template.
- **Names:** keep the camera's, date and number (`20261010_0001`), date and camera name, or your own template. Tokens: `{name}` `{yyyy}` `{yy}` `{mm}` `{dd}` `{hh}` `{min}` `{ss}` `{seq}` `{camera}`; a `/` in a folder template makes a subfolder.
- **Dates** come from EXIF; a file without one uses its modified time (UTC). `{seq}` counts in capture order from the first number.
- **Companions:** a raw's same-name JPEG and `.xmp` sidecar get its new name, so they stay a pair and keep their edits.
- **Keywords for all** go into each imported photo's sidecar.
- **Develop preset:** a look for every photo that doesn't bring its own edit (a sidecar with develop settings keeps it), applied as the editor applies presets (`--preset` in `amb import`).
- **Backup copy:** a second copy of the originals, under their names from the card, in `<folder>/Imported on YYYY-MM-DD/` (`--backup DIR`).
- **Nothing is overwritten.** A photo whose exact bytes are already in its destination folder, under any name, is skipped as imported, so the same card can be imported again for its new photos. Another file with the same name makes the new one `name-2`.
- **Safe copies:** each file is copied to a hidden temporary name, checked for size, then renamed, and keeps its modified time.
- **Move instead of copy** (2026-11-26; `--move`, the dialog's *When done*): after a photo's copy is in place, and its backup copy is written, its original, JPEG and `.xmp` are deleted from the card. A photo skipped as already imported is never deleted; a backup that fails keeps the originals; a file that can't be deleted is a line in the report, not a stop.
- **Pick photos** (`--only a.nef,b.nef`; a tick per new photo in the dialog's list, with All and None): only those are planned. A name matches in any case, or a full path.
- **Eject the card** (`--eject`; *Eject the card when done*): after an import with no problem, `amb_library::import::eject` finds the mount the source is on and runs the system's own tool (`gio` or `udisksctl` on Linux, `diskutil` on macOS, the shell's Eject on Windows). A folder on the main disk says there is nothing to eject. It never runs unasked.
- **Resumable:** photos already in place are skipped, so running a stopped or cut-off import again carries on. A run clears the hidden half-copied files (`.name.amb-import`) an earlier one left in the folders it writes to, and they never count as photos that are there. Stop in the dialog ends it after the photo under way; the dialog says to import again.
- After the import the library shows the first folder that got photos.

Code: `crates/amb-library/src/import/` (`plan.rs`, `run.rs`, `source.rs`, `template.rs`), `amb import` in `crates/amb-cli`, `ui/library/import.js`.

## Collections

Named lists of photos from any folders, like Lightroom's collections. With no catalogue, each is a small JSON file in the app's config folder (`collections/`):

```json
{ "format": "ambrotype-collection/1", "name": "Portfolio", "photos": ["/photos/2026/a.nef"] }
```

- Photos are kept by full path, in the order they were added; the grid can sort them like a folder.
- Edits, ratings and flags stay in each photo's own sidecar, so they are the same in the folder and every collection.
- A photo moved or deleted outside Ambrotype is reported when the collection opens, and stays listed until removed.

Code: `crates/amb-library/src/collections.rs`, `ui/library/collections.js`.

## Virtual copies

A virtual copy is a second edit of a photo: black and white beside colour, a square crop beside the full frame. Lightroom keeps them in its catalogue; ours are sidecars.

- `IMG_0001.nef`'s copies are `IMG_0001.copy-2.xmp`, `IMG_0001.copy-3.xmp`, … next to it (`photo.jpg.copy-2.xmp` for a JPEG). Lightroom reads only `IMG_0001.xmp`, so it doesn't see them.
- A copy starts with the photo's edit as it is (unsaved changes included) and its keywords, but no rating, label or flag, as in Lightroom. From then on it has its own edit, rating, label, flag and keywords.
- In the app a copy is its sidecar's path: the library, filmstrip, editor, collections and export treat it as a photo of its own. `amb_engine::virtual_copy_of` finds the photo it belongs to (a copy file without its photo is ignored), and `source_path` gives the file to decode.
- Delete copy (in the panel, when only copies are selected) removes the copy's sidecar, never the photo.
- Import brings copies along under the photo's new name (`20261010_0001.copy-2.xmp`).
- `amb render IMG_0001.copy-2.xmp out.jpg --preset IMG_0001.copy-2.xmp` renders a copy.

## Flags

Lightroom keeps pick and reject flags in its catalogue, not in sidecars, so there is no standard place for them. Ours:

- `amblib:Flag="pick"` or `"reject"`, in Ambrotype's library namespace (`http://ns.ambrotype.org/library/1.0/`). Lightroom ignores it and keeps it.
- Flags are separate from stars, as in Lightroom: a rejected photo keeps its stars.
- A rejected photo with no stars also gets `xmp:Rating="-1"`, the XMP way to say rejected, which Bridge and darktable read. A sidecar with `-1` from those apps opens as rejected.
- Rejected photos are not deleted or hidden; filter "Not rejected" leaves them out.

## History and snapshots

Lightroom keeps each photo's edit history and snapshots in its catalogue. Ours go in the sidecar, so they travel with the photo:

- `amblib:History`: JSON text with the undo and redo steps (`version` 1), each step's label and the settings it changed (before and after).
- It also carries a fingerprint of the settings the history ends at. If another app (or a hand edit) changes the sidecar's settings later, the history no longer fits and is dropped on opening, so undo never puts back values that no longer match. Changing the rating, label, flag or keywords elsewhere leaves it alone.
- At most about 512 KB is kept, newest steps first (brush strokes store the whole mask before and after). When older steps are left out, the History panel starts at "Earlier edits" instead of "Original".
- An edit read with no history of ours (Lightroom, another app, an older version) starts at "Earlier edits" too, and **Reset all** (`reset_all`) takes it back to the defaults in one step. A history an older version saved on top of such an edit still says "Original"; Reset all is the way back there as well.
- Anything that edits through `DevelopState` keeps it: the editor, library paste, `amb edit`, plugins and the MCP server. Exports never include it, and virtual copies start their own.
- `amblib:Snapshots`: JSON text with each snapshot's name and full settings (`version` 1). Snapshots don't depend on the current settings, so they are always kept, and they are never trimmed.
- The protocol commands are `save_snapshot` (also updates one), `apply_snapshot` (one undoable step), `rename_snapshot`, `delete_snapshot` and the `list_snapshots` query. Saving, renaming and deleting aren't edits and add no history step, as in Lightroom.
- Lightroom Classic 16 keeps `amblib:History` when it rewrites the sidecar (trial, 2026-12-03: a change, then Save Metadata to File). Snapshots weren't in that test; if Lightroom dropped them, the photo would simply open with none.

## Stacks

Lightroom keeps stacks in its catalogue. Ours go in the sidecar: `amblib:Stack` names the stack and `amblib:StackTop="true"` marks its top photo.

- The grid shows a closed stack as its top photo with a ⧉ count badge; clicking the badge opens or closes it.
- **Stack** (Ctrl+G) groups the selected photos, the first one on top. **Unstack** (Ctrl+Shift+G) takes the selected photos out.
- **Auto-stack…** groups photos taken within a number of seconds of each other, by capture time.
- Lightroom doesn't read our stacks, and stacks across folders only show when both folders are listed.

## Moving from Lightroom Classic

**From Lightroom…** in the library (or `amb lrcat import Catalog.lrcat`, with `--apply` to write) reads a Lightroom Classic catalogue and moves what it knows into files we and Lightroom both read.

- Each photo's sidecar gets the catalogue's develop settings (`Adobe_imageDevelopSettings`, newer than any sidecar Lightroom wrote), its rating, colour label, pick or reject flag, keywords and stack, and the metadata in the catalogue's XMP (title, caption, creator, copyright, …).
- Virtual copies become ours, `IMG.copy-2.xmp`, `.copy-3`, … in the catalogue's order, so running it again finds the same names.
- Collections become ours, in their sets (sets in sets are joined: "Travel / Italy"); two of one name get the set added to the later one's name. The Quick Collection comes when it has photos. Smart collections are named, not moved: they are rules, to make again here.
- Nothing is overwritten: a photo that already has a sidecar keeps it, and the catalogue is opened read-only and `immutable` (no lock, no journal next to it). Close Lightroom first, as changes it hasn't saved into the file aren't seen; a `.lock` or `-wal` next to the catalogue gives a warning.
- Photos that have moved (another disk or computer) are found with one path replacement: "Where Lightroom had them" / "Where they are now" (`--remap OLD=NEW`).
- The tables and columns read are the documented ones other free catalogue readers use; optional ones (keywords, stacks, collections) are skipped when a catalogue lacks them. Tested on synthetic catalogues, and on one real Lightroom Classic 16 catalogue (2027-01-01, read only: [lightroom-trial-plan.md](../lightroom-trial-plan.md) §6 Results, 24).
- What a catalogue leaves out of a photo's settings, and an XMP file says, is put back (`amb_library::lrcat`'s `develop.rs`): `HasCrop` where the crop cuts anything off, and Sharpness and Color noise reduction where they are 0 (theirs start at 40 and 25). Point Color comes as the lines of numbers an XMP file has, a point curve as its points.

## A Lightroom catalogue in place (2026-11-06)

The library's Folders panel → **Lightroom +** (or From Lightroom… → **Open in place**, `amb lrcat open Catalog.lrcat`) uses a catalogue as it is: nothing imported, nothing written next to the photos, the catalogue only read.

- **What shows:** under Lightroom in the Folders panel, each catalogue with its folders (by their last two names, with counts) and collections (in their sets). A folder opens as any folder does; a collection shows like one of ours, read-only.
- **How:** `amb_presets::linked` is asked for every sidecar read, by the sidecar's path (`amb_engine::sidecar_text`, `amb_protocol::DevelopState::load`, `Preset::from_path` for a sidecar, the catalogue index's stamps). `amb_library::lightroom::Catalogues` answers from the catalogues listed in `lightroom-catalogues.json` (beside `library-folders.json`): each read with `lrcat::plan`, kept until its file's modified time changes (looked at no more than every 2 s). A photo is found by any way to write its path: as given, else made absolute with its folder's links resolved, on both sides.
- **The last change wins:** a sidecar written (by us or Lightroom) after the photo's own last change in Lightroom (its `touchTime`; the catalogue file's time when it has none) is read; otherwise the catalogue's copy. An edit, rating or keyword change here writes the sidecar as usual, starting from the catalogue's edit and metadata, so it then wins; a later edit of that photo in Lightroom brings the catalogue's back (for the photo open in the editor as another program's change: one undo step, taken when its sidecar is read again or its rating saved). Lightroom sees our changes only through the sidecars (Metadata → Read Metadata from Files), as with any photo.
- **A catalogue that can't be read** (its drive is away) may have an edit that a photo's first sidecar would hide. So a photo without a sidecar, in or below a folder that catalogue had photos in when last read (kept in `lightroom-folders.json`), shows without that edit, and changing, saving or exporting it is an error that names the catalogue. When the folders aren't known, or the list itself can't be read, that goes for every photo without a sidecar. A photo with its own sidecar goes on with that. Closing the catalogue ends it. A photo opened in the editor meanwhile keeps what is changed there unsaved; once the catalogue can be read, a save puts those changes on top of Lightroom's edit.
- **Not shown in place:** virtual copies (they would be files of ours: From Lightroom… moves them) and smart collections (named only). Moved photos are counted as not found (From Lightroom… can remap them).
- **Trying it without Lightroom:** `amb lrcat sample OUT.lrcat PHOTO…` writes a small catalogue in Lightroom's layout (rated 4, Red, picked, Exposure +1, a collection "Selects"); CI's UI test opens one in place (`tests/ui/browse.js`).

## Speed

How the catalogue does on a big library. `crates/amb-library/tests/speed.rs` makes 100 000 tiny JPEGs in 1 000-photo folders (30% with a rating, label and keyword in a sidecar), then times each step on a file-backed catalogue. Run it by hand (it is `#[ignore]`d); `AMB_SPEED_PHOTOS` changes the size:

```sh
cargo test -p amb-library --release --test speed -- --ignored --nocapture
```

2026-11-29, 100 000 photos, 4 cores, Linux x86_64:

| Step | Seconds | Note |
|---|---|---|
| First index of the whole tree | 5.48 | 18 000 photos/s (includes the full-text table) |
| Open and re-index, nothing changed | 1.67 | nothing read |
| Folder list | 0.01 | 100 folders |
| Find, rating 3 or more | 0.05 | 10 000 found |
| Find, text (keyword in a sidecar) | 0.13 | 30 000 found |
| Find, text, one photo | 0.00 | 1 found (the text table narrows it) |
| Find, keyword | 0.13 | 30 000 found |
| All photos | 0.23 | 100 000 photos |

Nothing is slow. The test photos are tiny and carry little metadata, so a first index of real raws is slower (each file's own metadata is read); the other steps work on the stored records and are about the same. Filters and search load only the records SQL picks, so a narrow search stays quick as the library grows.

Free text is looked up in `photos_text`, an FTS5 table with the trigram tokenizer (terms of 3 characters or more; shorter ones are checked on the records only), and `Query::matches` makes the final choice, so the table only narrows.

## Code

- `crates/amb-library/src/safety/` and `crates/amb-gui/ui/library/safety.js`: checksums, backup check, space, catalogue backups.
- `crates/amb-library/src/folder.rs`: which files in a folder are photos, in order; `catalog.rs`: the catalogue.
- `crates/amb-gui/src/library.rs`: listing, batch info changes, paste commands, batch export.
- `crates/amb-gui/ui/library/library.js`, `library-grid.js` and `library-actions.js`: the grid, selection, panel and keys.
- `crates/amb-gui/ui/library/cull.js`: compare.
- `crates/amb-library/src/lrcat/` and `crates/amb-gui/ui/library/lrcat.js`: moving from Lightroom Classic; `crates/amb-library/src/lightroom.rs`, `crates/amb-presets/src/linked.rs` and `crates/amb-gui/ui/library/lightroom.js`: a catalogue in place.
- Labels and flags in `amb_protocol::sidecar::PhotoInfo` (`xmp:Label`, `amblib:Flag`); labels are exported as XMP (`amb_export::exif::Tags::label`), flags are not.

## Background work

The editor indexes the reachable library folders 20 s after start and every 30 minutes, then makes the missing 256 px thumbnails (newest first) until the thumbnail cache is 90 % full (`crates/amb-gui/src/background.rs`). A manual Index and the loop share one guard. Settings → General turns each off (`auto_index`, `prefetch_thumbnails`).

## Not yet

- The extra folders aren't remembered after closing the app. Collection sets are one level deep (no sets in sets). A smart collection doesn't update by itself when a photo's rating changes while it is shown (↻ does).
- The catalogue: All photos lists the folders shown before, the library folders (below) and anything `amb catalog scan`ned. Since 2026-10-19 it lists what was read last time without looking at each file, so it stays quick; a sidecar changed by another app shows when its folder is shown or indexed again. Photos on a drive that isn't plugged in stay listed, dimmed as offline; their previews come back with the drive. On file systems that keep modified times to the second (FAT and exFAT cards, old Mac disks), two changes to a sidecar of the same size within one second can be missed until the next change. Smart collections over a folder that `index` read whole (a library folder) are answered from the catalogue; over any other folder they still look through it on disk.
- Collections don't follow photos moved outside Ambrotype.
- From Lightroom: smart collections, publish services, edit history and snapshots, face regions, keyword hierarchies (a `.lrcat` still gives plain keywords; sidecars keep their paths) and Lightroom's virtual copy names. One path replacement only.
- Import: moving instead of copying, ejecting the card, picking single photos to import. (A develop preset and a second backup copy came 2026-10-13.)
- Zooming in the compare view (open the photo in the editor for 100%).
- The rest of Lightroom's metadata panel (location, IPTC contact fields, headline) (keyword hierarchies are edited since 2026-11-29). Camera details are shown under the histogram, not in the panel.
- Undo for library changes. Ratings, labels and keywords are written straight away; pasted edits can be undone per photo in the editor.
- Background work: big pastes and exports run while you wait, with progress in the status bar.
- Slideshow: no music, and it can't be exported as a video or web page yet.
