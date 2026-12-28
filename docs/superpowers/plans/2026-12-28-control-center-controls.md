# Control center, parts 2 and 3: switches, timer, sound, brightness

**Goal:** the lower half of the panel, as in the approved concept: four round switches, the work timer, volume with
outputs and apps folded away, brightness of the HDR display.

**Architecture:** `muelle-shell` gets one small module per thing Windows does. `control_center/controls.rs` holds what
the controls show and which one is where; `view.rs` draws its parts beside Session Desk's; `app/control_center/controls.rs` does what
a click means.

**Spec:** [2026-12-28-control-center-design.md](../specs/2026-12-28-control-center-design.md)

## Global constraints

- Nothing runs while the panel is closed. App volumes are read once a second, and only while their list is open.
- A click never waits for Windows: broadcasts go to a thread of their own.
- No warnings, `fmt`, `spikes` compile, all texts in eight languages, no new outside dependency.
- Tests never change the owner's sound, brightness, theme or night light.

## Review focus

1. Windows has never stored a night light state, or stores one in another form: its settings open, nothing is written.
2. No HDR display, or HDR switched off while the panel is open: no brightness tile, nothing fails.
3. No sound device, or an app that ends while its slider is held: the slider stays, nothing else changes.
4. Muelle's own mode is fixed to Dark or Light: the dark mode switch must change both, or it seems to do nothing.
5. A display too low for the unfolded panel: fewer apps are listed, the panel stays on the display.

## Tasks

- [x] **1. Windows' side** (`crates/muelle-shell/src/{night_light,hdr,app_volumes}.rs`, `system.rs`)
  - `night_light::{is_on() -> Option<bool>, set(bool) -> bool}` over a pure `with_state(&[u8], on, now) -> Option<Vec<u8>>`;
    tests with the bytes of this PC (never used) and those known from Windows 10 and 11, on and off and back.
  - `hdr::Displays::find() -> Option<Self>`, `percent()`, `set(percent, last)`; 0-100% is 80-480 nits, as Windows' slider.
  - `app_volumes::Mixer::{new, refresh -> Vec<AppSound>, set(program, percent), mute(program, bool)}`; one row per program.
  - `system::{uses_dark_apps, set_dark(bool)}`.
- [x] **2. The timer's home** (`Config::menu_bar_timer`, off): the bar shows the timer only while it is under way, or
      always when the setting is on; a switch in Settings -> Notch, eight languages.
- [x] **3. The controls** (`control_center/{controls,controls_layout}.rs`, `view.rs`, `gfx/control_center.rs`,
      `Theme::control_center`): switches, ring, sliders, lists; the panel grows and shrinks on the compositor.
- [x] **4. What they do** (`app/control_center/controls.rs`): clicks, drags, the wheel; the window follows the panel's height.
- [ ] **5. Try it:** pictures of every state dark and light, all tests, a release build for the owner; commit after their yes.
