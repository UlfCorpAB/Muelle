//! One dock for several displays. It moves to the display whose edge the
//! pointer rests on, and shows what belongs there: the main display's dock
//! keeps the pins, the recent apps and the apps open on it; any other
//! display's has only Start and the apps open on that one.

use std::collections::HashMap;

use anyhow::Result;
use muelle_shell::system::{monitor_rects, primary_monitor, window_screen};
use windows::Win32::Foundation::RECT;

use super::{App, away_app};

/// The display each window is on, by its screen rectangle.
#[derive(Default, PartialEq)]
pub(super) struct Displays {
    /// There is more than one. With a single one everything is on it, and
    /// `on` stays empty.
    several: bool,
    on: HashMap<isize, RECT>,
}

impl Displays {
    fn read(windows: impl Iterator<Item = isize>) -> Self {
        if monitor_rects().len() < 2 {
            return Self::default();
        }
        Self {
            several: true,
            on: windows
                .filter_map(|hwnd| Some((hwnd, window_screen(hwnd)?)))
                .collect(),
        }
    }

    pub(super) fn several(&self) -> bool {
        self.several
    }

    /// Whether `hwnd` is on the display `screen`. A window not placed yet
    /// counts as being there.
    pub(super) fn has(&self, hwnd: isize, screen: RECT) -> bool {
        self.on.get(&hwnd).is_none_or(|on| *on == screen)
    }

    /// Of an app's `windows`, those its icon on `screen` stands for: the ones
    /// there or, open only elsewhere, all of them.
    pub(super) fn shown(&self, windows: Vec<isize>, screen: RECT) -> Vec<isize> {
        let here: Vec<isize> = windows
            .iter()
            .copied()
            .filter(|&hwnd| self.has(hwnd, screen))
            .collect();
        if here.is_empty() { windows } else { here }
    }
}

impl App {
    /// Notes the display of every window. `true` if any changed.
    pub(super) fn read_displays(&mut self) -> bool {
        let displays = Displays::read(self.windows.iter().map(|window| window.hwnd));
        let changed = displays != self.displays;
        self.displays = displays;
        changed
    }

    /// Whether a dock on `screen` is the one with the pins. Kept to one
    /// display in Settings, it is, wherever that is.
    pub(super) fn is_main_dock(&self, screen: RECT) -> bool {
        !self.displays.several()
            || self.config.dock_monitor.is_some()
            || primary_monitor().is_none_or(|primary| primary.screen == screen)
    }

    /// Whether the app `id` has a window on `screen`; also `true` while no
    /// window of it is known, between closing and the next read.
    pub(super) fn app_is_on(&self, id: &str, screen: RECT) -> bool {
        let mut windows = self.windows_of(id).into_iter().peekable();
        windows.peek().is_none() || windows.any(|hwnd| self.displays.has(hwnd, screen))
    }

    /// The open apps with a window on another display than `screen`, in the
    /// dock's order.
    pub(super) fn apps_beyond(&self, screen: RECT) -> Vec<String> {
        self.roster
            .apps_on(false, |id| {
                self.windows_of(id)
                    .iter()
                    .any(|&hwnd| !self.displays.has(hwnd, screen))
            })
            .into_iter()
            .map(|app| app.id)
            .collect()
    }

    /// The windows the dock's icon `id` stands for, topmost first: an app's
    /// on the dock's display (all of them if it has none there), or those on
    /// the other displays for an app in the drawer.
    pub(super) fn shown_windows(&self, id: &str) -> Vec<isize> {
        let app = away_app(id);
        let windows = self.windows_of(app.unwrap_or(id));
        let Some(screen) = self.stage.as_ref().map(|stage| stage.key.screen) else {
            return windows;
        };
        if app.is_some() {
            windows
                .into_iter()
                .filter(|&hwnd| !self.displays.has(hwnd, screen))
                .collect()
        } else {
            self.displays.shown(windows, screen)
        }
    }

    /// A window may have gone to another display: the dock follows.
    pub(super) fn follow_moved_windows(&mut self) -> Result<()> {
        if self.read_displays() {
            self.refresh_dock()?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::app) fn placed<const N: usize>(on: [(isize, RECT); N]) -> Displays {
        Displays {
            several: true,
            on: HashMap::from(on),
        }
    }

    const LEFT: RECT = RECT {
        left: -2560,
        top: 200,
        right: 0,
        bottom: 1640,
    };
    const MAIN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn an_icon_should_stand_for_the_windows_on_its_own_display() {
        let displays = placed([(1, MAIN), (2, LEFT), (3, MAIN)]);
        assert_eq!(displays.shown(vec![1, 2, 3], MAIN), [1, 3]);
        assert_eq!(displays.shown(vec![1, 2, 3], LEFT), [2]);
        // Open only elsewhere: a click still reaches it.
        assert_eq!(displays.shown(vec![2], MAIN), [2]);
    }

    #[test]
    fn with_one_display_every_window_should_be_on_it() {
        let displays = Displays::default();
        assert!(displays.has(1, MAIN) && displays.has(1, LEFT));
        assert_eq!(displays.shown(vec![1, 2], MAIN), [1, 2]);
    }

    #[test]
    fn a_window_not_placed_yet_should_not_be_taken_for_one_elsewhere() {
        let displays = placed([(1, LEFT)]);
        assert!(displays.has(9, MAIN));
        assert!(!displays.has(1, MAIN));
    }
}
