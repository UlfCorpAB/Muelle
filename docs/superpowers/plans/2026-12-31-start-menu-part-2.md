# Start menu, part 2: search everything, and the right-click menu

**Goal:** typing in the start menu also finds files, folders, Windows' settings, the power commands and sums, and a
right click on an app changes it. **Spec:** `../specs/2026-12-31-start-menu-design.md` (Search, The apps).
Done in one go in this session, by the one who wrote part 1. Committed once the owner has tried it.

## Constraints

- What is typed or found is never logged, saved or sent. No test prints a file name.
- Nothing of it runs while the panel is closed. The thread that asks for files ends with the panel.
- A newer letter drops the older question. What is on screen does not jump: an answer changes the page in place, and
  what is lit stays lit.
- Restart, Shut Down and Sleep are never lit by themselves unless their whole name was typed.
- English only, in `strings/en.rs`. Clippy with `-D warnings`.

## What was measured (the owner's PC, counts only)

- `CONTAINS(System.FileName, '"mix*"')` finds every name with a word that begins so, also after `_`; 25 to 45 ms.
  `LIKE '%mix%'` takes 100 to 140 ms and adds the middles of words.
- The newest 200 of "read" are nearly all in program folders. Excluding those in the question takes 2.7 s, so more
  rows are asked for and sorted here.
- The words found inside a file are in Windows' summary of it one time in four.

## Parts

1. **Opening**: straight up from the dock (`opens_from`, `app/start_panel.rs`).
2. **Sums**: `muelle-core/src/sums.rs`, `answer(typed, comma: bool) -> Option<String>`: `+ - * / ^ ( )`, `x × ÷`, percent as
   calculators have it (200 + 10% = 220). A date is no sum. The PC's own decimal sign.
3. **Files**: `muelle-shell/src/file_search.rs`: `FileSearch::start(tell)`, `ask(&str)`, `take() -> Option<Answer>`;
   `Answer { typed, files, folders, whole }`, `Found { path, name, changed, inside, opener }`. Four questions: names of
   documents, folders, words inside (from the third letter), other names. Told twice: after the first two, and at the end.
   `ranked` puts documents and projects first, then what has it inside, then samples and program files.
4. **Settings pages**: `apps/dock/src/start_panel/pages.rs`: name, address, other words for it.
5. **Results**: `start_panel/results.rs`: `Kind` (the tabs while typing), `Results::of(..)`, `Row`; `layout::found` places
   the parts; `view.rs` draws rows with a second line and a date, and has the two sets of tabs.
6. **Right click**: `app/start_panel/items.rs`: Open, Keep in Dock, Change Icon…, Move to Group, Hide; on a file: Open,
   Show in File Explorer. Groups and hidden apps are kept in `start-menu.json` (`book.rs`).
7. Every test, pictures of each new page, clippy, a build to try, `CLAUDE.md` item 35.

## Most likely to bite

- A quote, `%` or `*` typed: only letters and digits reach the question.
- Windows' search switched off or broken: the rest still answers.
- A file that is only in the cloud must not be downloaded to look for words in it.
- A file type that no app opens: Windows asks which one.
- The panel closed, or something else typed, before the answer comes.
