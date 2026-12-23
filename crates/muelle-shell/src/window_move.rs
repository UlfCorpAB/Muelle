//! Moving a window to another display, as "Move Window to This Screen" in a
//! window preview's menu does: centred in that display's work area, the
//! same size to the eye (scaled to that display's DPI) but never larger than
//! the work area. A maximized window ends up maximized there, a minimized
//! one restored there.
//!
//! Every call waits for the window's app to answer: run this off the UI
//! thread. A hung app is left alone.

use std::{thread, time::Duration};

use thiserror::Error;
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
        MonitorFromWindow,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            GetWindowPlacement, GetWindowRect, IsIconic, IsWindow, IsZoomed, SMTO_ABORTIFHUNG,
            SW_MAXIMIZE, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
            SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SetWindowPlacement, SetWindowPos,
            ShowWindow, WINDOWPLACEMENT, WM_NULL, WPF_RESTORETOMAXIMIZED,
        },
    },
};

use crate::{launcher, tracker};

/// How long the window's app may take to answer before it counts as hung.
const ANSWER_MS: u32 = 1000;
/// A moment for what the app does on its own after a move, such as resizing
/// itself to a new DPI from a posted message.
const SETTLE: Duration = Duration::from_millis(30);
/// Tries at the exact rectangle. The first move can change the window's
/// DPI, and the app then resizes itself; the next one puts it right.
const PASSES: usize = 4;

#[derive(Debug, Error)]
pub enum MoveError {
    #[error("la ventana ya no existe")]
    Gone,
    #[error("la ventana no responde")]
    NotResponding,
    #[error("no se encontró la pantalla")]
    NoScreen,
    #[error("Windows no movió la ventana: {0}")]
    Refused(#[from] windows::core::Error),
}

impl MoveError {
    /// Whether the window is still where it was and can be brought to the
    /// front there. A hung one is left alone.
    const fn can_come_forward(&self) -> bool {
        match self {
            Self::NoScreen | Self::Refused(_) => true,
            Self::Gone | Self::NotResponding => false,
        }
    }
}

/// Moves `hwnd` as [`to_screen_at`] does and brings it to the front.
///
/// Windows lets no ordinary program move the window of one running as
/// administrator, such as Task Manager. That window comes to the front where
/// it is, so that picking it does something; the error is still returned.
pub fn bring_to_screen_at(hwnd: isize, point: POINT) -> Result<(), MoveError> {
    let moved = to_screen_at(hwnd, point);
    if moved.as_ref().err().is_none_or(MoveError::can_come_forward) {
        launcher::activate(&[hwnd]);
    }
    moved
}

/// Moves `hwnd` to the display at `point` (where its preview was clicked)
/// and centres it in that display's work area. On the display it is
/// already on, this only centres it. Does not bring it to the front.
///
/// Blocks until the window's app has handled the move.
pub fn to_screen_at(hwnd: isize, point: POINT) -> Result<(), MoveError> {
    let window = HWND(hwnd as *mut _);
    answers(window)?;
    // SAFETY: Read-only monitor lookups.
    let (monitor, source) = unsafe {
        (
            MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
            // A minimized window counts as where it was before.
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
        )
    };
    let target = Screen::of(monitor).ok_or(MoveError::NoScreen)?;
    let source = Screen::of(source).ok_or(MoveError::NoScreen)?;
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: Read-only queries; `placement` has its size set.
    let (minimized, zoomed) = unsafe {
        GetWindowPlacement(window, &mut placement)?;
        (IsIconic(window).as_bool(), IsZoomed(window).as_bool())
    };
    let maximized = if minimized {
        placement.flags.contains(WPF_RESTORETOMAXIMIZED)
    } else {
        zoomed
    };
    // The window's rectangle when neither minimized nor maximized, with its
    // invisible borders. Only its size matters here.
    let whole = if minimized || maximized {
        placement.rcNormalPosition
    } else {
        window_rect(window)?
    };
    let size = rescaled((width(whole), height(whole)), source.dpi, target.dpi);
    placement.rcNormalPosition = target.to_workspace(centred(size, target.work));
    if maximized {
        return maximize_on(window, placement, monitor, minimized);
    }
    if minimized {
        // Restored straight onto the display: never shown where it was.
        placement.showCmd = SW_SHOWNOACTIVATE.0 as u32;
        // SAFETY: Changes another app's window; it fails if it is gone.
        unsafe { SetWindowPlacement(window, &placement)? };
        settle(window);
    }
    centre(window, size, target.work)
}

/// Maximizes on `monitor` a window that is maximized now, or will be when
/// restored. `placement` already holds its restored rectangle there.
fn maximize_on(
    window: HWND,
    mut placement: WINDOWPLACEMENT,
    monitor: HMONITOR,
    minimized: bool,
) -> Result<(), MoveError> {
    if !minimized && on(window, monitor) {
        // Already filling that display.
        return Ok(());
    }
    placement.showCmd = SW_SHOWMAXIMIZED.0 as u32;
    // SAFETY: Changes another app's window; it fails if it is gone.
    unsafe { SetWindowPlacement(window, &placement)? };
    settle(window);
    // SAFETY: Read-only query.
    if on(window, monitor) && unsafe { IsZoomed(window) }.as_bool() {
        return Ok(());
    }
    // Windows kept it maximized where it was: restore it onto the display,
    // then maximize it there.
    placement.showCmd = SW_SHOWNOACTIVATE.0 as u32;
    // SAFETY: As above.
    unsafe {
        SetWindowPlacement(window, &placement)?;
        let _ = ShowWindow(window, SW_MAXIMIZE);
    }
    settle(window);
    Ok(())
}

/// Puts a restored window of `size` (borders included) in the middle of
/// `work`, so that what shows of it is centred.
fn centre(window: HWND, size: (i32, i32), work: RECT) -> Result<(), MoveError> {
    for _ in 0..PASSES {
        let whole = window_rect(window)?;
        let borders = Borders::between(whole, tracker::visible_rect(window.0 as isize));
        let wanted = placed(size, borders, work);
        if wanted == whole {
            return Ok(());
        }
        // SAFETY: Moves another app's window without activating it.
        unsafe {
            SetWindowPos(
                window,
                None,
                wanted.left,
                wanted.top,
                width(wanted),
                height(wanted),
                SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            )?;
        }
        settle(window);
    }
    // The app keeps a size of its own: centre it as it is.
    let whole = window_rect(window)?;
    let visible = tracker::visible_rect(window.0 as isize).unwrap_or(whole);
    let frame = centred((width(visible), height(visible)), work);
    let (dx, dy) = (frame.left - visible.left, frame.top - visible.top);
    if (dx, dy) != (0, 0) {
        // SAFETY: As above, keeping its size.
        unsafe {
            SetWindowPos(
                window,
                None,
                whole.left + dx,
                whole.top + dy,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            )?;
        }
    }
    Ok(())
}

/// Whether the window is on `monitor`, by most of its area.
fn on(window: HWND, monitor: HMONITOR) -> bool {
    // SAFETY: Read-only lookup.
    unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) == monitor }
}

/// `Err` if the window is gone or its app does not answer within
/// `ANSWER_MS`.
fn answers(window: HWND) -> Result<(), MoveError> {
    // SAFETY: A message that does nothing, with a timeout, to a window that
    // may be gone.
    unsafe {
        if !IsWindow(Some(window)).as_bool() {
            return Err(MoveError::Gone);
        }
        let answered = SendMessageTimeoutW(
            window,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            ANSWER_MS,
            None,
        );
        if answered.0 == 0 {
            Err(MoveError::NotResponding)
        } else {
            Ok(())
        }
    }
}

/// Waits for the app to have handled a move, and what it does in answer.
fn settle(window: HWND) {
    let _ = answers(window);
    thread::sleep(SETTLE);
}

fn window_rect(window: HWND) -> Result<RECT, MoveError> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid output.
    unsafe { GetWindowRect(window, &mut rect)? };
    Ok(rect)
}

/// A display in physical pixels: all of it, the work area left by the
/// taskbar, the dock and the menu bar, and its DPI.
#[derive(Clone, Copy, Debug)]
struct Screen {
    monitor: RECT,
    work: RECT,
    dpi: u32,
}

impl Screen {
    fn of(monitor: HMONITOR) -> Option<Self> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut dpi_y) = (96, 96);
        // SAFETY: Read-only queries with correctly sized outputs.
        unsafe {
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        }
        Some(Self {
            monitor: info.rcMonitor,
            work: info.rcWork,
            dpi: dpi.max(1),
        })
    }

    /// `rect`, a rectangle on this display, in the workspace coordinates of
    /// window placements: they start at the top-left corner of the work area
    /// of the display, not of the screen.
    fn to_workspace(self, rect: RECT) -> RECT {
        offset(
            rect,
            self.monitor.left - self.work.left,
            self.monitor.top - self.work.top,
        )
    }
}

/// How far a window's rectangle reaches past what shows of it: the
/// invisible resize borders Windows 10 and 11 put around most windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Borders {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Borders {
    /// None when `visible` is not known (`None`) or not inside `whole`.
    fn between(whole: RECT, visible: Option<RECT>) -> Self {
        let Some(visible) = visible else {
            return Self::default();
        };
        Self {
            left: (visible.left - whole.left).max(0),
            top: (visible.top - whole.top).max(0),
            right: (whole.right - visible.right).max(0),
            bottom: (whole.bottom - visible.bottom).max(0),
        }
    }

    fn around(self, frame: RECT) -> RECT {
        RECT {
            left: frame.left - self.left,
            top: frame.top - self.top,
            right: frame.right + self.right,
            bottom: frame.bottom + self.bottom,
        }
    }
}

/// Where a window of `size`, borders included, goes so that what shows of
/// it is centred in `work` and fits in it.
fn placed(size: (i32, i32), borders: Borders, work: RECT) -> RECT {
    let shown = (
        size.0 - borders.left - borders.right,
        size.1 - borders.top - borders.bottom,
    );
    borders.around(centred(shown, work))
}

/// A rectangle of `size` in the middle of `work`, first shrunk to fit it.
/// When the work area has an odd pixel left over, it goes right and below.
fn centred(size: (i32, i32), work: RECT) -> RECT {
    let w = size.0.clamp(1, width(work).max(1));
    let h = size.1.clamp(1, height(work).max(1));
    let left = work.left + (width(work) - w) / 2;
    let top = work.top + (height(work) - h) / 2;
    RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

/// `size` in pixels at `from` DPI, in pixels at `to` DPI: the same size to
/// the eye, as Windows scales a window dragged between such displays.
fn rescaled(size: (i32, i32), from: u32, to: u32) -> (i32, i32) {
    let from = i64::from(from.max(1));
    let to = i64::from(to);
    let scale = |pixels: i32| {
        let scaled = (i64::from(pixels) * to + from / 2) / from;
        i32::try_from(scaled).unwrap_or(i32::MAX)
    };
    (scale(size.0), scale(size.1))
}

fn offset(rect: RECT, dx: i32, dy: i32) -> RECT {
    RECT {
        left: rect.left + dx,
        top: rect.top + dy,
        right: rect.right + dx,
        bottom: rect.bottom + dy,
    }
}

fn width(rect: RECT) -> i32 {
    rect.right - rect.left
}

fn height(rect: RECT) -> i32 {
    rect.bottom - rect.top
}

#[cfg(test)]
mod tests {
    use windows::{
        Win32::{
            Foundation::E_ACCESSDENIED,
            UI::WindowsAndMessaging::{FindWindowW, GetForegroundWindow},
        },
        core::w,
    };

    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    /// A 1920x1080 display at 100 % with the menu bar (35 px) on top and
    /// the dock (80 px) below.
    const WORK: RECT = RECT {
        left: 0,
        top: 35,
        right: 1920,
        bottom: 1000,
    };

    #[test]
    fn a_window_that_windows_will_not_move_can_come_forward_where_it_is() {
        let refused = MoveError::Refused(E_ACCESSDENIED.into());
        assert!(refused.can_come_forward());
        assert!(MoveError::NoScreen.can_come_forward());
    }

    #[test]
    fn a_window_that_is_gone_or_hung_should_be_left_alone() {
        assert!(!MoveError::Gone.can_come_forward());
        assert!(!MoveError::NotResponding.can_come_forward());
    }

    /// Needs Task Manager open and not minimized; brings it to the front.
    #[test]
    #[ignore = "needs Task Manager open, and brings it to the front"]
    fn native_administrator_window_should_stay_and_come_forward() -> windows::core::Result<()> {
        // SAFETY: Read-only lookups.
        let window = unsafe { FindWindowW(w!("TaskManagerWindow"), None)? };
        let before = tracker::visible_rect(window.0 as isize);
        // The display nearest to this corner; whichever it is, moving is refused.
        let moved = bring_to_screen_at(window.0 as isize, POINT { x: 5000, y: 5000 });
        assert!(
            matches!(&moved, Err(MoveError::Refused(error)) if error.code() == E_ACCESSDENIED),
            "{moved:?}"
        );
        assert_eq!(tracker::visible_rect(window.0 as isize), before);
        thread::sleep(Duration::from_millis(300));
        // SAFETY: Read-only lookup.
        assert_eq!(unsafe { GetForegroundWindow() }, window);
        Ok(())
    }

    #[test]
    fn a_window_that_fits_is_centred_in_the_work_area() {
        assert_eq!(centred((800, 600), WORK), rect(560, 217, 1360, 817));
        // An odd pixel left over goes right and below.
        assert_eq!(centred((801, 600), WORK), rect(559, 217, 1360, 817));
    }

    #[test]
    fn a_window_larger_than_the_work_area_is_shrunk_to_it() {
        assert_eq!(centred((2500, 600), WORK), rect(0, 217, 1920, 817));
        assert_eq!(centred((2500, 1400), WORK), WORK);
        // Nothing smaller than a pixel, even from nonsense.
        assert_eq!(centred((0, -5), WORK), rect(959, 517, 960, 518));
    }

    #[test]
    fn displays_left_of_or_above_the_primary_one_have_negative_coordinates() {
        let work = rect(-1920, -1080, 0, -40);
        assert_eq!(centred((1000, 500), work), rect(-1460, -810, -460, -310));
        assert_eq!(centred((4000, 3000), work), work);
    }

    #[test]
    fn a_window_keeps_its_size_to_the_eye_on_a_display_of_another_scale() {
        // 100 % to 150 %, and back.
        assert_eq!(rescaled((1000, 700), 96, 144), (1500, 1050));
        assert_eq!(rescaled((1500, 1050), 144, 96), (1000, 700));
        // 125 % to 175 %, rounding to the nearest pixel.
        assert_eq!(rescaled((1001, 333), 120, 168), (1401, 466));
        // The same scale changes nothing.
        assert_eq!(rescaled((1234, 567), 120, 120), (1234, 567));
        // A DPI Windows failed to give is not a division by zero.
        assert_eq!(rescaled((10, 10), 0, 96), (960, 960));
    }

    #[test]
    fn what_shows_of_a_window_is_centred_and_its_borders_hang_outside() {
        // Windows 11 at 100 %: 7 px each side and below, none above.
        let borders = Borders {
            left: 7,
            top: 0,
            right: 7,
            bottom: 7,
        };
        let whole = placed((814, 607), borders, WORK);
        let shown = rect(whole.left + 7, whole.top, whole.right - 7, whole.bottom - 7);
        assert_eq!(shown, centred((800, 600), WORK));
        // Too large: what shows fills the work area exactly.
        let whole = placed((3000, 2000), borders, WORK);
        assert_eq!(
            rect(whole.left + 7, whole.top, whole.right - 7, whole.bottom - 7),
            WORK
        );
    }

    #[test]
    fn borders_are_measured_from_the_visible_frame() {
        let whole = rect(93, 100, 907, 707);
        let visible = rect(100, 100, 900, 700);
        let borders = Borders::between(whole, Some(visible));
        assert_eq!(
            borders,
            Borders {
                left: 7,
                top: 0,
                right: 7,
                bottom: 7,
            }
        );
        assert_eq!(borders.around(visible), whole);
        // Unknown, or nonsense, gives none.
        assert_eq!(Borders::between(whole, None), Borders::default());
        assert_eq!(
            Borders::between(visible, Some(whole)),
            Borders::default(),
            "a frame larger than the window has no borders"
        );
    }

    #[test]
    fn placements_count_from_the_corner_of_the_displays_work_area() {
        let screen = Screen {
            monitor: rect(0, 0, 1920, 1080),
            work: WORK,
            dpi: 96,
        };
        assert_eq!(
            screen.to_workspace(rect(560, 217, 1360, 817)),
            rect(560, 182, 1360, 782)
        );
        // A second display to the left, its taskbar on its left side.
        let left = Screen {
            monitor: rect(-2560, 0, 0, 1440),
            work: rect(-2512, 0, 0, 1440),
            dpi: 144,
        };
        assert_eq!(
            left.to_workspace(rect(-2000, 100, -1000, 900)),
            rect(-2048, 100, -1048, 900)
        );
    }
}
