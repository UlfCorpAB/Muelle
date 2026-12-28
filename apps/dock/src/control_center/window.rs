//! The panel's window: it takes the keyboard while it is open, and tells the
//! app what the pointer and the keys do.
use crate::gfx::Gfx;
use anyhow::Result;
use std::{cell::Cell, sync::OnceLock};
use windows::{
    UI::Composition::{ContainerVisual, Desktop::DesktopWindowTarget, Visual},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::{
            Controls::WM_MOUSELEAVE,
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
                TrackMouseEvent, VK_CONTROL, VK_MENU, VK_SHIFT,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Interface, w},
};

/// What happened in the window. Points are in its pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// And whether the button is down.
    Move(f32, f32, bool),
    Leave,
    Press(f32, f32),
    DoublePress(f32, f32),
    Release(f32, f32),
    /// Notches of the wheel, up being positive.
    Wheel(f32),
    Key(Key),
    Text(String),
    /// Something else was clicked or came to the front.
    Away,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: u16,
    pub shift: bool,
    pub ctrl: bool,
}

/// `MK_LBUTTON`, in what comes with a move of the pointer.
const LEFT_DOWN: usize = 1;
/// Sent to itself: closing may not happen in the middle of an activation.
const AWAY: u32 = WM_APP + 1;

pub struct Window {
    hwnd: HWND,
    target: DesktopWindowTarget,
    /// Who had the keyboard before.
    previous: HWND,
}

impl Window {
    /// Hidden until `show`. `bounds` include the room for the shadow.
    pub fn new(gfx: &Gfx, bounds: RECT, root: &ContainerVisual) -> Result<Self> {
        let hwnd = create(bounds)?;
        // SAFETY: Our own live window; it is destroyed if this fails.
        let target = unsafe {
            gfx.compositor
                .cast::<ICompositorDesktopInterop>()
                .and_then(|interop| interop.CreateDesktopWindowTarget(hwnd, true))
        };
        let target = match target {
            Ok(target) => target,
            Err(error) => {
                // SAFETY: Our own window, which nothing uses.
                let _ = unsafe { DestroyWindow(hwnd) };
                return Err(error.into());
            }
        };
        let window = Self {
            hwnd,
            target,
            previous: HWND::default(),
        };
        window.target.SetRoot(root)?;
        Ok(window)
    }

    /// Shows another view in it.
    pub fn set_root(&self, root: &ContainerVisual) -> Result<()> {
        self.target.SetRoot(root)?;
        Ok(())
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Shows it and takes the keyboard. Only for a click of the user's.
    pub fn show(&mut self) {
        // SAFETY: Our own window on its own thread.
        unsafe {
            self.previous = GetForegroundWindow();
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    /// Shows it without taking the keyboard from anyone.
    #[cfg(test)]
    pub fn show_quietly(&self) {
        // SAFETY: As above.
        let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
    }

    /// Makes it so large, in pixels, from the same corner.
    pub fn resize(&self, width: i32, height: i32) {
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: Our own window.
        let _ = unsafe { SetWindowPos(self.hwnd, None, 0, 0, width, height, flags) };
    }

    /// Out of the way of every click, with the keyboard still its own.
    pub fn shrink(&self) {
        self.resize(0, 0);
    }

    /// Gives the keyboard back, unless it went somewhere else already.
    pub fn leave(&self) {
        // SAFETY: Handles are checked before they are used.
        unsafe {
            if GetForegroundWindow() != self.hwnd {
                return;
            }
            let previous = if IsWindow(Some(self.previous)).as_bool()
                && IsWindowVisible(self.previous).as_bool()
                && !IsIconic(self.previous).as_bool()
            {
                self.previous
            } else {
                GetShellWindow()
            };
            let _ = SetForegroundWindow(previous);
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // The compositor outlives every window, but its targets must not.
        let _ = self.target.SetRoot(None::<&Visual>);
        let _ = self.target.Close();
        self.leave();
        // SAFETY: Our own window.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

fn create(bounds: RECT) -> Result<HWND> {
    static CLASS: OnceLock<()> = OnceLock::new();
    // SAFETY: A window class and a window of our own.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("MuelleControlCenter");
        CLASS.get_or_init(|| {
            RegisterClassW(&WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class,
            w!("Muelle"),
            WS_POPUP,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        muelle_shell::system::enable_backdrop(hwnd.0 as isize);
        Ok(hwnd)
    }
}

fn tell(event: Event) {
    crate::app::control_center_event(event);
}

fn is_down(key: u16) -> bool {
    // SAFETY: Reads the state of a key.
    unsafe { GetKeyState(i32::from(key)) < 0 }
}

thread_local! {
    /// The first half of a character that comes in two messages.
    static HALF: Cell<Option<u16>> = const { Cell::new(None) };
    /// Windows will say when the pointer leaves.
    static FOLLOWED: Cell<bool> = const { Cell::new(false) };
}

/// The text of a WM_CHAR, once it is whole; nothing for control codes.
fn typed(unit: u16) -> Option<String> {
    let half = HALF.take();
    if (0xD800..0xDC00).contains(&unit) {
        HALF.set(Some(unit));
        return None;
    }
    let units: Vec<u16> = half.into_iter().chain([unit]).collect();
    let text = String::from_utf16(&units).ok()?;
    (!text.chars().any(char::is_control)).then_some(text)
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (x, y) = (l.0 as u32 as i16, (l.0 as u32 >> 16) as i16);
    let (x, y) = (f32::from(x), f32::from(y));
    match msg {
        WM_MOUSEMOVE => {
            if !FOLLOWED.replace(true) {
                let mut follow = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: The request lives through the call.
                let _ = unsafe { TrackMouseEvent(&raw mut follow) };
            }
            tell(Event::Move(x, y, w.0 & LEFT_DOWN != 0));
        }
        WM_MOUSELEAVE => {
            FOLLOWED.set(false);
            tell(Event::Leave);
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // SAFETY: Our own window: the release has to come here too.
            unsafe { SetCapture(hwnd) };
            tell(if msg == WM_LBUTTONDOWN {
                Event::Press(x, y)
            } else {
                Event::DoublePress(x, y)
            });
        }
        WM_LBUTTONUP => {
            // SAFETY: Taken above.
            let _ = unsafe { ReleaseCapture() };
            tell(Event::Release(x, y));
        }
        WM_MOUSEWHEEL => {
            let notches = f32::from((w.0 as u32 >> 16) as i16) / WHEEL_DELTA as f32;
            tell(Event::Wheel(notches));
        }
        WM_KEYDOWN => {
            let ctrl = is_down(VK_CONTROL.0);
            tell(Event::Key(Key {
                code: w.0 as u16,
                shift: is_down(VK_SHIFT.0),
                // AltGr is Ctrl and Alt: it writes, it is no shortcut.
                ctrl: ctrl && !is_down(VK_MENU.0),
            }));
            let msg = MSG {
                hwnd,
                message: msg,
                wParam: w,
                lParam: l,
                ..Default::default()
            };
            // The dock's own loop translates no keys into text.
            // SAFETY: The message lives through the call.
            let _ = unsafe { TranslateMessage(&raw const msg) };
        }
        WM_CHAR => {
            if let Some(text) = typed(w.0 as u16) {
                tell(Event::Text(text));
            }
        }
        WM_ACTIVATE if w.0 & 0xffff == WA_INACTIVE as usize => {
            // SAFETY: A message to our own window.
            let _ = unsafe { PostMessageW(Some(hwnd), AWAY, WPARAM(0), LPARAM(0)) };
        }
        AWAY | WM_CLOSE => tell(Event::Away),
        WM_SETCURSOR => {
            // SAFETY: One of Windows' own cursors.
            unsafe {
                if let Ok(cursor) = LoadCursorW(None, IDC_ARROW) {
                    SetCursor(Some(cursor));
                }
            }
            return LRESULT(1);
        }
        // SAFETY: The message as it came.
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::typed;

    #[test]
    fn text_should_come_whole_and_without_control_codes() {
        assert_eq!(typed(u16::from(b'a')).as_deref(), Some("a"));
        assert_eq!(typed(0x08), None, "Backspace is a key");
        assert_eq!(typed(0x7f), None, "Ctrl+Backspace too");
        assert_eq!(
            (typed(0xD83C), typed(0xDFB5).as_deref()),
            (None, Some("🎵"))
        );
        assert_eq!(
            (typed(0xD83C), typed(u16::from(b'a'))),
            (None, None),
            "half of one"
        );
        assert_eq!(typed(u16::from(b'b')).as_deref(), Some("b"));
    }
}
