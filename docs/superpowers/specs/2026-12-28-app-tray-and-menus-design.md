# App tray and right-click menus

Approved by the owner on 2026-12-28, from the second round of concepts: the tray of concept A
("Mac classic"), the menus of concept B for it, and the menus of concept C for the dock, with
its icons and with dividers half as thick. Menus have to come up fast. Both menu styles get a
name, so that they can be used elsewhere.

## What it is for

The arrow in the menu bar opened Windows' own flyout. It becomes a small sheet of our glass with
the same icons, and the menus of the apps in it (and Muelle's own) feel like Apple's.

Not wanted: names under the icons, favourites, news, or anything else Windows' flyout does not have.

## The two menus

| Name | In code | Where | Looks |
|---|---|---|---|
| **Mac menu** | `MenuStyle::Mac` | tray apps, menu bar, desktop clock | radius 17, rows of 29, text 13 medium, blue highlight (#0A84FF) with radius 10, thin lines, symbols before the text |
| **Phone menu** | `MenuStyle::Phone` | dock, window previews | radius 16, rows of 38, text 15, hairlines between rows, dividers of 3.5 (7 in the concept), symbols at the right end, quitting in red |

- A style is one value (`MenuStyle`), and all its numbers are in one place (`menu/style.rs`).
- Dark and light glass; solid without transparency. Same texts as before.
- Taller than the display: rows get lower, down to 26, before anything is cut.
- Submenus open to the side, on hover, click or the right arrow key.
- Windows' own menus are used only while a screen reader really runs, or with high contrast.
  Windows' "screen reader" switch alone is not enough: on the owner's PC it is on with none running,
  so they never saw our menus.

### Fast

One picture holds a whole menu (texts, symbols and lines); the highlight is one more visual under
it. No pictures per row. What is measured: from the click to the menu shown.

What comes before the menu counts too. An app's jump list takes Windows 20 to 250 ms to read, so
the dock reads it ahead (`app/jump_ahead.rs`): once the pointer has rested on the icon for 70 ms,
or from the press of the right button.

## The tray

- `muelle-shell/src/tray_icons.rs` reads the icons from the toolbar inside Windows' hidden flyout
  (`NotifyIconOverflowWindow`): app window, id, message, protocol version, text, icon. On a thread of
  its own, when the arrow is clicked; nothing runs while the tray is closed.
- An icon whose app has destroyed its handle (Claude's) is taken from a picture of the flyout,
  painted off-screen and see-through.
- Where that toolbar does not exist (newer Windows 11) or is empty, the arrow opens Windows' own
  flyout as before.
- Clicks send the app what Explorer would send for its protocol version. A double click is one too.
- While a click is passed on, Windows' flyout is open but unseen, with that icon under the pointer
  (`tray_icons/ready.rs`): some apps first ask where their icon is, and do nothing while it is shut.
- The text Windows has for an icon shows under the pointer.
- Looks: 4 columns of 40, icons of 16, padding 8, radius 18.

## The apps' own menus

`muelle-shell/src/app_menu.rs`, on a thread of its own:

1. Send the right click. Any standard menu (`#32768`) of that app is made see-through and moved off
   the display as soon as it exists.
2. Read its rows (text, tick, greyed out, submenus), then close it.
3. Show them as a Mac menu.
4. On a choice, open the app's menu again unseen, check that the row is still there with the same
   text, and choose it there. So the app does exactly what it would have done.

Menus that the app draws itself are read through UI Automation (`app_menu/drawn.rs`), if they are a
window of the app's own, have names for all rows, and no submenus. Browser engines are never asked:
they would keep their accessibility running from then on.

What cannot be read is given back to the screen, and the tray stays open behind it until something
else comes to the front. The log says why ("menú propio").

Windows' menu fade is off for as long as we touch an app's menu (`unfading.rs`): taking a menu away
in the middle of it left every fading menu of the PC blank white until the next sign-in.

## Checks

- Unit tests: measures, layout, clicks per protocol version, columns, where things open.
- On a desktop nobody sees, with a stand-in app: reading, choosing (also in a submenu), a changed
  menu, rows without text, and for how long the original could be seen.
- Pictures of both menus and of the tray, dark and light.
- Never done by a test: clicking the owner's real tray apps.

## Font

Segoe UI for now. Inter needs a download, which the owner is asked about first.
