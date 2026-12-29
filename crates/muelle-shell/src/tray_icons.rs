//! The notification area's hidden icons, read from the toolbar inside
//! Windows' own flyout, and the clicks Windows would send to their apps.
//! Nothing here runs or is kept while nobody asks.
//!
//! Newer Windows 11 draws that flyout without a toolbar: `read` finds none
//! there, and the flyout itself has to be opened (`launcher`).
mod ready;

use crate::icons::{IconImage, icon_image};
pub use ready::Ready;
use std::{ffi::c_void, sync::Mutex, thread::sleep, time::Duration};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, HDC, SelectObject,
        },
        System::{
            Diagnostics::Debug::ReadProcessMemory,
            Memory::{
                MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx,
            },
            Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_OPERATION,
                PROCESS_VM_READ, PROCESS_VM_WRITE,
            },
        },
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const TB_GETBUTTON: u32 = WM_USER + 23;
const TB_BUTTONCOUNT: u32 = WM_USER + 24;
const TB_GETITEMRECT: u32 = WM_USER + 29;
const TB_GETBUTTONTEXTW: u32 = WM_USER + 75;
const TBSTATE_HIDDEN: u8 = 8;
const NIS_HIDDEN: u32 = 1;
/// What a mouse click on an icon is told as, besides the click.
const NIN_SELECT: u32 = WM_USER;
/// How long Explorer may take to answer one question.
const PATIENCE_MS: u32 = 500;
/// Room for a button, a rectangle and a text in Explorer's memory.
const ROOM: usize = 4096;
/// How long an app may take to hear of a click, and to ask where its icon is.
const HEARD_WITHIN: Duration = Duration::from_millis(500);
/// More icons than anyone has: whatever says so is not the toolbar.
const MOST: usize = 200;

/// One icon, and what its app has to be told about.
#[derive(Clone)]
pub struct TrayIcon {
    window: isize,
    id: u32,
    message: u32,
    version: u32,
    /// What Windows shows when the pointer rests on it.
    pub text: String,
    pub image: IconImage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Left,
    /// The second one of two.
    Double,
    Right,
    Middle,
}

/// What Explorer keeps for a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Data {
    window: isize,
    id: u32,
    message: u32,
    hidden: bool,
    version: u32,
    icon: isize,
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(std::array::from_fn(|index| bytes[at + index]))
}

fn isize_at(bytes: &[u8], at: usize) -> isize {
    isize::from_le_bytes(std::array::from_fn(|index| bytes[at + index]))
}

/// A `TBBUTTON`: its command, whether it shows, and where its data is.
fn button(bytes: &[u8; 32]) -> (u32, bool, isize) {
    let shows = bytes[8] & TBSTATE_HIDDEN == 0;
    (u32_at(bytes, 4), shows, isize_at(bytes, 16))
}

fn data(bytes: &[u8; 32]) -> Data {
    Data {
        window: isize_at(bytes, 0),
        id: u32_at(bytes, 8),
        message: u32_at(bytes, 12),
        hidden: u32_at(bytes, 16) & NIS_HIDDEN != 0,
        version: u32_at(bytes, 20),
        icon: isize_at(bytes, 24),
    }
}

/// What a click is told as, one message after another: the pair that comes
/// with each depends on what the app asked for (`NIM_SETVERSION`).
fn told(version: u32, id: u32, click: Click, at: (i32, i32)) -> Vec<(usize, isize)> {
    let events: &[u32] = match (click, version) {
        (Click::Left, 0..=2) => &[WM_LBUTTONDOWN, WM_LBUTTONUP],
        (Click::Left, _) => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
        (Click::Double, 0..=2) => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        (Click::Double, _) => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT],
        (Click::Right, 0..=2) => &[WM_RBUTTONDOWN, WM_RBUTTONUP],
        (Click::Right, _) => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        (Click::Middle, _) => &[WM_MBUTTONDOWN, WM_MBUTTONUP],
    };
    let word = |value: i32| (value as u32) & 0xFFFF;
    events
        .iter()
        .map(|&event| {
            if version >= 4 {
                let point = word(at.1) << 16 | word(at.0);
                (point as usize, (id << 16 | event) as isize)
            } else {
                (id as usize, event as isize)
            }
        })
        .collect()
}

impl TrayIcon {
    /// An icon as its app registers it: `message` is what `window` hears of
    /// clicks, in the way of `version`.
    #[must_use]
    pub fn new(window: isize, (id, message, version): (u32, u32, u32), image: IconImage) -> Self {
        Self {
            window,
            id,
            message,
            version,
            text: String::new(),
            image,
        }
    }

    /// The same icon, whatever its picture and text are now.
    #[must_use]
    pub fn is(&self, other: &Self) -> bool {
        (self.window, self.id) == (other.window, other.id)
    }

    /// The program it belongs to; none once its window is gone.
    #[must_use]
    pub fn process(&self) -> Option<u32> {
        process_of(self.window)
    }

    #[must_use]
    pub(crate) fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    /// Tells the app of a click with the pointer at `at`, and lets it come
    /// to the front for it. The caller has to be there itself.
    pub fn click(&self, click: Click, at: (i32, i32)) -> windows::core::Result<()> {
        // SAFETY: Messages without pointers; Windows checks the window.
        unsafe {
            if let Some(process) = self.process() {
                let _ = AllowSetForegroundWindow(process);
            }
            for (w, l) in told(self.version, self.id, click, at) {
                PostMessageW(Some(self.window()), self.message, WPARAM(w), LPARAM(l))?;
            }
        }
        Ok(())
    }

    /// The same, with the icon where the app would look for it. Waits until
    /// the app has heard of it, so this is not for the dock's own thread.
    pub fn click_in_place(&self, click: Click, at: (i32, i32)) -> windows::core::Result<()> {
        let ready = Ready::under(self, at);
        self.click(click, at)?;
        if ready.is_some() {
            sleep(HEARD_WITHIN);
        }
        Ok(())
    }
}

fn process_of(window: isize) -> Option<u32> {
    let mut process = 0;
    // SAFETY: A valid output; Windows checks the window.
    unsafe { GetWindowThreadProcessId(HWND(window as *mut _), Some(&mut process)) };
    (process != 0).then_some(process)
}

/// The icons in Windows' flyout, in its order. `None` where they cannot be
/// read: then only Windows can show them. Explorer answers a few questions
/// for each, so this is not for the dock's own thread.
#[must_use]
pub fn read() -> Option<Vec<TrayIcon>> {
    let (flyout, toolbar) = flyout()?;
    let explorer = Explorer::of(toolbar)?;
    let count = usize::try_from(ask(toolbar, TB_BUTTONCOUNT, 0, 0)?).ok()?;
    if count == 0 || count > MOST {
        return None;
    }
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for index in 0..count {
        let Some((command, true, at)) = explorer.button(toolbar, index) else {
            continue;
        };
        let Some(data) = explorer.read::<32>(at).map(|bytes| data(&bytes)) else {
            continue;
        };
        // An app that crashed leaves its icon until the pointer passes it.
        if data.hidden || process_of(data.window).is_none() {
            continue;
        }
        let image = icon_image(HICON(data.icon as *mut _));
        if image.is_none() {
            missing.push((found.len(), data, explorer.rect(toolbar, index)));
        }
        found.push(TrayIcon {
            window: data.window,
            id: data.id,
            message: data.message,
            version: data.version,
            text: explorer.text(toolbar, command).unwrap_or_default(),
            image: image.unwrap_or(IconImage {
                width: 0,
                height: 0,
                bgra: Vec::new(),
            }),
        });
    }
    for (index, image) in painted(flyout, toolbar, &missing) {
        found[index].image = image;
    }
    found.retain(|icon| icon.image.width > 0);
    Some(found)
}

fn flyout() -> Option<(HWND, HWND)> {
    // SAFETY: Read-only lookups.
    unsafe {
        let flyout = FindWindowW(w!("NotifyIconOverflowWindow"), None).ok()?;
        let toolbar = FindWindowExW(Some(flyout), None, w!("ToolbarWindow32"), None).ok()?;
        Some((flyout, toolbar))
    }
}

fn ask(toolbar: HWND, message: u32, w: usize, l: isize) -> Option<isize> {
    let mut answer = 0;
    // SAFETY: Any address passed on is one of Explorer's own.
    let answered = unsafe {
        SendMessageTimeoutW(
            toolbar,
            message,
            WPARAM(w),
            LPARAM(l),
            SMTO_ABORTIFHUNG,
            PATIENCE_MS,
            Some(&mut answer),
        )
    };
    (answered.0 != 0).then_some(answer as isize)
}

/// Explorer, with a little of its memory to answer in.
struct Explorer {
    process: HANDLE,
    room: *mut c_void,
}

impl Explorer {
    fn of(toolbar: HWND) -> Option<Self> {
        let process = process_of(toolbar.0 as isize)?;
        let access = PROCESS_VM_OPERATION
            | PROCESS_VM_READ
            | PROCESS_VM_WRITE
            | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: Both are given back on drop.
        unsafe {
            let process = OpenProcess(access, false, process).ok()?;
            let kind = MEM_COMMIT | MEM_RESERVE;
            let room = VirtualAllocEx(process, None, ROOM, kind, PAGE_READWRITE);
            if room.is_null() {
                let _ = CloseHandle(process);
                return None;
            }
            Some(Self { process, room })
        }
    }

    fn read<const N: usize>(&self, at: isize) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        self.read_into(at, &mut bytes)?;
        Some(bytes)
    }

    fn read_into(&self, at: isize, bytes: &mut [u8]) -> Option<()> {
        // SAFETY: The buffer is as long as it says; Windows checks the address.
        unsafe {
            ReadProcessMemory(
                self.process,
                at as *const c_void,
                bytes.as_mut_ptr().cast(),
                bytes.len(),
                None,
            )
            .ok()
        }
    }

    fn answer(&self, toolbar: HWND, message: u32, w: usize) -> Option<isize> {
        ask(toolbar, message, w, self.room as isize)
    }

    fn button(&self, toolbar: HWND, index: usize) -> Option<(u32, bool, isize)> {
        self.answer(toolbar, TB_GETBUTTON, index)
            .filter(|&done| done != 0)?;
        Some(button(&self.read(self.room as isize)?))
    }

    fn rect(&self, toolbar: HWND, index: usize) -> Option<RECT> {
        self.answer(toolbar, TB_GETITEMRECT, index)
            .filter(|&done| done != 0)?;
        let bytes = self.read::<16>(self.room as isize)?;
        let side = |at| u32_at(&bytes, at) as i32;
        Some(RECT {
            left: side(0),
            top: side(4),
            right: side(8),
            bottom: side(12),
        })
    }

    fn text(&self, toolbar: HWND, command: u32) -> Option<String> {
        // Its length first: it has to fit.
        let units = ask(toolbar, TB_GETBUTTONTEXTW, command as usize, 0)?;
        let units = usize::try_from(units)
            .ok()
            .filter(|&units| units > 0 && units * 2 + 2 <= ROOM)?;
        self.answer(toolbar, TB_GETBUTTONTEXTW, command as usize)?;
        let mut bytes = vec![0; units * 2];
        self.read_into(self.room as isize, &mut bytes)?;
        let text: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .take_while(|&unit| unit != 0)
            .collect();
        Some(String::from_utf16_lossy(&text).trim().to_owned())
    }
}

impl Drop for Explorer {
    fn drop(&mut self) {
        // SAFETY: Both were made in `of`, and nothing uses them any more.
        unsafe {
            let _ = VirtualFreeEx(self.process, self.room, 0, MEM_RELEASE);
            let _ = CloseHandle(self.process);
        }
    }
}

/* ------------------------------------------- Icons whose handle is gone */

/// An icon that its app has destroyed since (Electron's do): only the flyout
/// itself still has its picture. Kept, because asking for it takes longest.
struct Kept {
    window: isize,
    id: u32,
    icon: isize,
    image: IconImage,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// The pictures of `missing`, by where they are in the list.
fn painted(
    flyout: HWND,
    toolbar: HWND,
    missing: &[(usize, Data, Option<RECT>)],
) -> Vec<(usize, IconImage)> {
    if missing.is_empty() {
        return Vec::new();
    }
    let mut kept = KEPT.lock().unwrap_or_else(|error| error.into_inner());
    let known = |kept: &[Kept], data: &Data| {
        kept.iter()
            .find(|one| (one.window, one.id, one.icon) == (data.window, data.id, data.icon))
            .map(|one| one.image.clone())
    };
    if missing
        .iter()
        .any(|(_, data, _)| known(&kept, data).is_none())
        && let Some(page) = paint(flyout, toolbar)
    {
        // SAFETY: Read-only questions about a live window.
        let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(toolbar)) };
        *kept = missing
            .iter()
            .filter_map(|(_, data, rect)| {
                Some(Kept {
                    window: data.window,
                    id: data.id,
                    icon: data.icon,
                    image: cut(&page, (*rect)?, side)?,
                })
            })
            .collect();
    }
    missing
        .iter()
        .filter_map(|(index, data, _)| Some((*index, known(&kept, data)?)))
        .collect()
}

/// The icon in the middle of a button, `side` pixels large. The toolbar is
/// black behind it, so what is lighter is the icon, as much as it is.
fn cut(page: &IconImage, rect: RECT, side: i32) -> Option<IconImage> {
    let left = (rect.left + rect.right - side) / 2;
    let top = (rect.top + rect.bottom - side) / 2;
    let fits = left >= 0
        && top >= 0
        && left + side <= page.width as i32
        && top + side <= page.height as i32;
    if !fits || side <= 0 {
        return None;
    }
    let mut bgra = Vec::with_capacity((side * side * 4) as usize);
    for y in top..top + side {
        for x in left..left + side {
            let at = ((y * page.width as i32 + x) * 4) as usize;
            let [b, g, r, a] = std::array::from_fn(|index| page.bgra[at + index]);
            bgra.extend([b, g, r, a.max(b).max(g).max(r)]);
        }
    }
    let seen = bgra.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 32);
    seen.then_some(IconImage {
        width: side as u32,
        height: side as u32,
        bgra,
    })
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(window: HWND, to: HDC, flags: u32) -> i32;
}

fn paint(flyout: HWND, toolbar: HWND) -> Option<IconImage> {
    // Only then does its toolbar paint itself.
    let _ready = Ready::new(flyout)?;
    let mut rect = RECT::default();
    // SAFETY: A bitmap of our own, read before it is deleted.
    unsafe {
        GetWindowRect(toolbar, &mut rect).ok()?;
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        if width <= 0 || height <= 0 {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let page = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .ok()
            .and_then(|bitmap| {
                let old = SelectObject(dc, bitmap.into());
                let drawn = PrintWindow(toolbar, dc, 0) != 0;
                let size = (width * height * 4) as usize;
                let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), size).to_vec();
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
                drawn.then_some(IconImage {
                    width: width as u32,
                    height: height as u32,
                    bgra,
                })
            });
        let _ = DeleteDC(dc);
        page
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn buttons_and_their_data_should_be_read_as_explorer_writes_them() {
        let mut bytes = [0u8; 32];
        bytes[4..8].copy_from_slice(&42u32.to_le_bytes());
        bytes[16..24].copy_from_slice(&0x1234_5678_9ABCu64.to_le_bytes());
        assert_eq!(button(&bytes), (42, true, 0x1234_5678_9ABC));
        bytes[8] = TBSTATE_HIDDEN | 4;
        assert!(!button(&bytes).1);

        let mut bytes = [0u8; 32];
        bytes[0..8].copy_from_slice(&0x10_0F2Eu64.to_le_bytes());
        for (at, value) in [(8, 3u32), (12, 0x8001), (16, 0), (20, 4)] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[24..32].copy_from_slice(&0xABCDu64.to_le_bytes());
        let read = data(&bytes);
        assert_eq!((read.window, read.id, read.message), (0x10_0F2E, 3, 0x8001));
        assert_eq!((read.hidden, read.version, read.icon), (false, 4, 0xABCD));
        bytes[16] = 1;
        assert!(data(&bytes).hidden);
    }

    #[test]
    fn clicks_should_be_told_the_way_an_app_asked_for() {
        let old = told(0, 9, Click::Right, (100, 200));
        assert_eq!(
            old,
            [(9, WM_RBUTTONDOWN as isize), (9, WM_RBUTTONUP as isize)]
        );
        let newer = told(3, 9, Click::Right, (100, 200));
        assert_eq!(newer.last(), Some(&(9, WM_CONTEXTMENU as isize)));
        assert_eq!(told(3, 9, Click::Left, (1, 1)).len(), 3);
        assert_eq!(told(0, 9, Click::Left, (1, 1)).len(), 2);

        // The point with the message, and the icon with the event. A display
        // to the left has points below zero.
        let newest = told(4, 9, Click::Left, (-100, 200));
        let point = (200usize << 16) | 0xFF9C;
        assert_eq!(newest[0], (point, (9 << 16 | WM_LBUTTONDOWN) as isize));
        assert_eq!(newest[2], (point, (9 << 16 | NIN_SELECT) as isize));
    }

    #[test]
    fn an_icon_should_be_cut_out_of_the_middle_of_its_button() {
        // A 6 by 4 page with one bright 2 by 2 icon in the second button.
        let mut page = IconImage {
            width: 6,
            height: 4,
            bgra: [0, 0, 0, 0].repeat(24),
        };
        for (x, y) in [(3, 1), (4, 1), (3, 2), (4, 2)] {
            let at = (y * 6 + x) * 4;
            page.bgra[at..at + 4].copy_from_slice(&[10, 60, 200, 0]);
        }
        let rect = RECT {
            left: 2,
            top: 0,
            right: 6,
            bottom: 4,
        };
        let icon = cut(&page, rect, 2).expect("an icon");
        assert_eq!((icon.width, icon.height), (2, 2));
        assert_eq!(icon.bgra, [10, 60, 200, 200].repeat(4));
        // An empty button, and one that is not on the page.
        let empty = RECT {
            right: 3,
            left: 0,
            ..rect
        };
        assert!(cut(&page, empty, 2).is_none());
        let off = RECT {
            left: 4,
            right: 12,
            ..rect
        };
        assert!(cut(&page, off, 4).is_none());
    }

    /// Windows has one flyout: these tests take turns with it, also when they
    /// run in programs of their own. Its thread's end gives the turn on.
    fn wait_for_turn() {
        use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        // SAFETY: A mutex of the tests', kept until this thread ends.
        unsafe {
            let turn = CreateMutexW(None, false, w!("MuelleFlyoutTests")).expect("a mutex");
            WaitForSingleObject(turn, 30_000);
        }
    }

    #[test]
    #[ignore = "makes Windows' hidden flyout see-through for a moment"]
    fn native_a_flyout_left_see_through_should_be_put_right() {
        wait_for_turn();
        let (flyout, _) = flyout().expect("a flyout");
        // SAFETY: Read-only questions about Explorer's window.
        let state = || unsafe {
            (
                IsWindowVisible(flyout).as_bool(),
                GetWindowLongPtrW(flyout, GWL_EXSTYLE),
            )
        };
        let before = state();
        assert!(!before.0, "somebody has it open");
        let ghost = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;
        assert_eq!(before.1 & ghost, 0);
        // SAFETY: The style is what the next one has to put back.
        unsafe { SetWindowLongPtrW(flyout, GWL_EXSTYLE, before.1 | ghost) };
        let ready = Ready::new(flyout);
        let during = state();
        drop(ready);
        let after = state();
        // SAFETY: Whatever happened, it is left as it was found.
        unsafe { SetWindowLongPtrW(flyout, GWL_EXSTYLE, before.1) };
        assert_eq!(during, (true, before.1 | ghost));
        assert_eq!(after, before);
    }

    #[test]
    #[ignore = "asks Windows where this PC's own icons are; clicks nothing"]
    fn native_icons_should_be_where_the_pointer_is_for_a_click() {
        wait_for_turn();
        let icons = read().expect("icons");
        let (flyout, _) = flyout().expect("a flyout");
        let state = || {
            let mut rect = RECT::default();
            // SAFETY: Read-only questions about Explorer's window.
            unsafe {
                GetWindowRect(flyout, &mut rect).expect("its place");
                let style = GetWindowLongPtrW(flyout, GWL_EXSTYLE);
                (IsWindowVisible(flyout).as_bool(), style, rect)
            }
        };
        let before = state();
        let shut = icons.iter().filter(|icon| ready::place(icon).is_some());
        assert_eq!(shut.count(), 0, "apps are told nothing while it is shut");
        let mut known = 0;
        for icon in &icons {
            let started = std::time::Instant::now();
            let one = Ready::under(icon, (700, 500)).expect("ready");
            let took = started.elapsed();
            let two = Ready::under(icon, (700, 500)).expect("ready twice");
            drop(one);
            if let Some(at) = ready::place(icon) {
                known += 1;
                let middle = ((at.left + at.right) / 2, (at.top + at.bottom) / 2);
                assert_eq!(middle, (700, 500), "after {took:?}");
            }
            assert!(state().0, "still needed");
            drop(two);
            assert_eq!(state(), before);
        }
        // Those that go by a GUID cannot be asked about like this.
        println!("{known} of {} are in place", icons.len());
        assert!(known > 0);
    }

    #[test]
    #[ignore = "reads the icons in this PC's own notification area; clicks nothing"]
    fn native_icons_should_all_be_read_quickly_and_change_nothing() {
        wait_for_turn();
        // SAFETY: Read-only questions about Explorer's window.
        let state = || unsafe {
            let (flyout, _) = flyout().expect("a flyout with a toolbar");
            let mut rect = RECT::default();
            GetWindowRect(flyout, &mut rect).expect("its place");
            (
                IsWindowVisible(flyout).as_bool(),
                GetWindowLongPtrW(flyout, GWL_EXSTYLE),
                rect,
                GetForegroundWindow(),
            )
        };
        let before = state();
        for name in ["first", "again"] {
            let started = std::time::Instant::now();
            let icons = read().expect("icons");
            let took = started.elapsed();
            println!("{name}: {} icons in {took:?}", icons.len());
            assert!(!icons.is_empty());
            for icon in &icons {
                let seen = icon.image.bgra.as_chunks::<4>().0;
                assert!(seen.iter().any(|pixel| pixel[3] > 0), "an empty picture");
            }
            if let Some(folder) = std::env::var_os("MUELLE_TRAY_ICONS") {
                for (index, icon) in icons.iter().enumerate() {
                    let mut all = icon.image.width.to_le_bytes().to_vec();
                    all.extend(icon.image.height.to_le_bytes());
                    all.extend(&icon.image.bgra);
                    let file = std::path::Path::new(&folder).join(format!("{index:02}.bgra"));
                    std::fs::write(file, all).expect("a file");
                }
            }
        }
        assert_eq!(before, state());
    }
}
