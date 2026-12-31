//! Right-click menus. There are two looks, each with a name: the "Mac menu"
//! and the "Phone menu" (`MenuStyle`). Both are glass that follows the owner's
//! theme, with mouse and full keyboard control (arrows, Home/End, Enter, Esc
//! and the underlined letters of the native menu) and submenus.
//!
//! While a screen reader runs, or with high contrast on, the native Windows
//! menu is used instead: it is what assistive technology knows how to read
//! and recolor. A menu exists only while open.

#[path = "menu/plan.rs"]
mod plan;
#[path = "menu/popup.rs"]
mod popup;
#[path = "menu/sheet.rs"]
mod sheet;
#[path = "menu/style.rs"]
mod style;

pub use crate::gfx::menu::Sign;
pub use style::MenuStyle;

use std::{cell::Cell, sync::OnceLock};

use muelle_shell::icons::IconImage;
use popup::Popup;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
        },
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW},
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, PCSTR, PCWSTR, w},
};

use crate::{appearance::Look, gfx::Gfx};

pub enum MenuItem {
    Action {
        command: u32,
        /// `&` comes before the letter that picks it, and a tab before the
        /// keys that do the same.
        label: String,
        checked: bool,
        enabled: bool,
        /// Shown in the drawn menu only.
        icon: Option<Picture>,
    },
    /// Opens another menu beside it.
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<MenuItem>,
    },
    /// The title of a section, such as a jump list's "Recent". Not selectable.
    Header(String),
    Separator,
}

pub enum Picture {
    /// As jump list entries have.
    Image(IconImage),
    Sign(Sign),
}

impl MenuItem {
    pub fn action(command: u32, label: impl Into<String>) -> Self {
        Self::Action {
            command,
            label: label.into(),
            checked: false,
            enabled: true,
            icon: None,
        }
    }

    /// One with a symbol, in the drawn menus.
    pub fn signed(command: u32, label: impl Into<String>, sign: Sign) -> Self {
        Self::Action {
            command,
            label: label.into(),
            checked: false,
            enabled: true,
            icon: Some(Picture::Sign(sign)),
        }
    }
}

/// Where a menu opens from its anchor point: above it, centred (an icon on
/// a bottom dock), below it, or beside it, centred vertically (an icon on a
/// side dock: to its right on a left dock, to its left on a right one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Above,
    Below,
    Right,
    Left,
    /// With its corner at the pointer.
    Pointer,
}

impl Placement {
    /// The same placement for `TrackPopupMenuEx`.
    #[must_use]
    pub fn native_flags(self) -> TRACK_POPUP_MENU_FLAGS {
        match self {
            Self::Above => TPM_CENTERALIGN | TPM_BOTTOMALIGN,
            Self::Below => TPM_CENTERALIGN | TPM_TOPALIGN,
            Self::Right => TPM_LEFTALIGN | TPM_VCENTERALIGN,
            Self::Left => TPM_RIGHTALIGN | TPM_VCENTERALIGN,
            Self::Pointer => TPM_LEFTALIGN | TPM_TOPALIGN,
        }
    }
}

/// Shows the menu on the `placement` side of `anchor` and returns the
/// selected command (`None` if dismissed).
///
/// Runs a modal loop that continues dispatching messages to dock windows.
/// The caller must not hold the app state while this function runs.
pub fn show(
    gfx: &Gfx,
    owner: HWND,
    items: &[MenuItem],
    anchor: POINT,
    look: Look,
    style: MenuStyle,
    placement: Placement,
) -> Option<u32> {
    if needs_native_menu() {
        return show_native(owner, items, anchor, !look.light, placement);
    }
    match Popup::open(gfx, owner, items, anchor, look, style, placement) {
        Ok(popup) => popup.run(),
        Err(error) => {
            muelle_shell::log::line(&format!("menú: {error:#}"));
            show_native(owner, items, anchor, !look.light, placement)
        }
    }
}

/// A screen reader is running, or high contrast is on. Windows also has a
/// switch that says there is a screen reader, but it can stay on for years
/// after the last one: only then is it worth looking for one.
pub(crate) fn needs_native_menu() -> bool {
    let mut reader = BOOL::default();
    // SAFETY: The output is what the call expects.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETSCREENREADER,
            0,
            Some((&raw mut reader).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    high_contrast() || reader.as_bool() && muelle_shell::screen_reader::runs()
}

pub(crate) fn high_contrast() -> bool {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: The output is a valid structure of the size the call expects.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&raw mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// The label without its `&` marker, and the letter it marked.
fn strip_mnemonic(label: &str) -> (String, Option<char>) {
    let mut text = String::with_capacity(label.len());
    let mut mnemonic = None;
    let mut chars = label.chars();
    while let Some(c) = chars.next() {
        if c != '&' {
            text.push(c);
            continue;
        }
        match chars.next() {
            Some('&') => text.push('&'),
            Some(next) => {
                mnemonic.get_or_insert(next.to_lowercase().next().unwrap_or(next));
                text.push(next);
            }
            None => {}
        }
    }
    (text, mnemonic)
}

/* -------------------------------------------------------- Pop-ups' frame */

/// Applies the native frame used by dock popups. Returns whether DWM
/// accepted the corner preference so callers can provide a fallback.
pub(crate) fn apply_popup_frame(hwnd: HWND) -> bool {
    muelle_shell::system::enable_backdrop(hwnd.0 as isize);
    let round = DWMWCP_ROUND;
    // The shared material draws its own rim. Avoid a second fixed DWM border.
    let border = COLORREF(0xffff_fffe); // DWMWA_COLOR_NONE
    // SAFETY: Attribute values have the expected type and size; hwnd is a
    // live window owned by the caller. Older systems can reject attributes.
    unsafe {
        let rounded = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        )
        .is_ok();
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const border).cast(),
            size_of_val(&border) as u32,
        );
        rounded
    }
}

/* ---------------------------------------------------------- Native menu */

fn show_native(
    owner: HWND,
    items: &[MenuItem],
    anchor: POINT,
    dark: bool,
    placement: Placement,
) -> Option<u32> {
    apply_theme(dark);
    // SAFETY: The menu is destroyed before returning, and strings live through each call.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        append(menu, items);
        let chosen = track_native(owner, menu, TPM_NONOTIFY, anchor, placement, None);
        let _ = DestroyMenu(menu);
        chosen
    }
}

/// Puts `items` in a native menu, which owns the submenus from then on.
fn append(menu: HMENU, items: &[MenuItem]) {
    for item in items {
        // SAFETY: Live menus, and strings that live through each call.
        let _ = unsafe {
            match item {
                MenuItem::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
                MenuItem::Header(title) => AppendMenuW(
                    menu,
                    MF_STRING | MF_GRAYED,
                    0,
                    &HSTRING::from(title.replace('&', "&&")),
                ),
                MenuItem::Submenu {
                    label,
                    enabled,
                    items,
                } => {
                    let Ok(submenu) = CreatePopupMenu() else {
                        continue;
                    };
                    append(submenu, items);
                    let greyed = if *enabled { MF_STRING } else { MF_GRAYED };
                    AppendMenuW(
                        menu,
                        MF_POPUP | greyed,
                        submenu.0 as usize,
                        &HSTRING::from(label.as_str()),
                    )
                }
                MenuItem::Action {
                    command,
                    label,
                    checked,
                    enabled,
                    ..
                } => {
                    let mut flags = MF_STRING;
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    if !*enabled {
                        flags |= MF_GRAYED;
                    }
                    AppendMenuW(
                        menu,
                        flags,
                        *command as usize,
                        &HSTRING::from(label.as_str()),
                    )
                }
            }
        };
    }
}

/// Fills a native submenu that is about to open; `false` if it is not its own.
pub(crate) type FillPopup = fn(HMENU) -> bool;

/// Runs a native menu and returns the command chosen (`None` if dismissed).
/// The app in front before gets the focus back either way.
///
/// Such a menu only closes on a click elsewhere if its owner is the active
/// window. The dock must not be that owner: it is always on top, and the
/// window of an app opened from the menu then came up right behind it, always
/// on top as well and over every other app. A hidden, ordinary window is the
/// owner instead; `fallback` only if Windows refuses to create it.
pub(crate) fn track_native(
    fallback: HWND,
    menu: HMENU,
    flags: TRACK_POPUP_MENU_FLAGS,
    anchor: POINT,
    placement: Placement,
    fill: Option<FillPopup>,
) -> Option<u32> {
    let hidden = MenuOwner::new(anchor)
        .inspect_err(|error| muelle_shell::log::line(&format!("menú sin dueño propio: {error}")))
        .ok();
    let owner = hidden.as_ref().map_or(fallback, |owner| owner.0);
    FILL_POPUP.set(fill);
    // SAFETY: Calls on a live menu and on windows of this thread.
    let chosen = unsafe {
        let previous = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON | flags | placement.native_flags()).0,
            anchor.x,
            anchor.y,
            owner,
            None,
        );
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        // Before the owner goes, or Windows would choose who gets the focus.
        if GetForegroundWindow() == owner {
            let _ = SetForegroundWindow(previous);
        }
        chosen.0
    };
    FILL_POPUP.set(None);
    u32::try_from(chosen).ok().filter(|&command| command != 0)
}

thread_local! {
    static FILL_POPUP: Cell<Option<FillPopup>> = const { Cell::new(None) };
}

/// See [`track_native`]. Never shown. The start menu, too, has one take the
/// keyboard while the app it opened is on its way.
pub struct MenuOwner(HWND);

impl MenuOwner {
    /// At the menu's place, so that Windows sizes it for that display.
    pub fn new(anchor: POINT) -> windows::core::Result<Self> {
        static CLASS: OnceLock<u16> = OnceLock::new();
        let class = w!("MuelleMenuOwner");
        // SAFETY: Registers a class of this process and creates a window of it.
        unsafe {
            let instance = GetModuleHandleW(None)?;
            CLASS.get_or_init(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(owner_proc),
                    hInstance: instance.into(),
                    lpszClassName: class,
                    ..Default::default()
                })
            });
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                w!("Muelle"),
                WS_POPUP,
                anchor.x,
                anchor.y,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .map(Self)
        }
    }

    /// Takes the keyboard, if it is ours to give.
    pub fn take(&self) {
        // SAFETY: Our own window.
        let _ = unsafe { SetForegroundWindow(self.0) };
    }

    pub fn is_in_front(&self) -> bool {
        // SAFETY: Read-only.
        unsafe { GetForegroundWindow() == self.0 }
    }
}

impl Drop for MenuOwner {
    fn drop(&mut self) {
        // SAFETY: Our own window, on the thread that created it.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

unsafe extern "system" fn owner_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_INITMENUPOPUP
        && FILL_POPUP
            .get()
            .is_some_and(|fill| fill(HMENU(w.0 as *mut _)))
    {
        return LRESULT(0);
    }
    // SAFETY: The default handling of this window's own message.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Windows has no public API for dark Win32 menus, so this uses `uxtheme.dll`
/// functions by ordinal, as Windows Terminal and Notepad++ do. If unavailable
/// on another Windows version, the menu remains light.
pub fn apply_theme(dark: bool) {
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;

    static FUNCTIONS: OnceLock<Option<(SetPreferredAppMode, FlushMenuThemes)>> = OnceLock::new();
    let functions = FUNCTIONS.get_or_init(|| {
        // SAFETY: Functions exported at these ordinals have these signatures
        // since Windows 10 1903, and the library is never unloaded.
        unsafe {
            let module = LoadLibraryW(w!("uxtheme.dll")).ok()?;
            let set = GetProcAddress(module, PCSTR(135 as *const u8))?;
            let flush = GetProcAddress(module, PCSTR(136 as *const u8))?;
            Some((
                std::mem::transmute::<unsafe extern "system" fn() -> isize, SetPreferredAppMode>(
                    set,
                ),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, FlushMenuThemes>(flush),
            ))
        }
    });
    if let Some((set, flush)) = functions {
        // SAFETY: The function is resolved from the loaded module using its documented ordinal.
        unsafe {
            set(if dark { FORCE_DARK } else { FORCE_LIGHT });
            flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_native_menu_should_belong_to_a_hidden_ordinary_window() -> windows::core::Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongW, IsWindow, IsWindowVisible,
        };
        let owner = MenuOwner::new(POINT { x: 10, y: 10 })?;
        let hwnd = owner.0;
        // SAFETY: Read-only queries of our own window.
        let (style, visible) = unsafe {
            (
                GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
                IsWindowVisible(hwnd).as_bool(),
            )
        };
        assert_eq!(style & WS_EX_TOPMOST.0, 0);
        assert!(!visible);
        drop(owner);
        // SAFETY: Only asks whether the handle still names a window.
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
        Ok(())
    }

    #[test]
    fn a_submenu_should_be_filled_only_by_the_menu_that_is_open() -> windows::core::Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
        thread_local! {
            static FILLED: Cell<usize> = const { Cell::new(0) };
        }
        let owner = MenuOwner::new(POINT::default())?;
        let open = |submenu: usize| {
            // SAFETY: Our own window handles the message; the menu is only a number to it.
            unsafe { SendMessageW(owner.0, WM_INITMENUPOPUP, Some(WPARAM(submenu)), None) }
        };
        open(1);
        assert_eq!(FILLED.get(), 0);
        FILL_POPUP.set(Some(|menu| {
            FILLED.set(menu.0 as usize);
            true
        }));
        open(2);
        FILL_POPUP.set(None);
        open(3);
        assert_eq!(FILLED.get(), 2);
        Ok(())
    }

    #[test]
    fn strip_mnemonic_should_drop_the_marker_and_keep_its_letter() {
        assert_eq!(
            strip_mnemonic("Mostrar &escritorio"),
            ("Mostrar escritorio".to_owned(), Some('e'))
        );
        assert_eq!(
            strip_mnemonic("Show &Desktop"),
            ("Show Desktop".to_owned(), Some('d'))
        );
        assert_eq!(strip_mnemonic("A && B"), ("A & B".to_owned(), None));
    }
}
