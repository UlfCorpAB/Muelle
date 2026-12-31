//! The Windows key pressed alone, for the dock's own start menu.
//!
//! A low-level keyboard hook, on a thread of its own as the mouse's in the
//! dock: every key passes through it, so it only looks whether it is the
//! Windows key and lets everything else go on. Nothing is kept or written.
//!
//! Windows opens its Start when the key is let go of with nothing pressed in
//! between. So that release is held back, and sent again after a key that no
//! keyboard has: to Windows it was then a shortcut. Its own Start is still
//! there with Ctrl+Esc, and while a program running as administrator is in
//! front, whose keys Windows shows to nobody.

use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicIsize, AtomicU32, Ordering},
        mpsc::channel,
    },
    thread::{self, JoinHandle},
};

use muelle_core::win_key::{Lone, Stroke, Verdict};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{
                GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
            },
        },
        UI::{
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
                KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_LWIN, VK_RWIN,
            },
            WindowsAndMessaging::{
                CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_UP,
                MSG, PM_NOREMOVE, PeekMessageW, PostMessageW, PostThreadMessageW,
                SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_QUIT,
            },
        },
    },
    core::{Error, Result},
};

/// Comes with every key the dock presses itself, so that the hook leaves them
/// alone.
pub(crate) const OURS: usize = 0x4D55_454C;

/// No keyboard has it and Windows gives it no meaning.
const UNUSED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static MESSAGE: AtomicU32 = AtomicU32::new(0);
/// The two keys that count as the Windows key.
static KEYS: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static LONE: Cell<Lone> = const { Cell::new(Lone::new()) };
}

pub struct WinKey {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

impl WinKey {
    /// Posts `message` to `window` each time the key is pressed alone, until
    /// this is dropped. There can be only one.
    pub fn start(window: isize, message: u32) -> Result<Self> {
        Self::watching([VK_LWIN, VK_RWIN], window, message)
    }

    fn watching(keys: [VIRTUAL_KEY; 2], window: isize, message: u32) -> Result<Self> {
        WINDOW.store(window, Ordering::Relaxed);
        MESSAGE.store(message, Ordering::Relaxed);
        KEYS.store(
            u32::from(keys[0].0) << 16 | u32::from(keys[1].0),
            Ordering::Relaxed,
        );
        let (sender, receiver) = channel();
        let join = thread::Builder::new()
            .name("muelle-win-key".into())
            .spawn(move || {
                // SAFETY: This thread owns its message queue and the hook,
                // which it removes before it ends.
                unsafe {
                    let mut msg = MSG::default();
                    let _ = PeekMessageW(&raw mut msg, None, 0, 0, PM_NOREMOVE);
                    // What is typed waits for this thread: it goes first.
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                    let hook = GetModuleHandleW(None).and_then(|module| {
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0)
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
                    while GetMessageW(&raw mut msg, None, 0, 0).0 > 0 {}
                    let _ = UnhookWindowsHookEx(hook);
                }
            })
            .map_err(|error| Error::new(E_FAIL, error.to_string()))?;
        match receiver.recv() {
            Ok(Ok(thread)) => Ok(Self {
                thread,
                join: Some(join),
            }),
            failed => {
                WINDOW.store(0, Ordering::Relaxed);
                let _ = join.join();
                Err(failed.map_or_else(
                    |_| Error::new(E_FAIL, "the keyboard thread ended"),
                    |hook| hook.err().unwrap_or_else(Error::empty),
                ))
            }
        }
    }
}

impl Drop for WinKey {
    fn drop(&mut self) {
        WINDOW.store(0, Ordering::Relaxed);
        // SAFETY: Posting to the queue created before the thread was ready.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let window = WINDOW.load(Ordering::Relaxed);
    if code == HC_ACTION as i32 && window != 0 {
        // SAFETY: For this hook `l` points to the key's description.
        let key = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        let keys = KEYS.load(Ordering::Relaxed);
        let mut lone = LONE.get();
        let verdict = lone.on(Stroke {
            is_win: key.vkCode == keys >> 16 || key.vkCode == keys & 0xFFFF,
            down: !key.flags.contains(LLKHF_UP),
            ours: key.dwExtraInfo == OURS,
            at: key.time,
        });
        LONE.set(lone);
        if verdict == Verdict::Alone && let_go_unnoticed(key) {
            // SAFETY: A scalar notification, never a call that waits.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(window as *mut _)),
                    MESSAGE.load(Ordering::Relaxed),
                    WPARAM(0),
                    LPARAM(0),
                )
            };
            // In its place come the unused key and this release again.
            return LRESULT(1);
        }
    }
    // SAFETY: Passes the key on unchanged.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Lets go of `key` in a way that opens nothing. It also makes the dock the
/// last to have pressed something, which is who Windows lets take the
/// keyboard. `false` if Windows did not accept it.
fn let_go_unnoticed(key: &KBDLLHOOKSTRUCT) -> bool {
    let mut up = KEYEVENTF_KEYUP;
    if key.flags.contains(LLKHF_EXTENDED) {
        up |= KEYEVENTF_EXTENDEDKEY;
    }
    let inputs = [
        press(UNUSED, 0, KEYBD_EVENT_FLAGS(0)),
        press(UNUSED, 0, KEYEVENTF_KEYUP),
        press(VIRTUAL_KEY(key.vkCode as u16), key.scanCode as u16, up),
    ];
    // SAFETY: The array lives through the call.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}

/// A key as the dock presses it.
pub(crate) fn press(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OURS,
            },
        },
    }
}

#[cfg(test)]
#[path = "win_key/tests.rs"]
mod tests;
