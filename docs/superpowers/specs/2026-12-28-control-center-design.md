# Control center: design (2026-12-28)

Approved by the owner on 2026-12-28 ("Build it"), with the Session Desk tile showing one card at a time.

## Why

The owner makes music and plans it as cards in Session Desk, their own program. They want the next card one
click away, without opening Session Desk, together with the few switches they really use. The look is the
macOS control center: a glass panel under the menu bar's control center icon.

## What it is

A panel about 330 × 531 px under the icon, top to bottom:

1. **Session Desk** (this comes first), on three shelves like its app icon: tabs *Next up*, *Recent*, *Notes*;
   what they show; and a field to add a card.
2. Four round switches, two by two as on iOS: dark mode, lyrics, clock, night light. Beside them the work timer.
3. Volume, with the output and each app's own volume folded away.
4. Brightness of the HDR screen (Windows' "SDR content brightness").

A left click on the icon opens it, and another closes it; a right click opens Windows' own quick settings, as a left click did before.

### The shelves

Chosen by the owner on 2026-12-28 out of three concepts ("A. Shelves", with the outer shelves a little darker as in
"B. Keys", and with clock and note symbols):

- Two engraved cuts go across the whole tile. All of it is the panel's glass; the top and bottom shelves are a little
  darker than the middle one.
- Top: an arrow, a clock and a note above *Next up*, *Recent*, *Notes*, with a small bar under each that lights up for
  the chosen one.
- Bottom, on every tab: the song's cover, the text field, and a round green dot with a "+" in a darker green. It is green
  while Session Desk runs and dark when it is not; then a click starts it. No glow, and only a gentle shade from top to
  bottom (the owner found the first one too much like a ball).
- No Session Desk logo.

### Next up

- One card: cover with the song's initials, song, column, "1 of 6", the title in up to three lines, and
  *Done*, the timer, *Not now*.
- Order: the song open in FL Studio first (when it can be told), then songs as last touched. Within a song:
  the card marked `next` first, then columns that are in the way (`kind: "way"`), then the others as they stand,
  never *Done* or *Ideas* (Session Desk's own rule, `pnNext`).
- *Not now* skips a card until every other one has been skipped, or the panel is closed.
- *Done* ticks it: green for a moment, during which a second click takes it back, then the next card.
- The timer runs for the card's own length (25 minutes without one). It is the menu bar's one timer.
- Clicking the title or the cover opens Session Desk on that song.

### Adding, Recent, Notes

- Typing goes straight into "Add to <song>"; Enter adds the card to that song. The cover beside the field opens
  a search among all songs.
- *Recent*: work sessions, cards ticked in the last day, and cards added, newest first. A ticked card can be
  put back here. Times that are not known are never guessed: such a card is left out.
- *Notes*: the songs with notes, and a note in full. Reading only.

### When Session Desk is not running

The last cards seen stay, greyed out, and the light is dark: a click on it starts only its helper (`--quiet`).

## The link

Session Desk's pipe, described in its own repository (`local/muelle-link.md`, `local/bridge-step-1-design.md`):
one JSON object a line, `v` = 1. Muelle uses `watch`, `notes`, `tick`, `add` and `open`. Fields it may send but does
not have to: a card's `next` and `size`, a song's `files`, and `recent`.

## Goals and limits

- Nothing runs while the panel is closed: no connection, no timer, no polling. Open, it waits for news.
- The panel never freezes the dock: the pipe is read and written on threads of its own, with time limits.
- Song names, cards and notes are never logged and never written to disk by Muelle.
- The notch stays as it is, and so does Caffeine. The work timer's place is here: the menu bar shows it only while
  it is under way, unless "Work timer always in the Notch" is on in Settings.
- Not in it: Wi-Fi, Bluetooth, wallpapers, screenshots, now playing, lock, sleep, Do Not Disturb.

## Approaches

| | For | Against |
|---|---|---|
| **A glass window of its own, drawn as the rest of Muelle** (chosen) | Same glass, springs and text; no cost while closed; takes the keyboard cleanly | The text field has to be written |
| A web page in a window | Quick to make | A browser process for a panel; another look |
| Inside the menu bar's window, as the notch's panels | No new window | The bar's window is the notch's: more risk for what works |

## Order of building

1. The link, the panel's window and the Session Desk tile. The owner tries it against Session Desk's test copy.
2. Switches and timer.
3. Volume of each app, output, HDR brightness.

Each part is tried by the owner before it is committed.
