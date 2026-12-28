//! Text on the clipboard, for the fields that Muelle draws itself.
use windows::Win32::{
    Foundation::{HANDLE, HGLOBAL, HWND},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
};

/// The clipboard, open for the window `owner` until it goes out of scope.
struct Clipboard;

impl Clipboard {
    fn open(owner: isize) -> Option<Self> {
        // SAFETY: A live window of the caller's. Another program may have it
        // open: then there is nothing to do.
        unsafe { OpenClipboard(Some(HWND(owner as *mut _))) }.ok()?;
        Some(Self)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: Opened by this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

/// The text there, if any.
#[must_use]
pub fn text(owner: isize) -> Option<String> {
    let _open = Clipboard::open(owner)?;
    // SAFETY: The clipboard is open, and keeps its memory until it closes.
    unsafe {
        let data = GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?;
        let memory = HGLOBAL(data.0);
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return None;
        }
        let most = GlobalSize(memory) / size_of::<u16>();
        let units = std::slice::from_raw_parts(start, most);
        let end = units.iter().position(|unit| *unit == 0).unwrap_or(most);
        let text = String::from_utf16_lossy(&units[..end]);
        let _ = GlobalUnlock(memory);
        Some(text)
    }
}

/// Puts text there instead of whatever it had; whether that worked.
pub fn set_text(owner: isize, text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let Some(_open) = Clipboard::open(owner) else {
        return false;
    };
    // SAFETY: The memory is written before the clipboard takes it over; if
    // it does not, a few bytes are lost.
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, size_of_val(&units[..])) else {
            return false;
        };
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), start, units.len());
        let _ = GlobalUnlock(memory);
        EmptyClipboard().is_ok()
            && SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))).is_ok()
    }
}
