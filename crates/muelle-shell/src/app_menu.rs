//! The right-click menu of a tray icon's app, read before it can be seen, so
//! that it can be shown in Muelle's own style. A choice is made in the app's
//! own menu, opened once more and never shown: the app does what it would
//! have done.
//!
//! For the menus Windows draws (`#32768`), and for those a program draws
//! itself but describes to screen readers (`drawn`). The others are left to
//! the app. Both calls wait for it, so they belong on a thread of their own.
mod drawn;

use crate::{
    tray_icons::{Click, Ready, TrayIcon},
    unfading::Unfading,
};
use drawn::{Com, Drawn};
use std::{
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow},
        UI::{
            Accessibility::{AccessibleObjectFromWindow, IAccessible},
            Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_RIGHT},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, Interface, PWSTR, w},
};

/// Asks a menu's window for its menu, and lights one of its rows.
const MN_GETHMENU: u32 = 0x01E1;
const MN_SELECTITEM: u32 = 0x01E5;
/// How long an app may take to open its menu. Past that it opens as it
/// always has.
const OPENS_WITHIN: Duration = Duration::from_millis(1500);
const CLOSES_WITHIN: Duration = Duration::from_millis(400);
const ANSWERS_WITHIN_MS: u32 = 300;
/// Between two looks for the menu: well within a frame, so that it is gone
/// before it is drawn.
const LOOK: Duration = Duration::from_micros(400);
/// Most apps open theirs within this, and until then there is no pause at
/// all: that finds it between being made and being shown.
const AT_ONCE: Duration = Duration::from_millis(50);
/// Between two looks for a menu the app draws itself, which take longer.
const LOOK_AROUND: Duration = Duration::from_millis(4);
/// How long after one window of the app's another may still come.
const FOLLOWS_WITHIN: Duration = Duration::from_millis(250);
/// How near the pointer a menu opens that an app draws itself, in pixels.
const NEAR: i32 = 24;
const DEEPEST: usize = 5;
const MOST_ROWS: i32 = 150;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Choice {
        /// With `&` before the letter that picks it, and a tab before the
        /// keys that do the same.
        text: String,
        ticked: bool,
        enabled: bool,
    },
    More {
        text: String,
        enabled: bool,
        rows: Vec<Row>,
    },
    Divider,
}

impl Row {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Choice { text, .. } | Self::More { text, .. } => Some(text),
            Self::Divider => None,
        }
    }
}

/// What came of a right click.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// Its menu, closed again without anyone seeing it.
    Menu(Vec<Row>),
    /// It shows a menu of its own, or one that cannot be read, in this
    /// window; and why, for the log.
    Own(isize, String),
    Nothing,
}

/// Right-clicks `icon` with the pointer at `at`.
pub fn ask(icon: &TrayIcon, at: (i32, i32)) -> windows::core::Result<Answer> {
    let mut opening = Opening::start(icon, at)?;
    let mut other = None;
    while let Some(caught) = opening.next() {
        match caught {
            Caught::Menu(menu) => {
                if let Some(rows) = menu.rows(icon) {
                    menu.close();
                    return Ok(Answer::Menu(rows));
                }
                menu.reveal();
                return Ok(own(menu.window, "some rows have no name"));
            }
            Caught::Barred(window) => {
                return Ok(own(window, "its program runs as administrator"));
            }
            Caught::Other(window) => other = Some(window),
            Caught::Drawn(menu) => match menu.read() {
                Some(rows) if menu.close() => return Ok(Answer::Menu(rows)),
                _ => opening.aside.push(menu),
            },
        }
    }
    let unread = opening.aside.iter().rev().find(|menu| menu.is_open());
    Ok(match (unread, other) {
        (Some(menu), _) => own(menu.window, "it cannot be read, or does not close"),
        (None, Some(window)) => own(window, "of another program, or no menu"),
        (None, None) => Answer::Nothing,
    })
}

fn own(window: HWND, why: &str) -> Answer {
    let what = format!("{} ({why})", class_of(window));
    Answer::Own(window.0 as isize, what)
}

/// Whether a window of an app's can still be seen.
#[must_use]
pub fn is_seen(window: isize) -> bool {
    let window = HWND(window as *mut _);
    let mut rect = RECT::default();
    // SAFETY: Read-only questions; a window that is gone fails them.
    unsafe {
        IsWindowVisible(window).as_bool()
            && !IsIconic(window).as_bool()
            && GetWindowRect(window, &mut rect).is_ok()
            && rect.right > rect.left
            && rect.bottom > rect.top
            && !crate::tracker::is_cloaked(window)
    }
}

/// Opens the menu again, unseen, and chooses the row at `path` (its place in
/// the menu, and in each submenu) if it is still called `texts`. `false` if
/// there is no such row any more.
pub fn choose(
    icon: &TrayIcon,
    at: (i32, i32),
    path: &[usize],
    texts: &[String],
) -> windows::core::Result<bool> {
    let mut opening = Opening::start(icon, at)?;
    let first = loop {
        match opening.next() {
            Some(Caught::Menu(first)) => break first,
            Some(Caught::Drawn(menu)) => {
                let ([wanted], [text]) = (path, texts) else {
                    menu.close();
                    return Ok(false);
                };
                match menu.choose(*wanted, text) {
                    Some(chosen) => return Ok(chosen),
                    None => opening.aside.push(menu),
                }
            }
            Some(Caught::Other(_)) => {}
            Some(Caught::Barred(_)) | None => return Ok(false),
        }
    };
    let mut shown = vec![first];
    for (depth, (&wanted, text)) in path.iter().zip(texts).enumerate() {
        let menu = &shown[depth];
        let Some(row) = menu.find(icon.window(), wanted, text) else {
            shown[0].close();
            return Ok(false);
        };
        menu.light(row);
        if depth + 1 == path.len() {
            menu.key(VK_RETURN.0);
            shown.iter().for_each(Unseen::leave);
            return Ok(true);
        }
        // SAFETY: A read-only question about a menu that is open.
        let submenu = unsafe { GetSubMenu(menu.menu, row as i32) };
        menu.key(VK_RIGHT.0);
        let known: Vec<HWND> = shown.iter().map(|menu| menu.window).collect();
        let started = Instant::now();
        let next = loop {
            let next = menus_of(icon)
                .filter(|window| !known.contains(window))
                .find_map(Unseen::catch);
            if next.is_some() || started.elapsed() > CLOSES_WITHIN {
                break next;
            }
            rest(started);
        };
        match next {
            Some(next) if next.menu == submenu => shown.push(next),
            _ => {
                shown[0].close();
                return Ok(false);
            }
        }
    }
    Ok(false)
}

fn place(rows: &[Row], wanted: usize, text: &str) -> Option<usize> {
    let is_it = |row: &Row| row.text() == Some(text);
    if rows.get(wanted).is_some_and(is_it) {
        return Some(wanted);
    }
    let mut same = rows.iter().enumerate().filter(|(_, row)| is_it(row));
    match (same.next(), same.next()) {
        (Some((at, _)), None) => Some(at),
        _ => None,
    }
}

enum Caught {
    Menu(Unseen),
    /// Windows draws it, but does not let us touch it.
    Barred(HWND),
    /// The app draws it itself.
    Drawn(Drawn),
    /// Something else that came up.
    Other(HWND),
}

/// An app that has been right-clicked, and all it takes to touch its menu.
struct Opening<'a> {
    icon: &'a TrayIcon,
    at: (i32, i32),
    /// What was there before, or has been looked at.
    known: Vec<HWND>,
    /// What turned out to be no menu, out of sight until it is clear that
    /// none follows: Qt shows a picture of its menu first, and fades it in.
    aside: Vec<Drawn>,
    started: Instant,
    until: Instant,
    _unfading: Unfading,
    _ready: Option<Ready>,
    _com: Com,
}

impl<'a> Opening<'a> {
    fn start(icon: &'a TrayIcon, at: (i32, i32)) -> windows::core::Result<Self> {
        let _unfading = Unfading::hold();
        let _ready = Ready::under(icon, at);
        let _com = Com::start();
        let known = windows_near(at, icon.process());
        icon.click(Click::Right, at)?;
        let started = Instant::now();
        Ok(Self {
            icon,
            at,
            known,
            aside: Vec::new(),
            started,
            until: started + OPENS_WITHIN,
            _unfading,
            _ready,
            _com,
        })
    }

    /// The next thing it opens, taken out of sight if it could be a menu.
    fn next(&mut self) -> Option<Caught> {
        let mut looked = self.started;
        while Instant::now() < self.until {
            for window in menus_of(self.icon) {
                if let Some(menu) = Unseen::catch(window) {
                    return Some(Caught::Menu(menu));
                }
                if refuses(window) {
                    return Some(Caught::Barred(window));
                }
            }
            if looked.elapsed() > LOOK_AROUND {
                looked = Instant::now();
                if let Some(caught) = self.look_around() {
                    self.until = Instant::now() + FOLLOWS_WITHIN;
                    return Some(caught);
                }
            }
            rest(self.started);
        }
        // One that comes after all is the user's, and has to be seen.
        menus_of(self.icon).for_each(uncover);
        None
    }

    fn look_around(&mut self) -> Option<Caught> {
        let near = windows_near(self.at, self.icon.process());
        let mut new = near.into_iter().filter(|one| !self.known.contains(one));
        let first = new.next()?;
        let its = |window: &HWND| process_of(*window) == self.icon.process();
        let its_own = std::iter::once(first).chain(new).find(its);
        let window = its_own.unwrap_or(first);
        self.known.push(window);
        let drawn = its_own.and_then(Drawn::catch).map(Caught::Drawn);
        Some(drawn.unwrap_or(Caught::Other(window)))
    }
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        for window in self.aside.drain(..).filter(Drawn::is_open) {
            window.reveal();
        }
    }
}

/// Before the next look, `since` the menu was asked for.
fn rest(since: Instant) {
    if since.elapsed() < AT_ONCE {
        std::thread::yield_now();
    } else {
        sleep(LOOK);
    }
}

/// An open menu that we may not touch: its program runs as administrator.
fn refuses(window: HWND) -> bool {
    // SAFETY: Read-only questions, and the style `catch` sets.
    unsafe {
        let layered = WS_EX_LAYERED.0 as isize;
        let plain = || {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            (IsWindowVisible(window).as_bool() && style & layered == 0).then_some(style)
        };
        plain().is_some_and(|style| {
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | layered);
            plain().is_some()
        })
    }
}

/// Windows can use a menu's window again, for any program: it must not stay
/// see-through.
fn uncover(window: HWND) {
    // SAFETY: The style of a menu; nothing happens to a window that is gone.
    unsafe {
        if IsWindow(Some(window)).as_bool() {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            let plain = style & !(WS_EX_LAYERED.0 as isize);
            SetWindowLongPtrW(window, GWL_EXSTYLE, plain);
        }
    }
}

fn process_of(window: HWND) -> Option<u32> {
    let mut process = 0;
    // SAFETY: A valid output; Windows checks the window.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    (process != 0).then_some(process)
}

/// The windows of Windows' own menus that belong to the icon's program.
fn menus_of(icon: &TrayIcon) -> impl Iterator<Item = HWND> {
    let process = icon.process();
    let mut last = None;
    std::iter::from_fn(move || {
        loop {
            // SAFETY: Read-only lookups; a window that is gone ends them.
            let window = unsafe { FindWindowExW(None, last, w!("#32768"), None) }.ok()?;
            last = Some(window);
            if process.is_some() && process == process_of(window) {
                return Some(window);
            }
        }
    })
}

/// The windows that can be seen right by a point, and those of `program`
/// wherever they are, but for Windows' menus and our own windows.
fn windows_near((x, y): (i32, i32), program: Option<u32>) -> Vec<HWND> {
    struct Search {
        at: POINT,
        program: Option<u32>,
        found: Vec<HWND>,
    }
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the one below, for as long as this runs.
        unsafe {
            let search = &mut *(search.0 as *mut Search);
            let mut rect = RECT::default();
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            let near = |at: i32, from: i32, to: i32| at >= from - NEAR && at <= to + NEAR;
            if process != std::process::id()
                && IsWindowVisible(window).as_bool()
                && GetWindowRect(window, &mut rect).is_ok()
                && rect.right - rect.left > NEAR
                && rect.bottom - rect.top > NEAR
                && (search.program == Some(process)
                    || near(search.at.x, rect.left, rect.right)
                        && near(search.at.y, rect.top, rect.bottom))
                && !crate::tracker::is_cloaked(window)
                && !is_menu(window)
            {
                search.found.push(window);
            }
        }
        true.into()
    }
    let mut search = Search {
        at: POINT { x, y },
        program,
        found: Vec::new(),
    };
    // SAFETY: The search outlives the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM((&raw mut search) as isize)) };
    search.found
}

fn class_of(window: HWND) -> String {
    let mut name = [0; 64];
    // SAFETY: A buffer as long as it says.
    let length = unsafe { GetClassNameW(window, &mut name) } as usize;
    String::from_utf16_lossy(&name[..length])
}

fn is_menu(window: HWND) -> bool {
    class_of(window) == "#32768"
}

/// An open menu that has been taken out of sight.
struct Unseen {
    window: HWND,
    menu: HMENU,
    at: RECT,
}

impl Unseen {
    /// See-through at once, then off every display. `None` if it cannot be
    /// done (a program running as administrator), or is not open yet.
    fn catch(window: HWND) -> Option<Self> {
        // SAFETY: Styles and place of another program's menu; Windows checks
        // the window and the rights to it.
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
            SetLayeredWindowAttributes(window, Default::default(), 0, LWA_ALPHA).ok()?;
            let menu = HMENU(tell(window, MN_GETHMENU, 0)? as *mut _);
            if menu.is_invalid() {
                return None;
            }
            let mut at = RECT::default();
            GetWindowRect(window, &mut at).ok()?;
            let caught = Self { window, menu, at };
            if IsWindowVisible(window).as_bool() {
                caught.put(-32_000, -32_000);
            }
            Some(caught)
        }
    }

    /// Its rows, if every one has a name.
    fn rows(&self, icon: &TrayIcon) -> Option<Vec<Row>> {
        read(self.menu, icon.window(), 0, Some(self.window)).filter(|rows| !rows.is_empty())
    }

    /// Where the row is now: menus can change between two openings.
    fn find(&self, owner: HWND, wanted: usize, text: &str) -> Option<usize> {
        let rows = read(self.menu, owner, DEEPEST - 1, Some(self.window))?;
        place(&rows, wanted, text)
    }

    fn put(&self, x: i32, y: i32) {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: As in `catch`.
        let _ = unsafe { SetWindowPos(self.window, None, x, y, 0, 0, flags) };
    }

    fn light(&self, row: usize) {
        let _ = tell(self.window, MN_SELECTITEM, row);
    }

    fn key(&self, key: u16) {
        // SAFETY: The menu's own loop takes it, as from the keyboard.
        let _ =
            unsafe { PostMessageW(Some(self.window), WM_KEYDOWN, WPARAM(key.into()), LPARAM(0)) };
    }

    fn is_open(&self) -> bool {
        // SAFETY: Read-only.
        let (there, shows) = unsafe {
            (
                IsWindow(Some(self.window)).as_bool(),
                IsWindowVisible(self.window).as_bool(),
            )
        };
        let menu = self.menu.0 as isize;
        there && (shows || tell(self.window, MN_GETHMENU, 0) == Some(menu))
    }

    fn close(&self) {
        self.key(VK_ESCAPE.0);
        self.leave();
    }

    /// Waits until it has closed, and leaves its window as it was.
    fn leave(&self) {
        let started = Instant::now();
        let mut asked = false;
        while self.is_open() && started.elapsed() < CLOSES_WITHIN {
            if !asked && started.elapsed() > CLOSES_WITHIN / 2 {
                asked = true;
                self.cancel();
            }
            sleep(LOOK);
        }
        uncover(self.window);
    }

    /// Asks the window that opened it to end it.
    fn cancel(&self) {
        let mut state = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: A valid output, and a message without pointers.
        unsafe {
            let thread = GetWindowThreadProcessId(self.window, None);
            if GetGUIThreadInfo(thread, &mut state).is_ok() && !state.hwndMenuOwner.is_invalid() {
                let owner = Some(state.hwndMenuOwner);
                let _ = PostMessageW(owner, WM_CANCELMODE, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Back where the app opened it, for the user.
    fn reveal(&self) {
        self.put(self.at.left, self.at.top);
        uncover(self.window);
        let all = RDW_INVALIDATE | RDW_ERASE | RDW_FRAME;
        // SAFETY: Asks it to draw itself once more.
        let _ = unsafe { RedrawWindow(Some(self.window), None, None, all) };
    }
}

/// Asks a menu's window something, unless its app hangs.
fn tell(window: HWND, message: u32, w: usize) -> Option<isize> {
    let mut answer = 0;
    // SAFETY: Messages without pointers.
    let answered = unsafe {
        SendMessageTimeoutW(
            window,
            message,
            WPARAM(w),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            ANSWERS_WITHIN_MS,
            Some(&mut answer),
        )
    };
    (answered.0 != 0).then_some(answer as isize)
}

/// The rows of an open menu, or `None` if some of them have no name: the app
/// draws them itself, or they are pictures. `window` shows this one.
fn read(menu: HMENU, owner: HWND, depth: usize, window: Option<HWND>) -> Option<Vec<Row>> {
    // SAFETY: Read-only questions; Windows checks the menu.
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if !(0..=MOST_ROWS).contains(&count) {
        return None;
    }
    (0..count as u32)
        .map(|index| row(menu, index, owner, depth, window))
        .collect()
}

/// What a row is called, also if the app draws it.
fn name(menu: HMENU, index: u32) -> Option<String> {
    let mut text = [0u16; 512];
    let mut info = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING,
        dwTypeData: PWSTR(text.as_mut_ptr()),
        cch: text.len() as u32,
        ..Default::default()
    };
    // SAFETY: A buffer as long as it says.
    unsafe { GetMenuItemInfoW(menu, index, true, &mut info) }.ok()?;
    let text = String::from_utf16_lossy(text.get(..info.cch as usize)?);
    (!text.trim().is_empty()).then_some(text)
}

/// What a screen reader would call a row of a menu that is open: apps that
/// draw their rows can say so there (`MSAAMENUINFO`).
fn told_name(window: HWND, index: u32) -> Option<String> {
    let mut menu = std::ptr::null_mut();
    // SAFETY: A valid output, which owns what it is given.
    let menu = unsafe {
        let client = OBJID_CLIENT.0 as u32;
        AccessibleObjectFromWindow(window, client, &IAccessible::IID, &mut menu).ok()?;
        IAccessible::from_raw(menu)
    };
    // SAFETY: A question to a live object; its children count from one.
    let text = unsafe { menu.get_accName(&(index as i32 + 1).into()) }.ok()?;
    let text = text.to_string();
    (!text.trim().is_empty()).then(|| text.replace('&', "&&"))
}

fn row(menu: HMENU, index: u32, owner: HWND, depth: usize, window: Option<HWND>) -> Option<Row> {
    // SAFETY: As above.
    unsafe {
        let state = GetMenuState(menu, index, MF_BYPOSITION);
        if state == u32::MAX {
            return None;
        }
        // The high byte counts the rows of a submenu.
        let submenu = GetSubMenu(menu, index as i32);
        let has = |flag: MENU_ITEM_FLAGS| state & flag.0 & 0xFF != 0;
        if submenu.is_invalid() && state & MF_SEPARATOR.0 != 0 {
            return Some(Row::Divider);
        }
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE,
            ..Default::default()
        };
        GetMenuItemInfoW(menu, index, true, &mut info).ok()?;
        if info.fType.contains(MFT_SEPARATOR) {
            return Some(Row::Divider);
        }
        let told = || window.and_then(|window| told_name(window, index));
        let text = name(menu, index).or_else(told)?;
        let enabled = !has(MF_GRAYED) && !has(MF_DISABLED);
        if submenu.is_invalid() {
            return Some(Row::Choice {
                text,
                ticked: has(MF_CHECKED),
                enabled,
            });
        }
        if depth + 1 >= DEEPEST {
            return Some(Row::More {
                text,
                enabled: false,
                rows: Vec::new(),
            });
        }
        if GetMenuItemCount(Some(submenu)) == 0 {
            // Filled only when it is about to open.
            let _ = tell(owner, WM_INITMENUPOPUP, submenu.0 as usize);
        }
        let rows = read(submenu, owner, depth + 1, None)?;
        Some(Row::More {
            text,
            enabled: enabled && !rows.is_empty(),
            rows,
        })
    }
}

#[cfg(test)]
#[path = "app_menu/tests.rs"]
mod tests;
