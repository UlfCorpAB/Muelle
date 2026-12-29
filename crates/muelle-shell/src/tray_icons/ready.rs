//! Windows' own flyout with the hidden icons, open as far as Windows and the
//! apps can tell, but see-through and out of the mouse's way.
//!
//! Some apps ask where their icon is before they open their menu
//! (`Shell_NotifyIconGetRect`: every one made with Tauri, and Parsec). While
//! the flyout is shut Windows answers `S_FALSE` with the place of the arrow,
//! and those apps then do nothing at all.
use super::{TrayIcon, flyout};
use std::sync::Mutex;
use windows::Win32::{
    Foundation::{HWND, RECT, S_OK},
    UI::{Shell::NOTIFYICONIDENTIFIER, WindowsAndMessaging::*},
};

const AWAY: i32 = -32_000;
const GHOST: isize = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;

/// How the flyout was, and how many need it now.
struct Held {
    flyout: isize,
    at: RECT,
    style: isize,
    users: usize,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

/// The flyout is ready for as long as one of these lives.
pub struct Ready(());

#[link(name = "shell32")]
unsafe extern "system" {
    // The one in the `windows` crate does not tell `S_FALSE` from `S_OK`.
    fn Shell_NotifyIconGetRect(icon: *const NOTIFYICONIDENTIFIER, place: *mut RECT) -> i32;
}

/// Where Windows says an icon is, as strictly as those apps ask.
pub(super) fn place(icon: &TrayIcon) -> Option<RECT> {
    let one = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: icon.window(),
        uID: icon.id,
        ..Default::default()
    };
    let mut rect = RECT::default();
    // SAFETY: A read-only question, with a valid output.
    let answer = unsafe { Shell_NotifyIconGetRect(&one, &mut rect) };
    (answer == S_OK.0).then_some(rect)
}

fn put(flyout: HWND, x: i32, y: i32, also: SET_WINDOW_POS_FLAGS) {
    let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | also;
    // SAFETY: Explorer's window, which `drop` puts back.
    let _ = unsafe { SetWindowPos(flyout, None, x, y, 0, 0, flags) };
}

impl Ready {
    /// `None` if the user has it open, or if there is none.
    pub(super) fn new(flyout: HWND) -> Option<Self> {
        let mut held = HELD.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(held) = held.as_mut() {
            held.users += 1;
            return Some(Self(()));
        }
        let mut at = RECT::default();
        // SAFETY: Styles and place of Explorer's window, put back on drop.
        unsafe {
            let now = GetWindowLongPtrW(flyout, GWL_EXSTYLE);
            // Explorer never makes it see-through: that was a Muelle which
            // ended before it could put it back.
            let left_behind = now & GHOST == GHOST;
            if IsWindowVisible(flyout).as_bool() && !left_behind {
                return None;
            }
            GetWindowRect(flyout, &mut at).ok()?;
            let style = if left_behind { now & !GHOST } else { now };
            SetWindowLongPtrW(flyout, GWL_EXSTYLE, style | GHOST);
            if SetLayeredWindowAttributes(flyout, Default::default(), 0, LWA_ALPHA).is_err() {
                SetWindowLongPtrW(flyout, GWL_EXSTYLE, style);
                return None;
            }
            put(flyout, AWAY, AWAY, SWP_SHOWWINDOW);
            *held = Some(Held {
                flyout: flyout.0 as isize,
                at,
                style,
                users: 1,
            });
        }
        Some(Self(()))
    }

    /// With `icon` right under the pointer: that is where some of those apps
    /// open their menu or their window.
    #[must_use]
    pub fn under(icon: &TrayIcon, (x, y): (i32, i32)) -> Option<Self> {
        let (flyout, _) = flyout()?;
        let ready = Self::new(flyout)?;
        let mut now = RECT::default();
        // SAFETY: A read-only question.
        unsafe { GetWindowRect(flyout, &mut now) }.ok()?;
        // One that goes by a GUID is not known by its window. Near is enough.
        let button = place(icon).unwrap_or(now);
        put(
            flyout,
            now.left + x - (button.left + button.right) / 2,
            now.top + y - (button.top + button.bottom) / 2,
            SET_WINDOW_POS_FLAGS(0),
        );
        Some(ready)
    }
}

impl Drop for Ready {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap_or_else(|error| error.into_inner());
        let Some(one) = held.as_mut() else {
            return;
        };
        one.users -= 1;
        if one.users > 0 {
            return;
        }
        let flyout = HWND(one.flyout as *mut _);
        put(flyout, one.at.left, one.at.top, SWP_HIDEWINDOW);
        // SAFETY: As it was before `new`.
        unsafe { SetWindowLongPtrW(flyout, GWL_EXSTYLE, one.style) };
        *held = None;
    }
}
