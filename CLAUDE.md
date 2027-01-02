# Muelle (UlfCorpAB fork): notes for Claude

This is the owner's personal fork of [crafter-station/Muelle](https://github.com/crafter-station/Muelle)
(MIT), a macOS-style dock and menu bar for Windows, in Rust, with a Tauri + React Settings app.
Read this first; it picks up where earlier work (in a claude.ai chat) left off.

## Working with the owner

- New to Git, GitHub and build tooling: explain steps plainly and do the Git work yourself.
- Usage matters to them: keep investigations focused, don't poll builds or CI in a loop.
- They judge looks and feel on their own Windows PC and send screenshots. Ask for one when
  tuning visuals rather than guessing.
- A message ending in `//simp` wants a very short reply.
- Commit as `UlfCorpAB` (`356274124+UlfCorpAB@users.noreply.github.com`). They are the only
  person working on this fork: commit straight to `main` unless asked otherwise.
- Since 2026-12-04: commit locally and push to GitHub only when they ask (they batch
  features into one update). `git log origin/main..main` shows what is waiting.

## Layout

| Path | What |
|---|---|
| `apps/dock` | The dock and menu bar (`muelle.exe`): Windows.UI.Composition, Direct2D |
| `apps/settings` | Settings (`muelle-settings.exe`): Tauri, React UI in `src/`, Rust in `src-tauri/` |
| `crates/muelle-config` | `config.json` in `%APPDATA%\Muelle`; `sanitized()` migrates and clamps on load |
| `crates/muelle-core` | Platform-independent layout, magnification, springs |
| `crates/muelle-shell` | Windows shell integration; `log::line` writes `%LOCALAPPDATA%\Muelle\muelle.log` |
| `crates/muelle-desk` | The control center's line to Session Desk (the owner's own program for songs and cards) |
| `crates/muelle-wallpapers` | The gallery's wallpapers: download, check, cache, apply, and the slideshow's next one |
| `spikes` | Experiments that include dock sources with `#[path]`: keep them compiling too |

## Building and checking locally (Windows)

Needs Rust (stable, MSVC, via rustup), Visual Studio Build Tools with the C++ workload,
Node 24 and pnpm 11. The Settings app embeds its built front end, so build that first.

```powershell
cd apps\settings; pnpm install; pnpm build; cd ..\..
cargo build -p muelle                      # the dock
# Try it: stop the installed dock first, then run yours
& "$env:LOCALAPPDATA\Programs\Muelle\muelle.exe" --quit
.\target\debug\muelle.exe                  # reads the same %APPDATA%\Muelle\config.json
# Afterwards: --quit it, and start the installed one again
```

`muelle --restore` gives the Windows taskbar back if a dock dies badly.

Before pushing, what CI runs (`.github/workflows/ci.yml`):

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd apps\settings; pnpm test; pnpm build
```

## Releasing to the owner's PC

- Every push to `main` runs **Publish update** (`.github/workflows/publish-update.yml`):
  version `<upstream version>-ulf.<run number>` (e.g. `0.1.28-ulf.4`), installer signed for
  the updater, signature checked by `scripts/verify_update_signature.py`, GitHub release with
  `latest.json`. Settings then offers the update (and installs it daily on its own when
  automatic updates are on). Takes about 7 minutes.
- Pushes that change only Markdown files do not publish (`paths-ignore`).
- GitHub can pause a fork's workflows "due to the scale of GitHub Actions usage": on 2026-12-22
  pushes arrived but started no run. Only the Actions page says so (the API still lists the
  workflows as active). The owner turns them back on there; pushes made meanwhile need a new
  push, or Actions → Publish update → Run workflow.
- Other branches run **Test build**: an unsigned installer as a run artifact.
- The updater points at this fork (`apps/settings/src-tauri/tauri.conf.json`, and `RELEASES`
  in `src-tauri/src/main.rs`) and trusts only this fork's key. Its private half is in the
  repository secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`
  (the owner keeps a copy). Never commit key material.
- Direct link to the newest installer:
  https://github.com/UlfCorpAB/Muelle/releases/latest/download/Muelle-Setup.exe
- Official upstream releases no longer reach the owner; merge upstream by hand when asked.

## What this fork has changed so far

1. **Smoother magnification** (`apps/dock/src/app/input.rs` `aim`, `FOCUS_OMEGA` in `app.rs`):
   the magnification wave follows the pointer through a critically damped spring stepped
   per display refresh, so icons accelerate and decelerate like macOS. Drawn positions use
   `focus`; hit testing uses the real `cursor`.
2. **Updates from this fork** (see above).
3. **macOS glass themes** for the dock and menu bar:
   - Settings → Glass: Theme (Frosted Glass = macOS up to Sequoia, Liquid Glass =
     Tahoe), Mode (Automatic/Light/Dark), Transparency 0–100% (50 = the macOS look),
     Corner radius 0–100% (100 = fully round ends; default 60 = 30% of the dock's depth,
     the same for both glasses).
   - Config: `appearance` (`frosted`/`liquidGlass`), `appearanceMode`, `transparency`,
     `dockCornerRadius`. Older themes (auto/light/dark/clear) migrate in
     `Appearance::migrated`, called from `Config::sanitized`.
   - Dock side: `apps/dock/src/appearance.rs` (process state → `Look`, which carries
     `transparency`), `apps/dock/src/scene.rs` (`Theme::new`/`for_bar` hold all the
     numbers: tints via `at_transparency`, hairlines `outline`/`rim`/`glow`, `frost`,
     `vibrancy`, `roundness`; `GlassSurface` draws the edge lines), and
     `apps/dock/src/gfx/vibrancy.rs` (a Direct2D colour-matrix composition effect over the
     host backdrop: saturation, and partial frost for liquid glass; falls back to the plain
     backdrop and logs "vibrancia no disponible" if Windows refuses it).
   - Menus and pop-ups keep the plain blur and their own density, whatever the slider.
   - The Settings previews (`apps/settings/src/visuals.tsx`, `glassStyle`) mirror the dock's
     numbers: change both together.
   - The looks were designed with an offline simulation, never seen on Windows by Claude.

4. **iOS-style notch and player** (all in `apps/dock/src/menubar.rs` unless noted):
   - With the Notch style, the notch itself grows into the Music and AI usage panels
     (`NotchShape`, `NotchBody`, `Morph`): a rounded-rectangle clip springs out of the
     notch (width leads, height follows) with the notch's curved shoulders riding along,
     and shrinks back on close (`dismiss_island` → `PANEL_CLOSE_TIMER` →
     `finish_panel_close`). Everything runs on the compositor; a rebuild mid-animation
     carries it on via `SetProgress`. Bottom corners 30 px (`NOTCH_PANEL_RADIUS`).
     The pointer leaving an open panel waits `LEAVE_GRACE_MS` (2 s, `leave_island` /
     `return_to_island`), then it drifts shut slowly (`NotchMotion::Drift`, 900 ms);
     clicks and Escape still close briskly (`NotchMotion::Close`).
   - Panel material: `Config::menu_bar_island_material` (`black` default, `frosted`);
     frosted melts from the notch's black into glass (`NotchShape::veil`).
   - Player layout as on iOS (`draw_player`, `PLAYER_*` constants): rounded-square art
     (album art is now kept square, `imagery::square`; bar covers clip it round),
     scrolling titles (`marquee`), waveform (`Waveform`, persists across rebuilds to ease
     between playing and paused), 6 px timeline with "−0:15", solid symbols drawn in
     `Gfx::media_symbol`, press bumps, play/pause swap, sliding between apps with page
     dots (`PlayerMotion`).
   - Output button → a frosted menu drawn inside the bar window (`draw_output_menu`,
     row highlight in `hover_output`). Switching uses the undocumented `IPolicyConfig`
     (`crates/muelle-shell/src/audio_outputs.rs`); on failure it opens Sound settings.
     Hidden outputs: `Config::menu_bar_hidden_outputs`, chosen in Settings → Music player →
     Sound outputs (`audio_outputs` Tauri command).

5. **Pets: the crab, the capybara and Olga** (`apps/dock/src/mascot.rs`): the cat, fox,
   mochi and girl were removed; a config naming one reads as the crab (`serde(other)`).
   Olga is a pug from the owner's own sprite sheet, snapped to a grid (~11 px a cell):
   whole frames on one 30×26 canvas, feet on the bottom row (`OLGA_*`, `olga_frame`;
   colours `q` `G` `N`). Sitting at rest, "!!" when happy, wink and heart in love, back
   turned when sad, eyes shut to blink/sleep; trots side on (runs when happy). Pets can
   now differ at rest and walking: `Gait` (`Still`, `Stride`, `Step`) replaced the old
   step flag, and `Pet::frames` gives whole frames. Pets turn to the way they walk:
   `Pet::facing` (`mirrored`), a mirrored `facing` layer in acts and the companion.
   The Settings preview (`apps/settings/src/mascots.ts`) is her excited frame.

6. **Change an app's icon** (dock right-click → Change Icon… / Restore Original Icon):
   `crates/muelle-shell/src/custom_icons.rs` keeps a PNG copy of the chosen picture, so
   app updates cannot undo it.

7. **Synced lyrics** (`apps/dock/src/lyrics.rs`, drawn in `menubar.rs`): from LRCLIB
   (`lrclib.net/api/search`, no key), timed by the media session's timeline (SMTC).
   - Only songs with an album are looked up (so videos are never sent); titles are never
     logged. `choose()` ranks entries by exact title, closeness of length and agreeing
     timing, because LRCLIB's listed lengths are unreliable and Spotify's crossfade
     shortens the reported one by ~3 s. Earlier/Later nudges are saved per song in
     `%LOCALAPPDATA%\Muelle\lyrics.json`.
   - In the Music panel: a scrolling strip under the player (`draw_lyrics`, `LYRICS_*`).
   - Live line in the menu bar beside the notch (`draw_live_line`, `LIVE_*`): a pill
     whose right end follows the notch's shoulder (`Gfx::snug_pill_mask`); click opens
     the Music panel. Hover shows a slide-away button that tucks it behind the notch
     (`lyrics::tuck`, a `lyrics-tucked` file); tucked, hovering the notch slides out a
     notch-shaped mic tab that brings it back.
   - Each part has its own switch: `Config::player_lyrics`, `Config::menu_bar_lyrics`
     (both default on, so a config saved by an older Settings without them means on).
   - Mirrors on other displays get the timeline forwarded (`lend`) to stay in sync.

8. **Taskbar strip freed** (`taskbar::holds_stale_space`/`free_stale_space`): when one dock
   hands over to the next, Explorer can keep the hidden taskbar's 48 px out of the work
   area although auto-hide is on, so maximized windows stop short. The dock checks 1.5 s
   and 6.5 s after taking the taskbar over, and on edge entry, then toggles auto-hide
   off and on (at most every 5 min). Explorer may take a few seconds to let go.

9. **Folders unfold on the compositor** (`apps/dock/src/group_view.rs`, `unfold`): the apps
   of an opened group slide and fade in with keyframe animations that the system compositor
   runs at the display's refresh rate; a 16 ms timer used to step them (~64 updates a second
   at best). The timer now only lights the app under the pointer.

10. **Genie without the flash** (`apps/dock/src/flight.rs`, `app/activation.rs`):
    - The window vanishes before the dock hears of a minimize, so the dock arms the genie
      ahead of time (`Armed`, `arm_minimize`): on the press of a minimize button (released
      ~100 ms later), or when it minimizes a window itself. The stand-in (a live DWM
      thumbnail) is up and the screen copy under way before the window goes.
    - Presses come from a low-level mouse hook on its own thread (`apps/dock/src/press_watch.rs`),
      off while an app runs full screen. `tracker::corner_press` decides what was pressed:
      Windows' own buttons by DWM's caption button bounds or WM_NCHITTEST; buttons an app
      draws itself (Discord, Firefox, Steam, Photoshop answer "client area") by a band along
      the top edge, 46-150 px from the right. A press there on something else is taken down
      unseen: on release + 300 ms, or at once if the window moves, hides, or its app shows
      another window (a WinEvent hook on that app, only while armed).
    - Not armed: keyboard minimizes (Win+Down) and apps minimizing themselves still flash
      for a frame or two. A minimize right after an unrecognized corner press logs
      "genio sin aviso" with where the press was.
    - The stand-in and the copy use the visible frame (`tracker::rect_on_screen`): DWM draws
      a thumbnail without the invisible borders, so drawn over the whole window rect it came
      out 14 px wider and 7 taller. Maximized: the work area.
    - Restore pictures (`Snapshot`) are packed by runs (`Packed`) and kept up to
      `SNAPSHOT_BYTES` (48 MB) instead of 4 windows. Windows minimized before the dock
      started or all at once (Win+D) have none and restore with Windows' animation
      ("restaurar sin genio" in the log).
    - A restore's last frame stays up until the window has restored and painted
      (`tracker::still_painting`, up to `SETTLE_LIMIT`): FL Studio needs ~340 ms.

11. **Claude usage from the desktop app** (`apps/dock/src/usage.rs`, `fetch_claude`): the CLI's
    token in `~/.claude/.credentials.json` only stays fresh while the CLI runs, so with only the
    desktop app open the API gave 401s. Now an expired token is not even sent, and the dock
    falls back to the desktop app's own notes: `plan-usage-history.json` in
    `%LOCALAPPDATA%\Claude-Data\<package>\` (Store install) or `%APPDATA%\Claude\`, samples
    `{t, u: {fh, sd}}` (5 h and 7 d %) written every 15 min while it runs; used if under 40 min
    old. They carry no reset time, so `merge` keeps a known one still ahead. "Not updated"
    now shows after 20 min instead of 5.

12. **Move Window to This Screen** (right-click a window preview; approved 2026-12-07):
    `App::preview_menu` (`app/previews.rs`, `MenuTarget::Preview`, `CMD_MOVE_TO_SCREEN`)
    → `Outside::MoveToScreen` → `crates/muelle-shell/src/window_move.rs` on its own thread
    (it waits for the window's app; a hung one is left alone), then `launcher::activate`.
    - The window goes to the display under the pointer, centred in its work area: the same
      size to the eye (scaled by the DPI ratio), clamped to the work area, what shows of it
      centred (invisible borders measured on each pass). Up to 4 passes, because an app that
      changes DPI resizes itself after the first move; one that keeps its own size is
      centred as it is.
    - Maximized: `SetWindowPlacement` maximized with its restore rect on the new display;
      if Windows leaves it where it was, it is restored onto the display and maximized there.
      Minimized: restored straight onto the display. Failures log "mover ventana".
    - Window placements count from each display's work-area corner (as PowerToys
      FancyZones found), not the primary display's.
    - Task Manager and anything else running as administrator cannot be moved (2026-12-23): Windows
      refuses it to an ordinary program ("Access is denied") and drops keys sent to such a window
      too, so Win+Shift+Arrow only works from the owner's own keyboard. `bring_to_screen_at` brings
      it to the front where it is. Moving it would take a Muelle with administrator rights.

13. **Show Desktop button** (the dock's own trailing end; approved 2026-12-16): a full-depth
    segment past a straight seam, the bottom end on a side dock. Click = `Outside::ShowDesktop`
    (Win+D, so a second click brings the windows back). No magnification, label or dragging.
    - Layout (`crates/muelle-core`): `Layout::end_button`/`add_end_button`, length
      `end_button_length` (36% of the depth, never less than the corner radius). It lies past
      `elastic_width`, so the wave is the same with or without it. Hit test
      `Magnified::end_button`/`on_end_button` (down to the screen edge, 5 px halo).
    - Drawing (`scene.rs`): `EndButton`, a child of the glass, so the glass's outline cuts its
      corners at any radius; the rim goes on over it. Looks per theme in `ButtonLook`
      (`Theme::new`): seam, lip, rest relief, hover, pressed; light glass past 75%
      transparency lights up instead of shading. Hover/press fade on the compositor
      (`BUTTON_IN_MS`/`BUTTON_OUT_MS`).
    - Input (`app/input.rs`): `App::on_button`, `past_button`; `aim` clamps the wave to the
      icons' end, and the button keeps the magnification as it finds it, so it never moves
      from under the pointer. A press holds `SHOW_DESKTOP_ID`; sliding off lets it back up.
    - Settings previews: the `<b />` in `MINI_ICONS` (`visuals.tsx`) and its CSS.

14. **Glass on Windows 10** (the owner's laptop; they saw it working there 2026-12-18):
    `system::enable_backdrop` (`crates/muelle-shell/src/system.rs`) turns the host backdrop
    brush on for every window of ours. Windows 11 has `DWMWA_USE_HOSTBACKDROPBRUSH`;
    Windows 10 gets the undocumented `SetWindowCompositionAttribute` with accent state 5,
    which paints nothing itself (state 3 blurs the whole window). If Windows refuses it, the
    dock goes solid as before (`BACKDROP_REFUSED`).
    - At startup the log says why the dock is glass or solid: the line "cristal: sí/no" with
      the Windows build, transparency effects, energy saver and whether the call was taken.
    - Testing a build on another PC: opening a second `muelle.exe` only restarts the dock
      already running, so `--quit` that one first. Settings opens only from a
      `muelle-settings.exe` next to the dock's own file.

15. **Start and Search above the dock** (`crates/muelle-shell/src/start_menu.rs`, Windows 11
    only; seen working on build 22000 on 2026-12-19): Windows places both to clear its own
    48 px taskbar, so they opened over the dock. Their windows (CoreWindows of
    `StartMenuExperienceHost` and `SearchHost`, which only FindWindowEx lists) can be moved
    from outside and stay put while hidden, so `keep_above` moves them ahead of time, at the
    end of each dock rebuild (`rendering.rs`), and they open in place.
    - Their lower edge goes to the resting dock's top; they keep a 12 px margin inside. Start's
      window fills the display, so it gets shorter; Search's is the panel itself, so it moves up.
    - Only a bottom dock, on the display it is on, and also while it is hidden. `refresh` runs
      when either shows or hides, in case Windows placed it again. Quitting puts them back.

16. **The menu bar is called "Notch" in Settings** (2026-12-21): only
    the texts in `apps/settings/src/i18n` changed; the code and `config.json` still say
    `menuBar`. The dark notch is pure black (0, 0, 0) and solid, for OLED displays, closed and
    grown into its Black panel (`notch_fill`), unless "Full black notch" is off
    (`Config::menu_bar_oled_notch`, on by default): then it is dark glass as before. The
    bubble style (`bubble_fill`) and Light mode kept their colours.

17. **Scrolling the volume slider** (2026-12-21, `scroll_volume` in `menubar.rs`): the wheel
    anywhere on the slider's pill (`volume_area`), beside the player or under the speaker,
    changes the volume by 5% a notch, 1% with Shift (`VOLUME_STEP`, `VOLUME_FINE_STEP`).
    `wheel_percent` adds up a touchpad's small steps. It writes through the drag's 33 ms
    timer, starting from the endpoint's own volume, because the bars on other displays do not
    hear every change.

18. **Clicking the player opens its app** (2026-12-21): the artwork, title and artist in the
    Music panel (`IslandAction::OpenPlaying`, `playing_at`) bring the app playing to the front
    (`App::open_playing`, `app/activation.rs`) and close the panel.
    - `crates/muelle-shell/src/media_source.rs` tells which app: Windows' name for a session is
      a file name for Spotify (`Spotify.exe`), a hash for Firefox, `MSEdge`... It is resolved
      to the program once per session, on the media thread.
    - Of a browser's windows, the one with the song in its title (its tab is in view), or else
      all of them. A tab that is not in view cannot be switched to from outside.
    - With no window (Spotify closed to the notification area) the app is opened.
    - `MUELLE_MEDIA_SOURCES="Spotify.exe|MSEdge" cargo test -p muelle-shell -- --ignored
      --nocapture native_media_sources` shows what a name resolves to.

19. **The artist opens their Spotify page** (2026-12-21): with Spotify playing, the artist in the
    Music panel is a link of its own (`IslandAction::OpenArtist`, `ArtistLink`), underlined
    under the pointer (`hover_artist`). A click brings Spotify forward and, off the dock's
    thread (`open_artist_page` in `app/activation.rs`), asks Spotify's Web API what is playing
    and opens `spotify:artist:<id>`, or a `spotify:search:` for the name when it cannot (not
    connected, offline, a skip the API has not caught up with). Album art and title still only
    open the app.
    - `crates/muelle-spotify`: the owner's Personal app in Spotify's developer dashboard
      (`CLIENT_ID`; redirect URI `http://127.0.0.1:8000/callback`, the sign-in listens on any
      free port, which PKCE allows). Authorization Code with PKCE, no client secret; scope
      `user-read-currently-playing` only. Personal apps need the owner to have Premium.
    - Settings → Music player → Spotify connects (`spotify_connect`: the browser approves, a one-time
      listener on 127.0.0.1 takes the code) and disconnects. The sign-in lives in
      `%LOCALAPPDATA%\Muelle\spotify.bin`, encrypted for the Windows user (DPAPI), never in
      `config.json`. A refused renewal marks it expired, and Settings offers Reconnect.
    - Song and artist names are never logged.
    - Seen working on the owner's PC 2026-12-21. The search fallback shows spaces as `+` in
      Spotify's search box (the dock sends `%20`); not looked into.

20. **Uninstalling keeps what the user made** (2026-12-22): running the installer over an
    installed Muelle offers "Uninstall before installing" first, and the uninstall used to
    delete all of `%LOCALAPPDATA%\Muelle`: on 2026-12-21 that lost the owner's chosen icons
    (rebuilt from the originals in their Downloads), Spotify sign-in and lyrics timing.
    - Now `MUELLE_REMOVE_LOCAL_DATA` (`apps/settings/src-tauri/installer/hooks.nsh`) deletes
      only the icon cache and the logs, unless "Delete the application data" is ticked. New
      files there are kept by default: name one in the macro only if Muelle makes it again.
    - The uninstaller that runs is the *installed* version's, so one older than this still
      deletes everything. Updates from Settings never uninstall.
    - `scripts/Test-UninstallKeepsFiles.ps1` runs the real macro on made-up folders. It needs
      NSIS; `-MakeNsis` takes a path, and electron-builder's copy works
      (`%LOCALAPPDATA%\electron-builder\Cache\nsis\nsis-3.0.4.1\Bin\makensis.exe`).

21. **A dock per display, and the other display's apps** (approved 2026-12-23): there is one
    dock window, which moves to the display pointed at; now its contents change with it.
    - `apps/dock/src/app/displays.rs`, `Roster::apps_on`: the main dock (the primary display,
      or the one chosen in Settings) has the pins, recents and apps open there; any other has
      only Start and the apps open there. A pin open only elsewhere has a hollow dot
      (`Entry::away`, `scene::indicator`) and a click still reaches its windows; otherwise an
      icon stands for the windows on its own display (`shown_windows`). With one display
      nothing changes.
    - Right-click on the Show Desktop button slides out the apps open on the other displays
      (`apps/dock/src/app/drawer.rs`, `Role::Away`, ids `muelle:away:<app>`). Core:
      `Layout::add_drawer` (its `open` and `lean` live in the layout, so every `magnify` call
      agrees; shut equals the dock without it). It folds on another right-click, on picking a
      window, or `FOLD_DELAY` (0.5 s) after the pointer leaves it, even for the rest of the
      dock; its previews count as being on it. With nothing open elsewhere, the dock's menu
      says so.
    - Resting on one shows its window where it is (`apps/dock/src/peek.rs`): a click-through
      window of ours with a live DWM picture over that display, dimmed by `DIM`. The window
      itself is never touched. A click brings it here (`Outside::MoveToScreen`, item 12).
    - The weather card steps aside while the drawer is out.
    - The drawer's icons come from behind the dock's own part: `scene::DrawerLayer` cuts them
      off at the seam. The shadow keeps to the dock's own part (`Scene::shadow`).
    - The dock's window lies along the whole screen edge (`canvas`, `app/rendering.rs`). Keep it
      from following the dock's ends: Windows moves a window a frame before it shows what
      changed inside, so the dock jumped sideways for a frame when the drawer had shut.

22. **Clock widget on the desktop** (approved 2026-12-23, as a widget): a round-cornered analogue
    clock above the wallpaper and icons and below every app. `apps/dock/src/clock.rs` (windows,
    fades, hands), `clock/placement.rs` (grid and corners), `gfx/clock.rs` (artwork),
    `app/clock.rs` (life cycle, drag, menu); angles in `crates/muelle-core/src/clock.rs`.
    - Two windows: a click-through one over every display draws (the clock moves inside it, in
      step with the compositor), and an invisible one of the card's shape takes the mouse.
    - `crates/muelle-shell/src/desktop_layer.rs`: `Keeper`, on a thread of its own, puts them and the
      lock-screen clock (item 23; one keeper for both, held in `app/desktop.rs`) right above the
      window with the desktop's icons (`WorkerW` or `Progman`, looked up every time) whenever the
      order changes. Win+D raises that window over everything, so the clock is away
      for 0.3-0.5 s. A click on the desktop raises it too, for under 20 ms: so the keeper waits
      `RAISED_MS` (60 ms) before following it up, whenever the icons are over any of them
      (`Step::Move::buried`): doing so at once put the clocks over every app for ~100 ms. `DeferWindowPos` is no use here: it refuses `SWP_NOSENDCHANGING`, and then none
      of the clocks is ever shown (`native_keeper_should_show...` tests that). Owned by `Progman` it stays buried; owned by the icon window it would tie the
      dock's input to Explorer's (`spikes/src/bin/spike_desktop_layer.rs`).
    - The hands turn on the compositor (no measurable CPU). `Pace`: `Sweep`; `Minutes` without the
      second hand in energy saver, full screen or with animations off; `Rest` while covered.
    - Quiet (grey glass) while an app is in use. Click: Windows' Clock app, or Date & time settings
      without it. Sizes only in its right-click menu; its switch is in Settings → Clocks.
    - Config: `desktopClock` (on), `desktopClockSize`, `desktopClockPlace` (the dock's own). Muelle
      0.1.28-ulf.18 and older drop them when they save.
    - Never tried: Explorer restart, wallpaper or display changes, full screen, energy saver,
      Windows 10.

23. **Lock Screen clock on the desktop** (2026-12-23, from the owner's macOS screenshot): the date
    and the time in large numerals on the primary display, behind every window; clicks go through
    it. Settings → Clocks: switch, eleven styles, four places, three sizes.
    - `apps/dock/src/lock_clock.rs` (the window, how signs change), `lock_clock/placement.rs`
      (sizes and places), `app/lock_clock.rs` (life cycle; one timer a minute, no animation in
      between), `gfx/lock_clock.rs` (`Measures` per style, the two glass styles), `gfx/lock_faces.rs`
      (`Design::block`: where every sign and line of the date goes, for all styles), `gfx/lock_plain.rs`
      (the six in one plain ink), `gfx/lock_styles.rs` (Flip, Horizon, Bricks), `gfx/numerals.rs` (the
      numerals) and `gfx/tall.rs` (Tall's own). All drawn here: no Apple artwork, and no Apple font (its
      licence allows mock-ups only).
    - **The six plain styles** (2027-01-02; the owner asked for "posh" ones, turned down serif and metal, and meant
      what Apple itself would approve of): `hour` (Big Hour), `stack`, `passing` (Passing Hour: filled as far as the
      hour has gone), `ring` (Minute Ring: a mark a minute, the one in orange is now), `layers`, `tall`. The rules they
      follow: sans-serif, medium to bold, no shadow, frame or ornament, one colour at most and only with a meaning;
      what matters less is frosted glass in the same shape. `LockClockStyle::is_plain` tells them apart.
    - **Their ink** is white, or nearly black where the wallpaper is bright under the clock (`Design::dark`), by itself.
      `crates/muelle-shell/src/wallpaper_light.rs` measures it on a thread (`Ground` in `app/lock_clock.rs`) when the
      wallpaper, the place or the size changes; from a mean of 0.62 on it is dark. `light_of_a_folder` (ignored test)
      prints it for pictures. Settings measures its own small wallpaper the same way (`src/light.ts`).
    - A sign of the time is a `Piece` with a `Part`: `Passed` is the solid copy that Passing Hour cuts off with a clip,
      `Shared` what two sheets of Layers have in common.
    - **In a corner it rises with the dock** (2027-01-02, the owner's choice; `app/lock_clock.rs`): when a
      hidden bottom dock comes out under it, it goes up by as much as needed to stay `GAP` (24 px on their
      display) over the dock, in step with it, and settles back. Its margins at rest are as they were.
      `Spot::rise_over` says how far; the window is tall enough for it and never moves (`lift`). It stays
      where it is when the dock does not reach it, and jumps when a window covers it.
    - The glass styles have six typefaces (`LockClockFont`: `standard`, `rounded`, `stencil`, `serif`,
      `slab`, `rails`), a thickness and a translucency, 0-100 each. `numerals.rs` builds the outlines
      for any thickness from the same few measures; `Design::tone`, `frost` and `milk` (`gfx/lock_clock.rs`)
      hold the material; `Tone` (`gfx/vibrancy.rs`) is its colour matrix. The other styles ignore all three.
    - **Glass** (reworked 2027-01-02) is clear: thin lines where light meets the edge, top left (`LIT`) and
      bottom right (`SPARK`), and a narrow band along the edges with the wallpaper's own colours (`LENS`).
      Before, a wide white haze lay along every edge, and past 55% translucency it was all one saw: the owner
      called it cheap. Keep the edges tight. **Frosted Glass** is matt: always fully frosted, flat, with a
      hairline; translucency only says how white it is.
    - **The 6 is the owner's own pick** (2027-01-02): they found mine scuffed, and its first redrawing worse (one big sweep,
      widest too low: it leaned). They sent a picture of a 6 to copy. Its outline was measured and the curves fitted to
      it (`Strokes::six`, `WIDEST`, `BACK`, `SWEEP`, `HOLE`); `six_should_be_the_one_its_user_chose` holds the Standard
      one at 58% thickness to it. The 9 is the 6 upside down. Every font has it; Rails draws it with a pen (`pen_six`).
      Rounded has an arm of its own (`Strokes::round_six`), from a 9 with a round end that they sent too: a cut and rounded
      arm looked odd. That 9 is its 50% thickness; the thinner and thicker ones were fitted to it (`around`: light, chosen,
      heavy) for an even stroke and an even curve. So for a numeral: measure a good example, do not judge by eye, put the
      two side by side, and look at every digit at several thicknesses after changing a curve.
    - `gfx/corners.rs` rounds the numerals' corners by cutting each off for an arc. Direct2D's own way (grow and shrink
      the outline) took a tenth of a second for a time of day, and the pictures are the same.
    - **The thickness and translucency sliders move the clock at once**: Settings sends each step straight to the dock
      (`show_clock_looks`, the message `Muelle.ClockLooks` in `dock_link.rs`), which draws only the clock
      (`App::show_clock_looks`) and takes all steps that wait as one (`take_waiting`). Saving goes on beside it, and
      does not take the clock back (`keep_clock_looks`). Everything else in Settings is saved 60 ms after the first
      change of a drag, not the last. The window is as wide as the widest thickness needs (`widest_of_all`), so that it
      does not move. `native_lock_clock_should_keep_up_with_a_slider` prints how long a step takes.
    - Settings draws the glass numerals itself from `src/assets/clock/numerals.json`, their outlines
      in steps of ten, and the plain styles from `faces.json`; both written by `scripts/Export-ClockStyles.ps1` too.
    - Both show the wallpaper frosted through the numerals' own shape (`Gfx::shaped_backdrop`, as strong
      as `paint_frost` says); without glass they are drawn milkier.
    - The others: `flip` (the cards turn over, `turn_over`); `horizon` (the sun from 6 to 18, the moon from 18
      to 6: fixed hours, not the real sunrise); `bricks` (drop in). They come in only when a digit
      changes, or when the style is chosen, and only while the clock is in view. Neon, Constellation and Tide
      were removed on 2027-01-02 at the owner's wish; a config naming one reads as `glass` (`serde(other)`).
    - A new style: a variant of `LockClockStyle` (`muelle-config`, `apps/settings/src/config.ts`),
      its `Measures`, its place in `block`, `paint_under`/`paint_over`/`date_ink` (or `is_plain`), then `scripts/Export-ClockStyles.ps1`
      (the dock's code draws the pictures of the gallery in Settings: run it after any change of
      looks), `LOCK_CLOCKS` in `visuals.tsx`, the gallery in `pages/clocks.tsx`, and its name in `en.json`.
    - To look at one over a picture: the ignored test `preview_lock_clock` ("tall! 9:41" is in dark ink). To see a digit change:
      `native_lock_clock_changes_in_every_style` does it in a real window past the edge of the
      displays, and writes the frames (BGRA) to `MUELLE_LOCK_FRAMES`.
    - Config: `lockClock` (on), `lockClockStyle` (`glass`), `lockClockPlacement` (`center`),
      `lockClockSize` (`medium`), `lockClockFont` (`stencil`), `lockClockWeight` (75),
      `lockClockTranslucency` (60).
    - Never tried: Explorer restart, wallpaper or display changes, full screen, energy saver,
      Windows 10.

24. **Windows that stayed always on top** (2026-12-23): apps opened from the dock's *plain* menu came
    up always on top, over every other app until closed.
    - The owner's PC reports a screen reader to Windows (`HKCU\Control Panel\Accessibility\Blind
      Access`, `On` = 1, since 2022), so the dock uses Windows' own menus there, not the drawn ones.
      Such a menu needs its owner to be the active window, and that was the dock, itself always on
      top. Recorded five times of five: menu, then a new window right behind the dock's, marked. The
      same app opened without that menu was not.
    - Since item 32 the drawn menus are used there too; this still holds for `folder_menu.rs` and real screen readers.
    - Why Windows marks it is not known: about 90 tries with stand-in windows or the same app,
      and six on the real dock, never did it. What all five had in common is gone:
      `menu::track_native` gives native menus (also `folder_menu.rs`) a hidden, ordinary owner
      (`MenuOwner`). The owner found all windows normal with it, the same day.
    - `launcher::activate` also puts a window back that was ordinary before it was raised and marked
      after ("quedó siempre visible" in the log). A window its user pinned is left alone.
    - Upstream knows the symptom for Edge and Brave (`recover_browser_z_order`, an opt-in feature).

25. **Steam's icon opens Steam** (2026-12-24): Steam's windows belong to `steamwebhelper.exe`, which
    does nothing when started by itself, so a pin made from an open window opened nothing.
    `tracker::main_program` (used by `normalize_id`) takes the helper for `steam.exe`;
    `adopt_main_programs` (`app/preferences.rs`) moves old pins, recents, groups and chosen icons
    over when the dock starts. Another app with such a helper goes in `main_program`.

26. **Firefox opened a web app instead of itself** (2026-12-24): `pins::launch_target` opens a program
    through a kept or taskbar shortcut that carries arguments, and took the owner's pinned Firefox
    web app (`-taskbar-tab ... https://claude.ai/...`), whose program is `firefox.exe` too.
    `shortcut_in` now leaves out shortcuts of an app of its own (`separate_app`, the rule pinning
    already used), also for jump lists. `native_launch_target` (ignored test) shows what a program
    is opened with.

27. **Wallpaper slideshow, and three wallpapers fewer** (2026-12-24): Settings → Wallpaper
    has a switch and an interval of 5, 15, 30, 45 or 60 minutes.
    - `apps/dock/src/app/slideshow.rs` has the timer, so it goes on with Settings closed. The first
      change comes one whole interval after switching it on; choosing a wallpaper by hand starts the
      wait over, and so does restarting the dock. In the gallery's order, the same on every display.
    - The work is in `crates/muelle-wallpapers` (moved from Settings): `advance` downloads the next
      wallpaper if needed; without a connection it goes on with those already downloaded. Failures
      log "pase de fondos".
    - "Daydream", "Quiet street" and "Evening ride" (ids 15, 16, 18) are gone. Ids are never used
      again: `RETIRED` in `scripts/prepare-wallpapers.py`; `wallpaperNames` goes by place in the
      catalog, not by id. Copies already downloaded stay in `%LOCALAPPDATA%\Muelle\Wallpapers`, so a
      desktop using one keeps it, and the slideshow goes on from its place.
    - Config: `wallpaperSlideshow` (off), `wallpaperSlideshowMinutes` (30; any other number becomes
      the nearest choice, anything else 30).
    - Originals still download from upstream's repository (`ORIGIN`), so a wallpaper added only to
      this fork needs that changed first.
    - Never seen changing a real desktop by its timer.

28. **Caffeine** (2026-12-24): a coffee pot in the menu bar, left of the status items (only the work timer,
    item 29, is further left). A click
    keeps the computer and its displays awake (half full of coffee), another one no longer (empty, faded).
    - Right-click (`apps/dock/src/app/caffeine.rs`): awake for 5, 15, 30, 45 or 60 minutes, then off by
      itself, or until turned off. Choosing a time again starts it over; a plain click has no time.
    - "Custom…" opens a box (`app/caffeine_box.rs`) for 1 to 1440 minutes, or until a 24-hour time
      (tomorrow's if today's has passed): a Windows dialog whose template is built in memory. `native_box_only_accepts...` (ignored test) tries it without showing
      it, and with `MUELLE_BOX_PREVIEW` set to a folder writes pictures of it, dark and light.
    - `crates/muelle-shell/src/caffeine.rs`: a Windows power request (`PowerCreateRequest`), listed by
      `powercfg /requests` as administrator. Released when switched off, when the dock quits or dies,
      and when the menu bar is switched off. Always off when the dock starts; not in `config.json`.
    - Keeps the owner "available" in Teams (`caffeine/presence.rs`): chat apps go by Windows' time since
      the last input, which a power request does not reset (measured). Every 59 s, if nobody touched
      anything for 30 s, F15 is let go of, as the Caffeine app does
      (or the mouse moved by nothing, if Windows dropped the key: seen once, cause unknown). `caffeine::idle` leaves that key
      out: use it, not `GetLastInputInfo`, for whether the owner is there (the break reminder does).
      `native_key_resets...` and `native_thread_presses...` (ignored tests, hands off) measure both. Not tried with Teams itself. No help on a
      locked PC, or with a program running as administrator in front (Windows drops the key).
    - Drawing: `apps/dock/src/gfx/carafe.rs`; `preview_carafe` (ignored test) writes a picture of it.
    - Its tooltip is the bar's only one (`hover_tip`, `show_tip` in `menubar.rs`): drawn in the bar's
      own window, which grows for it only while the pointer is on the button.
    - `native_caffeine_button...` (ignored test) clicks it in hidden bars, a copy on another display
      included.

29. **Work timer** (2026-12-25, the owner chose the "capsule" of three concepts): left of Caffeine, an iOS-style
    icon that grows to the left into a capsule inside the bar: −, minutes, +, an orange Start. No pop-up,
    no tooltip, and nothing of it ever leaves the bar.
    - Opens at 25 minutes every time; steps of 5, from 5 to 120. Running, it shows the time left in orange;
      a click brings out ✕ and pause. At the end "Time's up" pulses until clicked, with one soft chime.
      Another click, a click elsewhere, Escape, or 2 s with the pointer away put it back (`leave_island`).
    - On − and + only the number moves; the unit stands still (the owner asked for that). `step_timer`
      changes that one visual; `film` in the tests checks the unit's pixels. The wheel over the open
      capsule does the same, a step a notch (`scroll_timer`); not once it is started.
    - The contents hang on the capsule's left edge and ride with it, out from behind the icon and back
      (the owner asked for that too): `ride` in `draw_timer`, with a soft edge at the icon (`SOFT`).
      Only a running time stands still, and its buttons come from behind it.
    - `crates/muelle-core/src/work_timer.rs` (steps, countdown), `apps/dock/src/work_timer.rs` (the one
      timer all bars show), `app/work_timer.rs` (a timer a second while it counts, nothing otherwise),
      `menubar/timer_strip.rs` (what stands where), `menubar/timer.rs` (drawing, motion, clicks),
      `gfx/timer.rs` (symbols), `crates/muelle-shell/src/chime.rs` (the chime, made in code).
    - Each bar has its own `Face` in its `Look`: the capsule opens only on the display clicked, the
      countdown shows on all. The seconds are written in place (`write_time`), without drawing the bar again.
    - Short of room (`Beside::place`): first its short form (no "min", Start is a round ▶), then the
      notch and the lyrics glide aside (`glide_island`), then they shrink; at the very worst the app's name
      goes while it is open.
    - The interface font's digits are not equally wide: `Gfx::counting_brush` gives each a cell of its own.
    - Since 2026-12-28 its place is the control center (item 30): the bar shows it only while it is under way
      (`away` in `draw_timer`: still drawn, for the capsule to grow out of its place, but out of sight and reach).
      Settings → Notch → Contents → "Work timer always in the Notch" (`Config::menu_bar_timer`, off) keeps it there.
    - Not kept when the dock restarts; turning the menu bar off cancels it.
    - `native_timer_*` (ignored tests): in hidden bars, and filmed in a real bar past the edge of the
      displays (`MUELLE_TIMER_FRAMES`: a folder for the frames, BGRA). Run each in its own process.

30. **Control center** (2026-12-28): a click on the menu bar's
    control center icon opens a glass panel of our own under it, and another closes it; a right click opens
    Windows' quick settings, as a click did before. Design and plan: `docs/superpowers/specs` and `plans`, `2026-12-28-control-center*`.
    - Session Desk is the owner's own Windows program (its own repository and Claude chat: its code and looks
      are not touched from here). It answers on `\\.\pipe\session-desk`, one JSON object a line, only on this PC.
      `crates/muelle-desk` is our end: `Link` (its own threads, only while the panel is open), `model.rs`
      (which card is next follows Session Desk's `pnNext`).
    - The tile is built like Session Desk's app icon (the owner chose "A. Shelves", 2026-12-28): three shelves with
      engraved cuts between them (`SHELVES`, `CUT` in `layout.rs`), the outer two darker (`outer`, `middle`
      in `Palette`), all in the panel's glass; only the round "+" is green.
      - Top: arrow, clock and note over Next up (one card: Done, a timer, Not now; the song open in FL Studio first,
        read from its window's title), Recent (work sessions, cards added or ticked, tick again to undo) and Notes
        (reading only); a small bar under each, lit for the chosen one.
      - Bottom, on every tab: the song's cover (a click chooses another; the search is written on the same shelf),
        a field to add a card, and the dot. Green while Session Desk runs; it swells when a card is added. Dark:
        Session Desk is not running (the last cards are greyed out), and a click starts it (`--quiet`). The owner had
        its glow and its round shading taken out: no glow, only a gentle shade from top to bottom.
    - A symbol alone on a button takes a size that lies in its middle to the pixel (`middling` in `view.rs`): the
      owner saw a "+" that was half a pixel off.
    - `apps/dock/src/control_center/`: `tile.rs` (what it does, no drawing), `face.rs` (in words), `layout.rs`
      (where), `view.rs` (drawing and motion), `window.rs` (keys and pointer), `field.rs` (the text field);
      `app/control_center.rs` (life cycle); `gfx/control_center.rs`; `Theme::control_center` (`scene.rs`).
    - The bars answer `WM_MOUSEACTIVATE` with `MA_NOACTIVATE`: with only `WS_EX_NOACTIVATE`, a press on the icon
      took the keyboard from the panel, which closed, and the click opened it again. Seen by the owner 2026-12-28.
    - Closed, nothing of it runs. Songs, cards and notes stay in memory: never in the log or on disk.
    - A card's timer is the work timer (item 29) for as long as the card takes; there is one timer.
    - Trying it without the real songs: `MUELLE_DESK_TEST=<Session Desk's test copy>` for the dock and for
      `native_panel_should_work_from_the_window_to_session_desk`; a pipe's name there (`\\.\pipe\...`) is used as it
      is, for a stand-in, when a test copy of the owner's is open. `MUELLE_PANEL_FRAMES=<folder>` makes
      `native_panel_shows_every_state_*` write pictures of every state.
    - Session Desk older than 1.2.0 has no pipe: the panel then says it is not running.
    - Below Session Desk: four round switches (dark mode, lyrics, lock-screen clock, night light) in a square tile
      (126 px, 12 px from the switches to all four sides, as the owner asked), the work timer in the rest of that row,
      volume (its output and each app's own unfold), and the HDR display's brightness. `controls.rs` (what they
      show), `controls_layout.rs` (where), `live.rs` (what moves without being drawn again), `worker.rs` (its
      thread, only once needed), `app/control_center/controls.rs` (what they do).
    - A click on the timer's ring stops it. Dark mode switches Windows and, unless it is Automatic, Muelle too.
      Lyrics and Clock are the same settings as in Settings.
    - Night light (`muelle-shell/src/night_light.rs`) has no public way: it writes Windows' CloudStore registry value,
      and opens Windows' own page when that is not as expected.
    - Brightness (`hdr.rs`) is Windows' "SDR content brightness", 80 to 480 nits; without an HDR display the tile is
      left out. Windows shows only values sent as final (`last`), and a hundred of those a second kept DWM at a whole
      core (measured). So while the slider is held, DWM is asked itself (`DwmpSDRToHDRBoost`, `dwmapi.dll` ordinal
      171, undocumented): 100 a second at 0.1 ms each, no more DWM load. The final value goes out on release.
    - App volumes (`app_volumes.rs`): one row a program, read once a second only while they are listed.
    - The window is resized before the panel unfolds and only after it has folded (`make_room`).
    - `native_panel_shows_every_control_*` write pictures; no test changes the owner's sound, brightness, theme or
      night light, so those were first tried by hand.

31. **File Explorer can be taken out of the dock** (2026-12-28; the owner uses RustyFiles): right-click → Keep in Dock,
    or drag it off, as any other app. It is the switch in Settings → Dock → Items (`Config::pin_explorer`,
    `App::set_explorer_pin`); unpinned, it shows only while one of its windows is open. Its place stays the first.

32. **App tray and two named menus** (2026-12-29; design: `docs/superpowers/specs/2026-12-28-app-tray-and-menus-design.md`).
    - **Menus** (`apps/dock/src/menu/`): a menu takes a `MenuStyle`. **Mac menu** (`Mac`: blue highlight, compact) for the
      tray's apps, the menu bar and the desktop clock; **Phone menu** (`Phone`: tall rows, symbols at the right end,
      dividers of 3.5 px) for the dock, app icons, groups, previews and the weather. All their numbers are in
      `style.rs`; `plan.rs` says where rows go, `sheet.rs` draws (one picture a menu), `popup.rs` has keys, pointer
      and submenus. To use one elsewhere: `menu::show(..., MenuStyle::Mac, Placement::Pointer)`. Symbols: `Sign` in
      `gfx/menu.rs`. The shortcuts folder's menu (`folder_menu.rs`) is still Windows' own.
    - The owner had only ever seen Windows' own menus: Windows' screen reader switch is on there with none running
      (item 24). Now `needs_native_menu` also looks for a real one (`muelle-shell/src/screen_reader.rs`).
    - Opening takes about 10 ms. An app's jump list takes Windows 20 to 250 ms, so it is read ahead
      (`app/jump_ahead.rs`): when the pointer has rested on the icon for 70 ms, or from the press of the right button.
    - **Tray**: the bar's arrow opens a small sheet of glass with the icons of Windows' hidden flyout (`app/app_tray.rs`
      its life, `app_tray/` its looks; `muelle-shell/src/tray_icons.rs` reads Explorer's toolbar, once a second while
      it is open). A right click on the arrow opens Windows' own, and so does a click where that toolbar does not
      exist (newer Windows 11).
    - An app's menu is opened unseen, read, closed, and shown as a Mac menu; the choice is made in the app's own menu,
      opened unseen again (`muelle-shell/src/app_menu.rs`). Menus an app draws itself (Qt, Windows Forms) are read
      as screen readers do (`app_menu/drawn.rs`), never those of browser engines (it would slow them down).
      Programs running as administrator (Task Manager, NVIDIA's) and Steam show theirs, over the open tray
      (`Guest`); the log says why ("menú propio").
    - Every blank white menu on the PC, the desktop's too (2026-12-29): all programs share one surface to fade
      menus in, and it was gone until the next sign-in. Most likely from taking a menu away in the middle of its
      fade. So whatever touches another program's menu holds an `Unfading` (`muelle-shell/src/unfading.rs`).
    - Parsec and Tauri apps (Session Desk) open nothing unless Windows says where their icon is, which it only does
      with its flyout open: `tray_icons::Ready` has it open unseen, with the icon under the pointer.
      Windows has only one flyout: tests that open it take turns (`wait_for_turn`), or one puts back the other's
      see-through state as if it were normal.
    - The control center and the tray share `control_center/window.rs`; `App::close_panels`, `drop_panels` and
      `is_panel` cover both.
    - No test clicks the owner's real tray apps: `native_tray_should_work...` and `app_menu/tests.rs` have a stand-in
      on a desktop that is not shown. `MUELLE_TRAY_REAL=1` only pictures the real icons (`MUELLE_TRAY_FRAMES`).

33. **Open apps come out of their group** (2026-12-29): an app of a group stands in the dock with the other open
    apps while it is open, gliding out of the group's icon (`came_from`, `app/rendering.rs`), and is back in the
    group once closed. All of the rule is in `crates/muelle-core/src/roster.rs` (`Roster::extra`, `apps_on`); the
    saved groups never change by it. `DockApp::members` is what the group's icon has in it now, `Roster::group`
    what belongs to it.
    - A group with every app out is not shown until one closes. Open only on another display, an app stays in its
      group on the main dock, with the hollow dot.
    - Put in a group by hand while open (a new group of two open apps too), an app stays in it until it next opens.
    - Dragged among the open apps it still belongs to its group; among the pins it gets a place of its own and
      leaves the group for good (`has_own_pin`, not `is_pinned`, tells the two apart).

34. **English only** (2026-12-30, the owner's wish): the other seven languages are gone from the dock, Settings and the
    installer, with the language setting and the right-to-left layout. Write new words in English alone:
    `apps/dock/src/strings/en.rs`, `apps/dock/src/weather/text.rs`, `weather/popup/text.rs`, `apps/settings/src/i18n/en.json`.
    - A `language` in an older `config.json` is ignored and dropped at the next save.
    - Dates and names from Windows (the menu bar's clock, the lock-screen clock, app menus) still come as Windows gives them.
    - The code's log lines are in Spanish, as upstream writes them. Merging upstream: leave out its other languages.

35. **Start menu of our own** (2026-12-31; design: `docs/superpowers/specs/2026-12-31-start-menu-design.md`): the Windows
    key alone, or the dock's Start icon, opens a glass panel above the dock: search, group tabs, Most used, and tiles
    of apps. It grows straight up from the dock's middle (`opens_from`), as the owner asked. Ctrl+Esc still opens Windows' own. Settings → Start menu has a switch for it and one for the key
    (`Config::start_menu`, `start_menu_key`, both on).
    - **Where it opens** (2027-01-02, `Config::start_menu_place`, two pictures in Settings): above the dock (`dock`, the
      default) or in the centre of the dock's display (`center`), where it grows out of its own middle. Either way
      `place` keeps it clear of the dock and the menu bar. In the centre it leaves the dock alone, as the owner asked
      (`start_is_apart`): a hidden dock stays hidden, also over a full-screen app (`start_is_over_app`).
    - **The key** (`crates/muelle-core/src/win_key.rs`: the rule; `crates/muelle-shell/src/win_key.rs`: a keyboard hook on
      its own thread): let go with nothing else pressed, an unused key is sent before it, so Windows' Start stays shut.
      Shortcuts with the key are passed on untouched. With a program running as administrator in front, Windows hides
      the keys from us and its own Start opens.
    - **The apps** (`muelle-shell/src/app_list.rs`): Windows' own list without links, documents, shortcuts to programs that
      are gone and Store apps whose drive is gone; manuals and uninstallers are set aside, found only by their whole
      name. Ids are the dock's, so windows, pins and chosen icons match (`start_panel/catalog.rs`).
    - **Icons** (`start_panel/pictures.rs`, `IconCache::small`): a Steam game's comes from its shortcut
      (`muelle-shell/src/link_icons.rs`), a tiny logo is enlarged (`imagery::filling`), and an app that has none gets its
      first letter, not Windows' blank page. `native_icons_of_this_pc` (ignored test) lists what still looks wrong.
    - **Groups and Most used**: `muelle-core/src/apps.rs` (`guess`, `find`, `Use`: a use weighs half as much after 14
      days), `start_panel/book.rs` (`%LOCALAPPDATA%\Muelle\start-menu.json`, begun
      from the dock's pins and recents and from Windows' own counts, which stop once Muelle has replaced the taskbar).
    - **Search** (all of it while the panel is open only): apps, settings pages (`start_panel/pages.rs`: name, address, other
      words), Sleep/Restart/Shut Down and sums (`muelle-core/src/sums.rs`) are there at once; files and folders come from the
      index of Windows' own search, on a thread (`muelle-shell/src/file_search.rs`: OLE DB, `Search.CollatorDSO`), so a drive
      that Windows does not index is not searched (the owner added A: and all of C: in Indexing Options on 2026-12-31). By the beginnings of words in the name, from the third letter also by the
      words inside. Four questions a letter, told twice; a newer letter drops the older question. What people made comes
      first, then what has the words inside, then samples and what lies in programs' folders (`ranking.rs`): leaving those
      out in the question itself takes seconds.
    - `start_panel/results.rs` puts it together (`Kind`: the tabs while typing); `app/start_panel/search.rs` changes the page
      in place when an answer comes, and what was gone to stays lit. Enter never restarts the PC by the first letters
      (`leads`): only Restart's whole name lights it.
    - **Right click** (`app/start_panel/items.rs`): Open, Keep in Dock, Change Icon…, Move to Group, Hide; on a file Open and
      Show in Explorer. Groups and hidden apps are kept in `start-menu.json`; a hidden app is found by its whole name, and
      shown again from there. A chosen icon is kept for every id the app has (`icon_ids`), so dock and start menu agree.
    - `launcher::open` falls back to a file type's own action (the Control Panel's `.cpl` have no "open"), then has Windows
      ask which app should open it.
    - `start_panel/layout.rs` (where), `view.rs` (drawing and motion), `app/start_panel.rs` (life cycle, keys, launching),
      `muelle-shell/src/power_off.rs` (Sleep, Restart, Shut Down).
    - An app opened from it must not come up always on top (item 24): `MenuOwner` has the keyboard meanwhile.
    - What is typed, found or opened is never logged. `native_index_of_this_pc...` and `native_search_should...` (ignored
      tests) print counts and times only. The menu's own tests never ask for the owner's files (`search_files`).
    - No test opens the owner's apps, presses their Windows key or restarts the PC. `native_start_menu_should_work...`
      goes through all of it with made-up apps on a desktop that is not shown; `native_key_should_let...` needs a PC
      idle for ten seconds. `MUELLE_START_REAL=1` pictures the owner's own apps (`MUELLE_START_FRAMES`): keep those here.

36. **Settings: point at it** (approved 2026-12-31, picked by the owner among three clickable concepts; design:
    `docs/superpowers/specs/2026-12-31-settings-point-at-it-design.md`): at the left a live picture of the desktop, the
    list of topics and a search; at the right the chosen topic's settings, on tabs where there are many.
    - An earlier rework (ten short pages with dropdowns, local branch `settings-rework`) they had rolled back: compacted it
      looked worse and was harder to navigate. So: keep the pictures, add no dropdowns, and let a page fit without
      scrolling (1060 x 700; only Wallpaper scrolls).
    - `src/topics.ts` has the topics and their tabs (`PartId`); `src/pages/` one function for each part, giving its cards as
      lists of settings; `src/App.tsx` the state, saving and the window around them.
    - A new setting: a `Row`, `SubRow`, `VisualChoices` or `FeatureTile` with a `label` in its page. Search (`src/search.ts`)
      reads the label, hint and choices off the setting itself: there is nothing to add to a list. One that depends on
      something off elsewhere: `Need`, with the button that turns it on.
    - The picture (`src/Desktop.tsx`) is drawn from the settings and shares the glass, clocks, mascots and items with the
      pages' own (`visuals.tsx`). A thing in it is pointed at by its `data-topic`.
    - The topics' icons (`src/icons.tsx`) are lines in one weight, in the colour of the text: the blue row is the only colour in
      the list. Each has its middle in the grid's, and the names are centred by their capitals (`text-box`).
    - The weather's part is always there, hidden on other pages: it refreshes the location when Settings opens.

## Open items

- `0.1.28-ulf.4` (corner radius) was pushed without watching the build: if Settings never
  offered it, check the Actions tab and fix the build first.
- Tune the glass from the owner's screenshots. Knobs: tint alphas in `Theme::new`/`for_bar`
  (`veil(solid, usual, clear)`), `vibrancy` (saturation %), `frost`, hairline alphas,
  shadow alpha. If the glass looks grey rather than picking up the wallpaper's colours,
  the vibrancy effect probably fell back: look for "vibrancia" in `muelle.log`.
- The notch player (item 4) was tuned from the owner's screenshots on 2026-11-30; the
  frosted panel and switching outputs on real devices were not yet seen working.
- Lyrics (item 7) pushed 2026-12-04; the snug pill shape beside the notch was the last
  visual change and the owner had not yet sent a screenshot of it.
- The dock's shadow shows only as a small patch under the middle, though it is sized to the
  whole dock (`Scene::build`; its nine-grid mask seems not to stretch). Told the owner on
  2026-12-23; spreading it out would change the dock's look at rest.
- Magnification feel: `FOCUS_OMEGA` (higher = snappier, lower = floatier) and
  `HOVER_OMEGA` (entry/exit), both in `apps/dock/src/app.rs`.
