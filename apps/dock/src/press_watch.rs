//! Left-button presses and releases anywhere on screen, seen before the app
//! under the pointer gets them, so the genie can get ready while a window's
//! minimize button is held down (see `App::on_screen_press`).
//!
//! A low-level mouse hook does this, and every mouse event on the system
//! passes through it, movements included. So it lives on a thread of its own
//! that only forwards presses and releases to the dock: the UI thread, which
//! waits for the display while it animates, never sits between the mouse and
//! the screen. Apps that draw their own title bar (Discord, Firefox, Steam)
//! handle their buttons themselves, without the mouse capture that Windows'
//! own buttons take, so there is no window event to listen for instead.

use std::{
    sync::{
        atomic::{AtomicIsize, Ordering},
        mpsc::channel,
    },
    thread::{self, JoinHandle},
};

use anyhow::Result;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HC_ACTION, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW,
        PostMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL,
        WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT,
    },
};

/// Posted to the dock for each press (`WPARAM` 1) and release (0) of the
/// left button, with the point packed into `LPARAM` (see [`point`]).
pub const PRESSED: u32 = WM_APP + 27;

/// The dock window the presses go to, or 0.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub struct PressWatch {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

impl PressWatch {
    /// Starts forwarding presses to `window`.
    pub fn start(window: HWND) -> Result<Self> {
        WINDOW.store(window.0 as isize, Ordering::Relaxed);
        let (sender, receiver) = channel();
        let join = thread::Builder::new()
            .name("muelle-presses".into())
            .spawn(move || {
                // SAFETY: This thread owns its message queue and the hook,
                // which it removes before it ends.
                unsafe {
                    let mut msg = MSG::default();
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    let hook = GetModuleHandleW(None).and_then(|module| {
                        SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(module.into()), 0)
                    });
                    let hook = match hook {
                        Ok(hook) => hook,
                        Err(error) => {
                            let _ = sender.send(Err(error));
                            return;
                        }
                    };
                    let _ = sender.send(Ok(GetCurrentThreadId()));
                    // The hook is called from inside this loop.
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
                    let _ = UnhookWindowsHookEx(hook);
                }
            })?;
        match receiver.recv() {
            Ok(Ok(thread)) => Ok(Self {
                thread,
                join: Some(join),
            }),
            result => {
                WINDOW.store(0, Ordering::Relaxed);
                let _ = join.join();
                Err(anyhow::anyhow!(
                    "no se pudieron observar las pulsaciones: {result:?}"
                ))
            }
        }
    }
}

impl Drop for PressWatch {
    fn drop(&mut self) {
        WINDOW.store(0, Ordering::Relaxed);
        // SAFETY: Posting to the queue created before the thread reported ready.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// The point a [`PRESSED`] message carries.
pub fn point(packed: LPARAM) -> POINT {
    // Points left of or above the main display are negative.
    POINT {
        x: i32::from(packed.0 as u16 as i16),
        y: i32::from((packed.0 >> 16) as u16 as i16),
    }
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let message = w.0 as u32;
    if code == HC_ACTION as i32 && (message == WM_LBUTTONDOWN || message == WM_LBUTTONUP) {
        let window = WINDOW.load(Ordering::Relaxed);
        if window != 0 {
            // SAFETY: For these messages `l` points to the event's description.
            let at = unsafe { (*(l.0 as *const MSLLHOOKSTRUCT)).pt };
            let packed = (at.y as u32 & 0xFFFF) << 16 | (at.x as u32 & 0xFFFF);
            // SAFETY: A scalar notification, never a call that waits for the dock.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(window as *mut _)),
                    PRESSED,
                    WPARAM(usize::from(message == WM_LBUTTONDOWN)),
                    LPARAM(packed as i32 as isize),
                );
            }
        }
    }
    // SAFETY: Passes the event on unchanged.
    unsafe { CallNextHookEx(None, code, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packed_point_reads_back_on_any_display() {
        for (x, y) in [(0, 0), (2559, 1439), (-1920, -302), (3640, -1)] {
            let packed = (y as u32 & 0xFFFF) << 16 | (x as u32 & 0xFFFF);
            let back = point(LPARAM(packed as i32 as isize));
            assert_eq!((back.x, back.y), (x, y));
        }
    }
}
