# Muelle's own start menu: the Apps panel

Approved by the owner on 2026-12-31 ("Build!"): the "Tiles + Most used" panel, after two rounds of
concepts (https://claude.ai/artifact/Y5JrSKDBLkdTgvujaYnudz, first tab). Plan: `docs/superpowers/plans/2026-12-31-start-menu.md`.

## What it is for

"Something like a start menu in the macOS style", opened by the Windows key instead of Windows' own.
Their Start list has 449 entries; about 300 are apps. The rest are manuals, uninstallers, web links and
30 shortcuts to programs that are gone.

Not wanted: web results, news, suggestions, anything they would not really use.

## The panel

One sheet of the control center's glass above the dock, on the display the dock is on. From the top:

1. Search field, with the cursor in it, and a round power button (Sleep, Restart, Shut Down: a Mac menu).
2. Tabs: All, Music, Creativity, Games, Internet, Work, Tools. The lit one slides.
3. Under All: **Most used**, seven apps one by one with their names; then, set apart by the same gap and heading
   as in the first concept, **All apps**, eight tiles: the six groups,
   Recently added, and A to Z. A big icon opens its app; the four small ones open the group, as its tab does.
   Under a group's tab: its apps, one by one.

About 700 x 608, smaller on a small display, where it scrolls. It grows straight up from the dock and shrinks
back (the owner, after trying it: not out of the Start icon at the bottom left). It closes on a click elsewhere, Escape, the Windows key again, or when something is opened.

## Opening it

- The Windows key pressed and let go alone, or a click on the dock's Start icon.
- A low-level keyboard hook on a thread of its own, as `press_watch.rs` has for the mouse. When the key is
  let go with nothing else pressed, an unused key is sent first, so that Windows' Start stays shut. Every
  shortcut with the key works as before. The dock's own simulated presses are left out.
- Ctrl+Esc still opens Windows' own Start.
- With a program running as administrator in front, Windows hides the keys from Muelle, and its own Start
  opens. With Muelle not running, everything is as Windows has it.
- Settings, Dock: a switch for the start menu, and under it one for the Windows key. Both on.

## The apps

- Read from Windows' own list of apps (`shell:AppsFolder`), on a thread, when the dock starts and again each
  time the panel opens; what changed is drawn in place. The ids are the dock's, so pins, windows and chosen icons match.
- Left out: links, documents, uninstallers, manuals, and shortcuts to something that is gone. Typing a
  left-out name in full still finds it.
- **Icons are the dock's**, the chosen ones included (`Config::custom_icons`, by the same id). Change Icon in
  the panel changes both.
- **Groups**: a first guess from a list of known apps, game launchers' own shortcuts, the maker's name and
  the Start menu folder; what cannot be told goes in Tools. Move to Group overrules it for good.
- **Most used**: Muelle counts an app each time its first window appears, whatever opened it; recent days weigh
  more. The counts stay on this PC, in `%LOCALAPPDATA%\Muelle\start-menu.json`.
  It starts from the dock's pins and recent apps, and from the counts Windows keeps (`UserAssist`): those are
  from before Muelle replaced the taskbar, and weigh little.
- Right click (Phone menu): Open, Keep in Dock, Change Icon, Move to Group, Hide from the start menu.

## Search

- Muelle's own, over: apps, files, folders, Windows' settings pages, Sleep/Restart/Shut Down, simple sums.
  While something is typed the tabs are All, Apps, Files, Folders, Settings. Enter opens the lit one; arrows move.
- Apps, settings and sums answer at once, from memory. Files come from the index Windows already keeps
  (`Search.CollatorDSO`), on a thread: by name from the first letter, by words inside from the third. Measured
  on the owner's PC: 26 to 51 ms, 122 ms the first time. A newer letter drops the older question.
- Newest first; sound samples and program files after documents and projects (there are thousands of them).
- A drive Windows does not index (their A:) is not searched. Adding it is a switch in Windows' own settings.
- What is typed and found is never logged, saved or sent anywhere.
- RustyFiles' search was looked at and dropped: its channel answers only its own dock, only while it runs, and by
  name only.

## Cost

Closed: the keyboard hook (it looks at one key and passes everything on) and the counts. Nothing else runs.
Icons are loaded the first time the panel opens and kept, about 5 MB. Opening should take no longer than the
control center does; that is measured.

## Approaches considered

| | For | Against |
|---|---|---|
| **A window of the dock's own, as the control center and the tray (chosen)** | same glass, motion and speed; the window, text field and menus exist | drawn by hand |
| A window made with web pages, as Settings | quicker to draw | slow to open, more memory, another glass |
| Restyling Windows' own Start | nothing to replace | Windows does not allow it reliably, and each update can break it |

## Order

1. The panel, apps, groups, Most used, search among apps, the Windows key, the two switches. The owner tries it.
2. Files, folders, settings and sums in the search; the right-click menu with Change Icon and Move to Group.
   The owner tries it, then it is committed.

Tests use made-up apps and a window past the edge of the displays; none opens the owner's apps, presses their
Windows key, sleeps or restarts the PC, or writes file names anywhere.
