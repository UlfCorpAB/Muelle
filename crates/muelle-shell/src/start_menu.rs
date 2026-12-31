//! Keeps the Windows 11 Start menu, and the Search panel that takes its place
//! when you type, above the dock. Windows places both to clear its own 48 px
//! taskbar, so they open over a taller dock.
//!
//! Both are ordinary top-level windows that stay put while hidden, so they
//! are moved ahead of time and open in place. Windows puts them back when the
//! displays or the work area change: [`refresh`] after they show or hide.

use std::sync::{Mutex, PoisonError};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::WindowsAndMessaging::{
            FindWindowExW, GetClassNameW, GetWindowRect, GetWindowThreadProcessId,
            SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowPos,
        },
    },
    core::{PCWSTR, PWSTR, w},
};

const CLASS: PCWSTR = w!("Windows.UI.Core.CoreWindow");
const OWNERS: [&str; 2] = ["startmenuexperiencehost.exe", "searchhost.exe"];

/// The resting dock, when it sits on the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    /// The display it is on.
    pub screen: RECT,
    pub top: i32,
}

/// A window we moved: where Windows had it and where we put it.
struct Moved {
    hwnd: isize,
    natural: RECT,
    placed: RECT,
}

struct State {
    dock: Option<Dock>,
    moved: Vec<Moved>,
}

static STATE: Mutex<State> = Mutex::new(State {
    dock: None,
    moved: Vec::new(),
});

/// Keeps Start and Search above `dock` from now on; `None` gives them back
/// their own place. Never waits for their apps.
pub fn keep_above(dock: Option<Dock>) {
    if !crate::system::is_windows_11() {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    state.dock = dock;
    if dock.is_some() || !state.moved.is_empty() {
        place(&mut state);
    }
}

/// Repeats the last [`keep_above`], in case Windows has placed them again.
pub fn refresh() {
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if state.dock.is_some() {
        place(&mut state);
    }
}

/// Whether `hwnd` could be Start or Search: a cheap first look for events.
#[must_use]
pub fn may_be(hwnd: HWND) -> bool {
    let mut name = [0u16; 64];
    // SAFETY: Read-only query into a valid buffer; a stale handle reads as 0.
    let length = unsafe { GetClassNameW(hwnd, &mut name) } as usize;
    // SAFETY: `CLASS` is a static null-terminated string.
    name[..length] == *unsafe { CLASS.as_wide() }
}

fn place(state: &mut State) {
    let windows = panels();
    state
        .moved
        .retain(|moved| windows.iter().any(|window| window.0 as isize == moved.hwnd));
    for window in windows {
        let mut now = RECT::default();
        // SAFETY: Read-only query with a valid output.
        if unsafe { GetWindowRect(window, &mut now) }.is_err() {
            continue;
        }
        let id = window.0 as isize;
        let known = state.moved.iter().position(|moved| moved.hwnd == id);
        // Anywhere else than where we left it, Windows has placed it anew.
        let natural = known
            .map(|index| &state.moved[index])
            .filter(|moved| moved.placed == now)
            .map_or(now, |moved| moved.natural);
        let target = state
            .dock
            .and_then(|dock| {
                let (screen, work) = display_of(window)?;
                (screen == dock.screen).then(|| above(natural, screen, work.top, dock.top))
            })
            .unwrap_or(natural);
        if let Some(index) = known {
            state.moved.swap_remove(index);
        }
        if target != natural {
            state.moved.push(Moved {
                hwnd: id,
                natural,
                placed: target,
            });
        }
        if target == now {
            continue;
        }
        // SAFETY: Only moves another app's window, queued so that a hung one
        // cannot hold us up; it fails if the window is gone.
        let result = unsafe {
            SetWindowPos(
                window,
                None,
                target.left,
                target.top,
                target.right - target.left,
                target.bottom - target.top,
                SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            )
        };
        if let Err(error) = result {
            crate::log::line(&format!("menú Inicio sin mover: {error}"));
        }
    }
}

/// `natural` with its lower edge at the dock's top. Both panels keep their
/// own margin inside the window, so that leaves Windows' usual gap. Start's
/// window fills the display and draws its menu at the bottom: it gets
/// shorter. Search's is the panel itself: it moves up, as far as there is room.
fn above(natural: RECT, screen: RECT, work_top: i32, dock_top: i32) -> RECT {
    let rise = natural.bottom - dock_top;
    if rise <= 0 || natural.top >= dock_top {
        return natural;
    }
    let fills = natural.left <= screen.left && natural.right >= screen.right;
    if fills {
        return RECT {
            bottom: dock_top,
            ..natural
        };
    }
    let rise = rise.min((natural.top - work_top).max(0));
    RECT {
        top: natural.top - rise,
        bottom: natural.bottom - rise,
        ..natural
    }
}

/// Bounds and work area of the display a window is on.
fn display_of(window: HWND) -> Option<(RECT, RECT)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Read-only queries; `info` has its size set.
    unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
    }
    .as_bool()
    .then_some((info.rcMonitor, info.rcWork))
}

/// The Start and Search windows. EnumWindows leaves this kind out;
/// FindWindowEx does not.
pub(crate) fn panels() -> Vec<HWND> {
    let mut found = Vec::new();
    let mut last = None;
    // Bounded: a window destroyed during the walk could restart it.
    for _ in 0..64 {
        // SAFETY: Read-only lookup among top-level windows.
        let Ok(window) = (unsafe { FindWindowExW(None, last, CLASS, None) }) else {
            break;
        };
        if is_panel(window) && !found.contains(&window) {
            found.push(window);
        }
        last = Some(window);
    }
    found
}

fn is_panel(window: HWND) -> bool {
    let mut pid = 0;
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: Read-only queries into valid buffers; the handle is closed here.
    let named = unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.is_ok()
    };
    let path = String::from_utf16_lossy(&buffer[..length as usize]).to_ascii_lowercase();
    named
        && OWNERS
            .iter()
            .any(|owner| path.ends_with(&format!("\\{owner}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }
    // As measured on Windows 11 (22000) at 2560x1440 under a 28 px menu bar.
    const SCREEN: RECT = rect(0, 0, 2560, 1440);
    const START: RECT = rect(0, 28, 2560, 1392);
    const SEARCH: RECT = rect(880, 642, 1680, 1392);

    #[test]
    fn start_gets_shorter_and_search_moves_up() {
        assert_eq!(
            above(START, SCREEN, 28, 1340),
            rect(0, 28, 2560, 1340),
            "Start draws its menu at the bottom of a window as tall as the screen"
        );
        assert_eq!(
            above(SEARCH, SCREEN, 28, 1340),
            rect(880, 590, 1680, 1340),
            "Search keeps its size"
        );
    }

    #[test]
    fn a_dock_below_them_leaves_them_alone() {
        assert_eq!(above(START, SCREEN, 28, 1392), START);
        assert_eq!(above(SEARCH, SCREEN, 28, 1410), SEARCH);
    }

    #[test]
    fn search_never_leaves_the_top_of_a_short_screen() {
        let screen = rect(0, 0, 1366, 768);
        let search = rect(283, 40, 1083, 720);
        assert_eq!(above(search, screen, 28, 660), rect(283, 28, 1083, 708));
    }
}
