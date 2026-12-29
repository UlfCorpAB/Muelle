//! A menu while it is open: its windows, the pointer and the keys. The first
//! menu has the keyboard and the mouse; the ones that open from its rows are
//! only shown.
use super::{
    MenuItem, Placement,
    plan::{beside, place},
    sheet::{ROOM, Sheet},
    style::MenuStyle,
};
use crate::{appearance::Look, gfx::Gfx};
use anyhow::Result;
use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    UI::Composition::{Desktop::DesktopWindowTarget, Visual},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                MAPVK_VK_TO_CHAR, MapVirtualKeyW, ReleaseCapture, SetCapture, VK_DOWN, VK_END,
                VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Interface, w},
};

/// Space kept between a menu and the display's edges.
const MARGIN: f32 = 6.0;
/// How much of a submenu lies over the menu it opens from.
const LAP: f32 = 4.0;
/// The release of the click that opened the menu must not pick an item.
const ARM_DELAY: Duration = Duration::from_millis(300);
/// Checks that the menu still has the focus, in case Windows gave it away
/// without telling (it then could not see clicks elsewhere to close).
const FOCUS_TIMER: usize = 1;
/// The pointer has rested on a row long enough to open or close submenus.
const REST_TIMER: usize = 2;
const REST_MS: u32 = 180;
const NOTCH: f32 = 72.0;

/// Set by the window procedure when the menu loses the focus or the mouse.
static DISMISSED: AtomicBool = AtomicBool::new(false);

/// A menu on the screen.
struct Level<'a> {
    items: &'a [MenuItem],
    sheet: Sheet,
    window: Window,
    /// Where the menu is on the screen, without the room for its shadow.
    at: (i32, i32),
    /// The row that opened the next menu.
    opened: Option<usize>,
}

struct Window {
    hwnd: HWND,
    target: DesktopWindowTarget,
}

impl Window {
    fn new(gfx: &Gfx) -> Result<Self> {
        let hwnd = create_window()?;
        // SAFETY: The live window just created; it is destroyed if this fails.
        let target = unsafe {
            gfx.compositor
                .cast::<ICompositorDesktopInterop>()
                .and_then(|interop| interop.CreateDesktopWindowTarget(hwnd, true))
        };
        let target = target.inspect_err(|_| {
            // SAFETY: Our own window, which nothing uses.
            let _ = unsafe { DestroyWindow(hwnd) };
        })?;
        Ok(Self { hwnd, target })
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.target.SetRoot(None::<&Visual>);
        let _ = self.target.Close();
        // SAFETY: Our own window, destroyed once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Level<'_> {
    fn on(&self, (x, y): (i32, i32)) -> bool {
        let (x, y) = ((x - self.at.0) as f32, (y - self.at.1) as f32);
        x >= 0.0 && y >= 0.0 && x < self.sheet.width && y < self.sheet.height
    }

    fn row_at(&self, (_, y): (i32, i32)) -> Option<usize> {
        self.sheet.row_at((y - self.at.1) as f32)
    }
}

pub(super) struct Popup<'a> {
    gfx: &'a Gfx,
    look: Look,
    style: MenuStyle,
    scale: f32,
    screen: RECT,
    owner: HWND,
    /// Never empty; the last one is the one in use.
    levels: Vec<Level<'a>>,
    opened: Instant,
    armed: bool,
    previous: HWND,
}

enum Handled {
    No,
    Yes,
    Close(Option<u32>),
}

impl<'a> Popup<'a> {
    pub fn open(
        gfx: &'a Gfx,
        owner: HWND,
        items: &'a [MenuItem],
        anchor: POINT,
        look: Look,
        style: MenuStyle,
        placement: Placement,
    ) -> Result<Self> {
        let (screen, scale) = display_at(anchor);
        let mut popup = Self {
            gfx,
            look,
            style,
            scale,
            screen,
            owner,
            levels: Vec::with_capacity(1),
            opened: Instant::now(),
            armed: false,
            previous: HWND::default(),
        };
        let sheet = popup.sheet(items)?;
        let margin = popup.px(MARGIN);
        let size = (sheet.width as i32, sheet.height as i32);
        let at = place(placement, anchor, size, screen, margin);
        sheet.grow_from((anchor.x - at.0) as f32, (anchor.y - at.1) as f32)?;
        popup.push(items, sheet, at)?;
        let hwnd = popup.levels[0].window.hwnd;
        DISMISSED.store(false, Ordering::Relaxed);
        // SAFETY: Our own window; the previous foreground is restored on close.
        unsafe {
            popup.previous = GetForegroundWindow();
            // In front with the focus, so keys reach it and clicks elsewhere
            // close it, as the native menu does.
            let _ = SetForegroundWindow(hwnd);
            SetCapture(hwnd);
            SetTimer(Some(hwnd), FOCUS_TIMER, 250, None);
        }
        Ok(popup)
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn sheet(&self, items: &[MenuItem]) -> Result<Sheet> {
        let most = (self.screen.bottom - self.screen.top - 2 * self.px(MARGIN)) as f32;
        Sheet::new(self.gfx, items, self.style, self.look, self.scale, most)
    }

    /// Shows another menu over the others.
    fn push(&mut self, items: &'a [MenuItem], sheet: Sheet, at: (i32, i32)) -> Result<()> {
        let window = Window::new(self.gfx)?;
        window.target.SetRoot(&sheet.root)?;
        let (side, above, below) = (self.px(ROOM.0), self.px(ROOM.1), self.px(ROOM.2));
        let (width, height) = (sheet.width as i32, sheet.height as i32);
        // SAFETY: Our own window.
        unsafe {
            SetWindowPos(
                window.hwnd,
                Some(HWND_TOPMOST),
                at.0 - side,
                at.1 - above,
                width + 2 * side,
                height + above + below,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
        }
        self.levels.push(Level {
            items,
            sheet,
            window,
            at,
            opened: None,
        });
        Ok(())
    }

    #[cfg(test)]
    pub fn hwnd(&self) -> HWND {
        self.levels[0].window.hwnd
    }

    /// The modal loop: input for the menu is handled here; everything else
    /// is dispatched, so the dock keeps animating.
    pub fn run(mut self) -> Option<u32> {
        let mut chosen = None;
        let mut msg = MSG::default();
        loop {
            if DISMISSED.load(Ordering::Relaxed) {
                break;
            }
            // SAFETY: Standard message retrieval into a valid MSG.
            let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if got.0 <= 0 {
                if got.0 == 0 {
                    // Leave WM_QUIT for the dock's own loop.
                    // SAFETY: Re-posts the quit request on this thread.
                    unsafe { PostQuitMessage(msg.wParam.0 as i32) };
                }
                break;
            }
            let handled = self.handle(&msg).unwrap_or_else(|error| {
                muelle_shell::log::line(&format!("menú: {error:#}"));
                Handled::Close(None)
            });
            match handled {
                Handled::No => {
                    // SAFETY: Dispatching a message retrieved above.
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                Handled::Yes => {}
                Handled::Close(command) => {
                    chosen = command;
                    break;
                }
            }
        }
        self.close();
        chosen
    }

    fn handle(&mut self, msg: &MSG) -> Result<Handled> {
        let level = &self.levels[0];
        let hwnd = level.window.hwnd;
        if msg.hwnd != hwnd {
            return Ok(Handled::No);
        }
        let x = i32::from(msg.lParam.0 as u32 as i16);
        let y = i32::from((msg.lParam.0 as u32 >> 16) as i16);
        // The mouse comes to the first window, wherever it is.
        let point = (
            x + level.at.0 - self.px(ROOM.0),
            y + level.at.1 - self.px(ROOM.1),
        );
        Ok(match msg.message {
            WM_TIMER if msg.wParam.0 == FOCUS_TIMER => {
                // SAFETY: Read-only query.
                let front = unsafe { GetForegroundWindow() };
                if front != hwnd && self.opened.elapsed() > ARM_DELAY {
                    return Ok(Handled::Close(None));
                }
                Handled::Yes
            }
            WM_TIMER if msg.wParam.0 == REST_TIMER => {
                self.stop_resting();
                self.follow_hot()?;
                Handled::Yes
            }
            WM_MOUSEMOVE => {
                self.point_at(point)?;
                if self.opened.elapsed() > ARM_DELAY {
                    self.armed = true;
                }
                Handled::Yes
            }
            WM_MOUSEWHEEL => {
                // Its point is on the screen already.
                let notches = f32::from((msg.wParam.0 as u32 >> 16) as i16) / WHEEL_DELTA as f32;
                let by = -notches * NOTCH * self.scale;
                if let Some(at) = self.level_at((x, y)) {
                    self.close_after(at);
                    self.levels[at].sheet.scroll(by)?;
                    self.point_at((x, y))?;
                }
                Handled::Yes
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
                if self.level_at(point).is_none() {
                    return Ok(Handled::Close(None));
                }
                self.armed = true;
                Handled::Yes
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if !self.armed && self.opened.elapsed() < ARM_DELAY {
                    return Ok(Handled::Yes);
                }
                let hit = self
                    .level_at(point)
                    .and_then(|at| Some((at, self.levels[at].row_at(point)?)));
                match hit {
                    Some((at, row)) => self.choose(at, row)?,
                    None => Handled::Yes,
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => self.key(msg.wParam.0 as u16)?,
            // Letters are handled from WM_KEYDOWN; drop the characters.
            WM_CHAR => Handled::Yes,
            _ => Handled::No,
        })
    }

    /// The menu under a point, the last one opened first.
    fn level_at(&self, point: (i32, i32)) -> Option<usize> {
        self.levels.iter().rposition(|level| level.on(point))
    }

    fn point_at(&mut self, point: (i32, i32)) -> Result<()> {
        let Some(at) = self.level_at(point) else {
            // Off every menu: only the rows that opened one stay lit.
            for level in &mut self.levels {
                let opened = level.opened;
                level.sheet.set_hot(opened)?;
            }
            self.stop_resting();
            return Ok(());
        };
        for level in &mut self.levels[..at] {
            let opened = level.opened;
            level.sheet.set_hot(opened)?;
        }
        let level = &mut self.levels[at];
        let row = level.row_at(point);
        if row.is_none() && level.sheet.hot() == level.opened {
            return Ok(());
        }
        if row == level.sheet.hot() {
            return Ok(());
        }
        level.sheet.set_hot(row)?;
        let opens = row.is_some_and(|row| level.sheet.rows[row].more);
        if opens || at + 1 < self.levels.len() {
            // SAFETY: A timer on our own window.
            unsafe { SetTimer(Some(self.levels[0].window.hwnd), REST_TIMER, REST_MS, None) };
        } else {
            self.stop_resting();
        }
        Ok(())
    }

    fn stop_resting(&self) {
        // SAFETY: As above; it may not be running.
        let _ = unsafe { KillTimer(Some(self.levels[0].window.hwnd), REST_TIMER) };
    }

    /// Opens the menu of the row the pointer rests on, and closes those of
    /// other rows.
    fn follow_hot(&mut self) -> Result<()> {
        // The first menu whose lit row is not the one that opened the next.
        let at = self
            .levels
            .iter()
            .position(|level| level.opened.is_none() || level.sheet.hot() != level.opened);
        let Some(at) = at else {
            return Ok(());
        };
        let level = &self.levels[at];
        match level.sheet.hot() {
            Some(row) if level.sheet.rows[row].more => self.open_from(at, row),
            _ => {
                self.close_after(at);
                Ok(())
            }
        }
    }

    /// Only `at` and the menus before it stay.
    fn close_after(&mut self, at: usize) {
        self.levels.truncate(at + 1);
        self.levels[at].opened = None;
    }

    /// Opens the menu of a row, in place of any other after it.
    fn open_from(&mut self, at: usize, row: usize) -> Result<()> {
        if self.levels[at].opened == Some(row) {
            return Ok(());
        }
        self.close_after(at);
        let level = &self.levels[at];
        let items = level.items;
        let MenuItem::Submenu { items, .. } = &items[row] else {
            return Ok(());
        };
        let sheet = self.sheet(items)?;
        let parent = RECT {
            left: level.at.0,
            top: level.at.1,
            right: level.at.0 + level.sheet.width as i32,
            bottom: level.at.1 + level.sheet.height as i32,
        };
        // Its first row beside the one it opens from.
        let first = sheet.rows.first().map_or(0.0, |row| row.top);
        let top = level.at.1 + (level.sheet.shown_at(row) - first) as i32;
        let size = (sheet.width as i32, sheet.height as i32);
        let to = beside(
            parent,
            top,
            size,
            self.px(LAP),
            self.screen,
            self.px(MARGIN),
        );
        let from = if to.0 < parent.left { size.0 } else { 0 };
        sheet.grow_from(from as f32, first)?;
        self.push(items, sheet, to)?;
        self.levels[at].opened = Some(row);
        Ok(())
    }

    /// A row was clicked, or taken with a key.
    fn choose(&mut self, at: usize, row: usize) -> Result<Handled> {
        let chosen = &self.levels[at].sheet.rows[row];
        if chosen.more {
            self.stop_resting();
            self.open_from(at, row)?;
            return Ok(Handled::Yes);
        }
        Ok(Handled::Close(chosen.command))
    }

    fn key(&mut self, key: u16) -> Result<Handled> {
        self.stop_resting();
        let last = self.levels.len() - 1;
        let hot = self.levels[last].sheet.hot();
        match key {
            k if k == VK_ESCAPE.0 || k == VK_LEFT.0 => {
                if last > 0 {
                    self.close_after(last - 1);
                } else if k == VK_ESCAPE.0 {
                    return Ok(Handled::Close(None));
                }
            }
            k if k == VK_RETURN.0 || k == VK_SPACE.0 || k == VK_RIGHT.0 => {
                let Some(row) = hot else {
                    return Ok(Handled::Yes);
                };
                let opens = self.levels[last].sheet.rows[row].more;
                if k == VK_RIGHT.0 && !opens {
                    return Ok(Handled::Yes);
                }
                let handled = self.choose(last, row)?;
                if opens {
                    self.step(None, 1)?;
                }
                return Ok(handled);
            }
            k if k == VK_DOWN.0 => self.step(hot, 1)?,
            k if k == VK_UP.0 => self.step(hot, -1)?,
            k if k == VK_HOME.0 => self.step(None, 1)?,
            k if k == VK_END.0 => self.step(None, -1)?,
            _ => return self.letter(key),
        }
        Ok(Handled::Yes)
    }

    /// As the native menu: a letter picks the item it underlines.
    fn letter(&mut self, key: u16) -> Result<Handled> {
        // SAFETY: Pure key translation.
        let typed = unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_CHAR) };
        let Some(typed) =
            char::from_u32(typed & 0xFFFF).map(|c| c.to_lowercase().next().unwrap_or(c))
        else {
            return Ok(Handled::Yes);
        };
        let last = self.levels.len() - 1;
        let sheet = &mut self.levels[last].sheet;
        let matches: Vec<usize> = sheet
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.enabled && row.mnemonic == Some(typed))
            .map(|(index, _)| index)
            .collect();
        match matches.as_slice() {
            [only] => self.choose(last, *only),
            [] => Ok(Handled::Yes),
            many => {
                let next = many
                    .iter()
                    .copied()
                    .find(|&index| sheet.hot().is_none_or(|hot| index > hot))
                    .unwrap_or(many[0]);
                sheet.set_hot(Some(next))?;
                sheet.show_hot()?;
                Ok(Handled::Yes)
            }
        }
    }

    /// Moves the highlight from a row to the next that can be chosen, from
    /// the last one around to the first.
    fn step(&mut self, from: Option<usize>, by: isize) -> Result<()> {
        let last = self.levels.len() - 1;
        let sheet = &mut self.levels[last].sheet;
        let count = sheet.rows.len() as isize;
        let mut index = from.map_or(if by > 0 { -1 } else { count }, |hot| hot as isize);
        for _ in 0..count {
            index = (index + by).rem_euclid(count);
            if sheet.rows[index as usize].enabled {
                sheet.set_hot(Some(index as usize))?;
                return sheet.show_hot();
            }
        }
        Ok(())
    }

    fn close(self) {
        let hwnd = self.levels[0].window.hwnd;
        // SAFETY: Our own window; the owner gets a message so its loop
        // notices the menu is gone, as with the native menu.
        unsafe {
            let foreground = GetForegroundWindow();
            let restore = foreground == hwnd || foreground == self.owner;
            let _ = KillTimer(Some(hwnd), FOCUS_TIMER);
            let _ = KillTimer(Some(hwnd), REST_TIMER);
            let _ = ReleaseCapture();
            drop(self.levels);
            let _ = PostMessageW(Some(self.owner), WM_NULL, WPARAM(0), LPARAM(0));
            if restore {
                // Restore after a selection as well, but never override a
                // different app the user activated while dismissing the menu.
                let _ = SetForegroundWindow(self.previous);
            }
        }
    }
}

/// The display at a point, and its scale.
fn display_at(point: POINT) -> (RECT, f32) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: The outputs are valid, and the structure has its size set.
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    (info.rcMonitor, dpi.max(96) as f32 / 96.0)
}

fn create_window() -> Result<HWND> {
    static CLASS: OnceLock<()> = OnceLock::new();
    // SAFETY: The class is registered once with a procedure that lives for
    // the whole process; the window is configured before it is shown.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("MuelleMenu");
        CLASS.get_or_init(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(menu_proc),
                hInstance: instance.into(),
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            });
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            w!("Muelle"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        muelle_shell::system::enable_backdrop(hwnd.0 as isize);
        Ok(hwnd)
    }
}

unsafe extern "system" fn menu_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE if (w.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            DISMISSED.store(true, Ordering::Relaxed);
        }
        WM_CAPTURECHANGED if l.0 != hwnd.0 as isize => {
            DISMISSED.store(true, Ordering::Relaxed);
        }
        WM_CANCELMODE | WM_SETTINGCHANGE | WM_THEMECHANGED => {
            DISMISSED.store(true, Ordering::Relaxed)
        }
        WM_SETCURSOR => {
            // SAFETY: The stock arrow cursor is owned by Windows.
            if let Ok(arrow) = unsafe { LoadCursorW(None, IDC_ARROW) } {
                unsafe { SetCursor(Some(arrow)) };
            }
            return LRESULT(1);
        }
        _ => {}
    }
    // SAFETY: Default handling for our own window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

#[cfg(test)]
#[path = "popup_tests.rs"]
mod tests;
