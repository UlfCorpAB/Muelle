# Start menu, part 1: implementation plan

**Goal:** Muelle's own start menu opens with the Windows key and the dock's Start icon, shows the owner's apps in
Most used, tiles and tabs, and finds an app as its name is typed.

**Architecture:** what can be decided without Windows is in `muelle-core` (groups, search, use, the key's rule);
Windows is asked in `muelle-shell` (the key, the list of apps); the dock draws one more glass panel with the window,
text field and motion of the control center.

**Spec:** `docs/superpowers/specs/2026-12-31-start-menu-design.md`. Part 2 (files, folders, settings, sums, the
right-click menu) gets a plan of its own once the owner has tried this one.

## Constraints

- English only. Closed, only the keyboard hook runs. Nothing typed, found or opened is ever logged.
- Tests use made-up apps; none opens the owner's apps, sleeps or restarts the PC.
- Not committed before the owner has tried it.

## Tasks

1. **The key.** `muelle-core/src/win_key.rs`: `Lone::on(Stroke) -> Verdict` (pure; a lone press, a shortcut,
   auto-repeat, our own strokes, a release lost to the lock screen). `muelle-shell/src/win_key.rs`:
   `WinKey::start(window, message, keys)`, a hook on its own thread. Marks the dock's own presses (`launcher::tap`).
   Tested for real with F24 standing in for the Windows key.
2. **The apps.** `muelle-shell/src/app_list.rs`: `read() -> Vec<Installed>`: id to open, name, program, when it was
   added. Leaves out links, documents, uninstallers, manuals and what is gone.
3. **Groups, search, use.** `muelle-core/src/apps.rs`: `Group`, `guess`, `find`, `Use` (weight halves every 14 days).
   `apps/dock/src/start_panel/book.rs`: `Book`, the saved counts and first sightings, begun from `UserAssist`.
4. **The dock's icons.** Matching a listed app to the dock's id for it, so that chosen icons show; a loader that keeps
   them at the size they are drawn.
5. **The panel.** `apps/dock/src/start_panel/`: `layout.rs` (where, no drawing), `view.rs`, `page.rs`;
   `gfx/start_panel.rs`; `app/start_panel.rs` (life cycle, keys, launching, power menu).
6. **Settings.** `startMenu`, `startMenuKey` (both on), in Settings, Dock.
7. **Checks.** Every test, clippy, pictures of every state, time to open; then a build to try.

## Review focus

- An app opened from the panel must not come up always on top (CLAUDE.md item 24): an ordinary window has the
  keyboard when it is opened.
- The Windows key held while the PC is locked must not leave the next press dead.
- A small display (768 px tall, or 150 % scale): the panel fits and scrolls.
- No apps read yet, or none at all: the panel opens with its field, and fills in.
- An app removed since the list was read: opening it says so instead of doing nothing.
