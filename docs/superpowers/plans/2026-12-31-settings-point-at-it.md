# Settings: point at it, implementation plan

**Goal:** the Settings window of `docs/superpowers/specs/2026-12-31-settings-point-at-it-design.md`.

**Architecture:** `App.tsx` keeps the state and the saving, and draws the shell. Each part of a topic is a plain
function `(page: Page) => Cards` in `src/pages/`, where `Cards` is lists of elements that carry their own `label`,
`hint` and `open`: search reads those, so nothing is described twice. `Desktop.tsx` draws the picture.

**Constraints:** English only; the config file and every saved key stay as they are; the owner tries it before it is
committed; no test opens dialogs, saves the owner's settings or changes the wallpaper.

- [x] **1. Topics and pages.** `topics.ts` (`TopicId`, `PartId`, `TOPICS`, `topicOf`, `placeOf`), `pages/page.ts`
  (`Page`, `Setting`, `Cards`), one file a topic, `Need` in `controls.tsx` for what is off. `WallpaperGallery` and
  `WeatherSettings` give rows, no card of their own. Tests: every key of before is still offered exactly once
  (`every setting has one place`); what needs something off shows how to turn it on; each part draws only its own.
- [x] **2. The shell.** `App.tsx`: left column, tabs, banner, weather kept mounted; styles; window size in
  `tauri.conf.json`. Tests: the tab is remembered; the dock's weather card opens Weather; the badge.
- [x] **3. The picture.** `Desktop.tsx`, with the pieces of `visuals.tsx` it shares (`glassStyle`, `LockClockFace`,
  `MascotSprite`, `DockItemPreview`). Tests: each thing on the desktop is pointed at by its topic, only while it is
  on; it follows size, edge, items, clock and theme; a click opens the topic under the pointer.
- [x] **4. Search.** `search.ts` (`find`, `matches`). Tests: by name, hint, choice and place; a folded setting comes
  with its switch; nothing found says so; going to a topic ends the search.
- [x] **5. Look.** Pictures of every part in dark and light at 1060 x 700 and 860 x 600; nothing cut off; only
  Wallpaper scrolls.
- [x] **6. Build** a release for the owner to try; then CLAUDE.md and README, and commit once approved.

**Most likely to bite:** the Notch switched off (three parts hang on it); every fixed item, the mascot and both
clocks off (an empty picture must still work); a side dock with large icons; no wallpaper to read; a config
written by an older Settings, with keys missing.
