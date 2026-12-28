# Control Center, Part 1 (Session Desk Tile) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** A glass panel under the menu bar's control center icon that shows, ticks, times and adds Session Desk's cards.

**Architecture:** A new crate, `muelle-desk`, holds the cards' model, its rules and the pipe client (threads, time
limits). In the dock, `control_center/` holds a pure state machine (`tile`), a pure layout (`layout`), a text field
(`field`), the drawing (`view`) and the window; `app/control_center.rs` connects them to the app.

**Tech Stack:** Rust, `windows` 0.62 (Composition, Direct2D, named pipes with overlapped I/O), serde_json, chrono.

**Spec:** `docs/superpowers/specs/2026-12-28-control-center-design.md`

## Global Constraints

- Nothing runs while the panel is closed.
- Pipe: `\\.\pipe\session-desk`; the test copy's `\\.\pipe\session-desk-test`. Request at most 64 KB, one JSON line.
- A new card's title: one line, at most 500 characters. Its key: 8 to 40 ASCII letters or digits.
- `next`, `size`, `files` and `recent` may be missing. A missing time is never guessed.
- No song name, card or note in the log or on disk.
- No new outside dependency. `cargo clippy -D warnings` and `cargo fmt --check` stay clean; `spikes` compile.
- Texts in all eight languages. Comments and names in the style of the code around them.
- Nothing is committed before the owner has tried it.

## Review Focus

1. Session Desk quits, or hangs, while the panel is open: the cards grey out within 3 s, the dock never waits.
2. A card is ticked, moved or deleted in Session Desk while it is the one shown: the next one takes its place.
3. The same click sent twice, or an answer that never came: a card is added once (same key).
4. Titles of 500 characters, emoji, right-to-left text, and song names of 40: nothing leaves its place.
5. Closing by Escape, by a click elsewhere, by the icon, or because the display changed: the focus goes back, and
   no thread or handle is left.

---

### Task 1: The cards and their rules

**Files:** Create `crates/muelle-desk/{Cargo.toml,src/lib.rs,src/model.rs}`.

**Produces:** `Desk { songs: Vec<Song>, others: Vec<Song>, recent: Vec<Session> }`, `Song { id, name, files, columns }`,
`Column { name, kind, cards }`, `Card { id, title, done, next, size: Option<u32>, note, added, done_at }`,
`Desk::up_next(&self, open: Option<&str>) -> Vec<Up<'_>>` (`Up { song, column, card }`), `Desk::song(&self, id)`,
`Desk::find(&self, words) -> Vec<&Song>`, `Desk::happened(&self) -> Vec<Happened<'_>>`, `Desk::open_in(&self, file)`.

- [x] Tests first: the order of `up_next` (way first, `next` first, Done and Ideas left out, open song first);
  missing fields; unknown fields ignored; `happened` newest first without cards that have no time; `find` ignores
  case and accents' case (`ÅÄÖ`), songs with open cards first; `open_in` by `files`, else by name.
- [x] Implement; `cargo test -p muelle-desk` passes.

### Task 2: The pipe client

**Files:** Create `crates/muelle-desk/src/{pipe.rs,link.rs,program.rs}`.

**Produces:** `Link::open(place: Place, tell: impl Fn() + Send + Sync + 'static) -> Link`, `Link::ask(&self, Ask) -> u64`,
`Link::news(&self) -> Vec<News>`; `Ask::{Notes, Tick { song, card, done }, Add { song, title, key }, Show { song } }`;
`News::{Desk(Desk), Gone, Notes(Vec<Note>), Answer { id, result: Result<(), Refused> }}`; `Place::{real(), test(exe)}`,
`Place::start(&self) -> Result<()>`. Dropping the `Link` ends its threads within 1 s.

- [x] Tests first, against a small server in the test (its own pipe name): the first `watch` answer; a second one;
  the server going away gives `Gone` and coming back gives `Desk` again; a server that never answers gives an
  error in 3 s; drop while reading ends at once; an answer of 2 MB in pieces; not JSON gives `Gone`, not a panic.
- [x] Implement with overlapped reads and writes that also wait for a stop event.
- [x] Ignored test `native_test_copy`: reads `desk` and `notes` from the test copy, prints only counts.

### Task 3: The tile's state and the text field

**Files:** Create `apps/dock/src/control_center/{tile.rs,field.rs}`.

**Produces:** `Tile::new()`, `Tile::take(&mut self, News, now)`, `Tile::press(&mut self, Hit, now) -> Option<Do>`,
`Tile::card(&self) -> Option<Up>`, `Tile::later(&self) -> Option<Instant>` / `Tile::on_time(now)` for the moment after *Done*;
`Do::{Ask(Ask), Start, Time { song, card, title, minutes }, StopTime, Close}`; `Field::{typed, key, text, caret, selection, paste}`.

- [x] Tests first: Done → green, second click takes it back, else the next card after 900 ms; Not now goes round;
  adding clears the field and shows the card, a refusal puts the text back; picking a song; notes open and back;
  Gone greys and keeps the cards; Review Focus 2 and 3.
- [x] Field: typing, accents, emoji as one character, Backspace, Delete, Ctrl+Backspace, arrows, Home, End, Shift
  selection, Ctrl+A/C/X/V, line breaks turned into spaces, 500 characters at most.

### Task 4: Layout and drawing

**Files:** Create `apps/dock/src/control_center/{layout.rs,view.rs}`, `apps/dock/src/gfx/control_center.rs` (symbols);
modify `gfx.rs` (`text_brush_lines`, `caret_places`), `scene.rs` (`Theme::for_control_center`).

- [x] Tests first for the layout: every piece inside its tile at 100, 125, 150 and 200%, no two hits overlapping.
- [x] Draw it; ignored tests write pictures (`MUELLE_PANEL_FRAMES`), dark and light, for me to look at.
- [x] Motion: opening spring 460 ms, the tab's thumb, cards sliding, lists scrolling; all on the compositor.

### Task 5: The window and the app

**Files:** Create `apps/dock/src/control_center.rs`, `apps/dock/src/app/control_center.rs`; modify `menubar.rs` (icon:
left and right click on every display's bar), `app/events.rs`, `app.rs`, `app/preferences.rs`, `work_timer.rs`,
`crates/muelle-core/src/work_timer.rs` (`start_for(minutes, now)`), `strings/*.rs`.

- [x] Tests first: `start_for`; the icon's click opens the panel and a right click asks for quick settings; the panel
  stays on its display near the edges.
- [x] Ignored test: a real panel past the edge of the displays, through every state, filmed.

### Task 6: Try it

- [x] fmt, clippy, all tests, `spikes`.
- [ ] A release build against Session Desk's test copy on the owner's PC, handed over with what to look at.
- [ ] After their yes: commit, CLAUDE.md item 30, memory.
