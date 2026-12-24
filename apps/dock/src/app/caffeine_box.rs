//! The box that asks how long to stay awake, for some minutes or until a time
//! of the 24-hour clock: a small dialog in
//! Windows' own style, dark or light as the menu bar. Its template is built
//! here, so that the dialog manager brings the keyboard (Tab, Enter, Escape),
//! screen readers and the scale of each display.
use crate::{menu, strings};
use muelle_config::Language;
use std::{
    cell::Cell,
    ffi::c_void,
    sync::atomic::{AtomicIsize, Ordering},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{
                CreateSolidBrush, DeleteObject, GetMonitorInfoW, HBRUSH, HDC,
                MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, SetBkColor, SetTextColor,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::SetWindowTheme,
            Controls::{CheckRadioButton, IsDlgButtonChecked},
            Input::KeyboardAndMouse::{EnableWindow, SetFocus},
            WindowsAndMessaging::{
                DLGTEMPLATE, DialogBoxIndirectParamW, EndDialog, GWLP_USERDATA, GetDlgItem,
                GetDlgItemInt, GetDlgItemTextW, GetWindowLongPtrW, GetWindowRect, SWP_NOACTIVATE,
                SWP_NOSIZE, SWP_NOZORDER, SendDlgItemMessageW, SetDlgItemInt, SetDlgItemTextW,
                SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, WM_COMMAND, WM_CTLCOLORBTN,
                WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_INITDIALOG, WM_SHOWWINDOW,
            },
        },
    },
    core::{HSTRING, w},
};

/// A whole day.
const MOST: u32 = 24 * 60;

const OK: i32 = 1;
const CANCEL: i32 = 2;
const TITLE: i32 = 100;
/// The two choices, their names and their fields. The names are apart from
/// the round buttons, which cannot draw theirs in light letters.
const FOR: i32 = 101;
const UNTIL: i32 = 102;
const FOR_NAME: i32 = 103;
const UNTIL_NAME: i32 = 104;
const MINUTES: i32 = 105;
const CLOCK: i32 = 106;

const GROUND: COLORREF = COLORREF(0x002B_2B2B);
const FIELD_GROUND: COLORREF = COLORREF(0x0038_3838);
const INK: COLORREF = COLORREF(0x00F2_F2F2);

/// The box that is open, if any.
static OPEN: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Minutes(u32),
    /// An hour and a minute.
    Until(u32, u32),
}

struct Ask {
    /// What the box starts with.
    start: Option<Answer>,
    answer: Cell<Option<Answer>>,
    /// It opens under this point.
    anchor: POINT,
    /// Behind everything and behind the field, when dark.
    dark: Option<(HBRUSH, HBRUSH)>,
}

impl Ask {
    fn new(anchor: POINT, dark: bool, start: Option<Answer>) -> Self {
        // SAFETY: Two brushes of ours, deleted with this.
        let dark =
            dark.then(|| unsafe { (CreateSolidBrush(GROUND), CreateSolidBrush(FIELD_GROUND)) });
        Self {
            start,
            answer: Cell::new(None),
            anchor,
            dark,
        }
    }
}

impl Drop for Ask {
    fn drop(&mut self) {
        if let Some((ground, field)) = self.dark {
            // SAFETY: Our own brushes; the dialog is gone.
            unsafe {
                let _ = DeleteObject(ground.into());
                let _ = DeleteObject(field.into());
            }
        }
    }
}

fn accepted(minutes: u32) -> bool {
    (1..=MOST).contains(&minutes)
}

/// "23:30", "9:05" or "2330".
fn clock_time(text: &str) -> Option<(u32, u32)> {
    let text = text.trim();
    let (hour, minute) = match text.split_once([':', '：', '.']) {
        Some(parts) => parts,
        None if text.len() == 4 => text.split_at_checked(2)?,
        None => return None,
    };
    let number = |digits: &str, most: u32| {
        let digits_only = digits.bytes().all(|byte| byte.is_ascii_digit());
        let number = digits.parse().ok().filter(|&number| number <= most);
        number.filter(|_| digits_only)
    };
    if minute.len() != 2 || hour.len() > 2 {
        return None;
    }
    Some((number(hour, 23)?, number(minute, 59)?))
}

/// Asks, under `anchor`. `None` if cancelled. Like a menu, it goes on
/// dispatching the dock's messages: the app must not be borrowed. Asked while
/// already open, it only brings that box forward.
pub(super) fn ask(anchor: POINT, light: bool, start: Option<Answer>) -> Option<Answer> {
    let open = OPEN.load(Ordering::Relaxed);
    if open != 0 {
        // SAFETY: Our own window; a stale one is refused.
        unsafe {
            let _ = SetForegroundWindow(HWND(open as *mut c_void));
        }
        return None;
    }
    let ask = Ask::new(anchor, !light && !menu::high_contrast(), start);
    menu::apply_theme(!light);
    let template = template();
    // SAFETY: The template is aligned and complete, and it and `ask` outlive
    // the dialog, which is gone when the call returns.
    let answer = unsafe {
        GetModuleHandleW(None).map(|instance| {
            DialogBoxIndirectParamW(
                Some(instance.into()),
                template.as_ptr().cast::<DLGTEMPLATE>(),
                None,
                Some(dialog),
                LPARAM(&raw const ask as isize),
            )
        })
    };
    OPEN.store(0, Ordering::Relaxed);
    match answer {
        Ok(closed) if closed >= 0 => ask.answer.get(),
        _ => {
            muelle_shell::log::line("cafeína: no se pudo abrir el cuadro de tiempo");
            None
        }
    }
}

/// A dialog template in memory (`DLGTEMPLATE`), as double words because
/// Windows wants each control on that boundary.
fn template() -> Vec<u32> {
    // Styles: captions, system menu and modal frame; font in the template.
    const DIALOG: u32 = 0x8000_0000 | 0x00C0_0000 | 0x0008_0000 | 0x80 | 0x40;
    const CHILD: u32 = 0x4000_0000 | 0x1000_0000;
    const TAB_STOP: u32 = 0x0001_0000;
    const BORDER: u32 = 0x0080_0000;
    const NUMBER: u32 = 0x2000;
    const DEFAULT: u32 = 1;
    const ROUND: u32 = 9;
    const GROUP: u32 = 0x0002_0000;
    const CLICKS: u32 = 0x100;
    const SCROLL: u32 = 0x80;
    const TOOL_WINDOW: u32 = 0x80;
    const RIGHT_TO_LEFT: u32 = 0x0040_0000;
    const BUTTON: u16 = 0x80;
    const EDIT: u16 = 0x81;
    const STATIC: u16 = 0x82;

    let t = strings::text();
    let minutes = t.caffeine_for.replace("{most}", &MOST.to_string());
    let ltr = strings::language() != Language::Ar;
    let extended = TOOL_WINDOW | if ltr { 0 } else { RIGHT_TO_LEFT };
    // In dialog units: x, y, width, height.
    let field = CHILD | TAB_STOP | BORDER | SCROLL;
    let name = CHILD | CLICKS;
    let controls: [(u32, [u16; 4], i32, u16, &str); 9] = [
        (CHILD, [10, 9, 210, 10], TITLE, STATIC, t.caffeine_ask),
        (
            CHILD | TAB_STOP | GROUP | ROUND,
            [10, 26, 8, 10],
            FOR,
            BUTTON,
            &minutes,
        ),
        (
            CHILD | ROUND,
            [10, 45, 8, 10],
            UNTIL,
            BUTTON,
            t.caffeine_until,
        ),
        (field | GROUP | NUMBER, [170, 24, 50, 13], MINUTES, EDIT, ""),
        (field, [170, 43, 50, 13], CLOCK, EDIT, ""),
        (name, [22, 26, 144, 10], FOR_NAME, STATIC, &minutes),
        (
            name,
            [22, 45, 144, 10],
            UNTIL_NAME,
            STATIC,
            t.caffeine_until,
        ),
        (
            CHILD | TAB_STOP | GROUP | DEFAULT,
            [112, 67, 52, 15],
            OK,
            BUTTON,
            t.ok,
        ),
        (
            CHILD | TAB_STOP,
            [168, 67, 52, 15],
            CANCEL,
            BUTTON,
            t.cancel,
        ),
    ];

    let mut words: Vec<u16> = Vec::new();
    let long =
        |words: &mut Vec<u16>, value: u32| words.extend([value as u16, (value >> 16) as u16]);
    let string =
        |words: &mut Vec<u16>, text: &str| words.extend(text.encode_utf16().chain(Some(0)));
    long(&mut words, DIALOG);
    long(&mut words, extended);
    // Its controls, place and size; no menu, the usual class.
    words.extend([controls.len() as u16, 0, 0, 230, 91, 0, 0]);
    string(&mut words, t.caffeine_name);
    words.push(9);
    string(&mut words, "Segoe UI");
    for (style, place, id, class, text) in controls {
        if words.len() % 2 == 1 {
            words.push(0);
        }
        long(&mut words, style);
        long(&mut words, 0);
        words.extend(place);
        words.extend([id as u16, 0xFFFF, class]);
        string(&mut words, text);
        words.push(0);
    }
    words
        .chunks(2)
        .map(|pair| u32::from(pair[0]) | u32::from(pair.get(1).copied().unwrap_or(0)) << 16)
        .collect()
}

/// What the chosen one of the two says, if it makes sense.
fn typed(hwnd: HWND) -> Option<Answer> {
    // SAFETY: Reads our own controls; anything but a number reads as 0.
    unsafe {
        if IsDlgButtonChecked(hwnd, UNTIL) == 1 {
            let mut text = [0; 8];
            let length = GetDlgItemTextW(hwnd, CLOCK, &mut text) as usize;
            let (hour, minute) = clock_time(&String::from_utf16_lossy(&text[..length]))?;
            Some(Answer::Until(hour, minute))
        } else {
            let minutes = GetDlgItemInt(hwnd, MINUTES, None, false);
            accepted(minutes).then_some(Answer::Minutes(minutes))
        }
    }
}

/// Chooses one of the two, and lets OK be pressed only if it makes sense.
fn choose(hwnd: HWND, choice: i32) {
    // SAFETY: Our own dialog and its controls.
    unsafe {
        let _ = CheckRadioButton(hwnd, FOR, UNTIL, choice);
        if let Ok(ok) = GetDlgItem(Some(hwnd), OK) {
            let _ = EnableWindow(ok, typed(hwnd).is_some());
        }
    }
}

/// Ready to type in a field, over what it says.
fn type_in(hwnd: HWND, field: i32) {
    const SELECT: u32 = 0x00B1; // EM_SETSEL
    // SAFETY: Our own field.
    unsafe {
        if let Ok(control) = GetDlgItem(Some(hwnd), field) {
            let _ = SetFocus(Some(control));
        }
        SendDlgItemMessageW(hwnd, field, SELECT, WPARAM(0), LPARAM(-1));
    }
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    const FIELD_ENTERED: usize = 0x0100; // EN_SETFOCUS
    const FIELD_CHANGED: usize = 0x0300; // EN_CHANGE
    const CLICKED: usize = 0; // BN_CLICKED, STN_CLICKED
    // SAFETY: Set below to what `ask` keeps until the dialog is gone.
    let ask = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Ask).as_ref() };
    match msg {
        WM_INITDIALOG => {
            // SAFETY: `ask` passes itself.
            if let Some(ask) = unsafe { (l.0 as *const Ask).as_ref() } {
                unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, l.0) };
                OPEN.store(hwnd.0 as isize, Ordering::Relaxed);
                open(hwnd, ask);
            }
            0 // The keyboard is where `open` left it.
        }
        WM_SHOWWINDOW if w.0 != 0 => {
            // SAFETY: Our own window.
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            0
        }
        WM_COMMAND => {
            let (id, notice) = ((w.0 & 0xFFFF) as i32, w.0 >> 16);
            match (id, notice) {
                (MINUTES, FIELD_ENTERED | FIELD_CHANGED) | (FOR, CLICKED) => choose(hwnd, FOR),
                (CLOCK, FIELD_ENTERED | FIELD_CHANGED) | (UNTIL, CLICKED) => choose(hwnd, UNTIL),
                (FOR_NAME, CLICKED) => type_in(hwnd, MINUTES),
                (UNTIL_NAME, CLICKED) => type_in(hwnd, CLOCK),
                (OK, _) => {
                    if let (Some(ask), Some(answer)) = (ask, typed(hwnd)) {
                        ask.answer.set(Some(answer));
                        // SAFETY: Our own dialog.
                        unsafe {
                            let _ = EndDialog(hwnd, 0);
                        }
                    }
                }
                // SAFETY: Our own dialog.
                (CANCEL, _) => unsafe {
                    let _ = EndDialog(hwnd, 0);
                },
                _ => return 0,
            }
            1
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => {
            let Some((ground, field)) = ask.and_then(|ask| ask.dark) else {
                return 0;
            };
            let (color, brush) = if msg == WM_CTLCOLOREDIT {
                (FIELD_GROUND, field)
            } else {
                (GROUND, ground)
            };
            let hdc = HDC(w.0 as *mut c_void);
            // SAFETY: The control's own device context, lent for this message.
            unsafe {
                SetTextColor(hdc, INK);
                SetBkColor(hdc, color);
            }
            brush.0 as isize
        }
        _ => 0,
    }
}

fn open(hwnd: HWND, ask: &Ask) {
    const LIMIT_TEXT: u32 = 0x00C5; // EM_LIMITTEXT
    const EXAMPLE: u32 = 0x1501; // EM_SETCUEBANNER
    // SAFETY: Our own new dialog and its controls; every output is a valid
    // structure of the size the call expects.
    unsafe {
        SendDlgItemMessageW(hwnd, MINUTES, LIMIT_TEXT, WPARAM(4), LPARAM(0));
        SendDlgItemMessageW(hwnd, CLOCK, LIMIT_TEXT, WPARAM(5), LPARAM(0));
        // An example in grey, also while the keyboard is there.
        let example = w!("23:30");
        SendDlgItemMessageW(
            hwnd,
            CLOCK,
            EXAMPLE,
            WPARAM(1),
            LPARAM(example.as_ptr() as isize),
        );
        match ask.start {
            Some(Answer::Until(hour, minute)) => {
                let time = HSTRING::from(format!("{hour:02}:{minute:02}"));
                let _ = SetDlgItemTextW(hwnd, CLOCK, &time);
            }
            Some(Answer::Minutes(minutes)) => {
                let _ = SetDlgItemInt(hwnd, MINUTES, minutes, false);
            }
            None => {}
        }
        let (choice, field) = match ask.start {
            Some(Answer::Until(..)) => (UNTIL, CLOCK),
            _ => (FOR, MINUTES),
        };
        choose(hwnd, choice);
        type_in(hwnd, field);
        if ask.dark.is_some() {
            let on = 1i32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const on).cast(),
                size_of::<i32>() as u32,
            );
            for (id, theme) in [
                (OK, w!("DarkMode_Explorer")),
                (CANCEL, w!("DarkMode_Explorer")),
                (FOR, w!("DarkMode_Explorer")),
                (UNTIL, w!("DarkMode_Explorer")),
                (MINUTES, w!("DarkMode_CFD")),
                (CLOCK, w!("DarkMode_CFD")),
            ] {
                if let Ok(control) = GetDlgItem(Some(hwnd), id) {
                    let _ = SetWindowTheme(control, theme, None);
                }
            }
        }
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(
            MonitorFromPoint(ask.anchor, MONITOR_DEFAULTTONEAREST),
            &raw mut monitor,
        )
        .as_bool()
        {
            return;
        }
        // Twice: on a display of another scale it changes size on arriving.
        for _ in 0..2 {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &raw mut rect).is_err() {
                return;
            }
            let (x, y) = place(
                ask.anchor,
                (rect.right - rect.left, rect.bottom - rect.top),
                monitor.rcWork,
            );
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// Centred under `anchor`, and whole inside `area`.
fn place(anchor: POINT, (width, height): (i32, i32), area: RECT) -> (i32, i32) {
    (
        (anchor.x - width / 2)
            .min(area.right - width)
            .max(area.left),
        anchor.y.min(area.bottom - height).max(area.top),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, SelectObject,
        },
        UI::{
            Input::KeyboardAndMouse::IsWindowEnabled,
            WindowsAndMessaging::{
                CreateDialogIndirectParamW, DestroyWindow, IsWindowVisible, SendMessageW, WM_PRINT,
            },
        },
    };

    #[test]
    fn it_should_accept_a_minute_to_a_day() {
        assert!(!accepted(0) && accepted(1) && accepted(90) && accepted(1440) && !accepted(1441));
    }

    #[test]
    fn it_should_read_24_hour_times() {
        for (text, time) in [
            ("23:30", (23, 30)),
            ("9:05", (9, 5)),
            (" 09:05 ", (9, 5)),
            ("0:00", (0, 0)),
            ("2330", (23, 30)),
            ("7.45", (7, 45)),
            ("23：30", (23, 30)),
        ] {
            assert_eq!(clock_time(text), Some(time), "{text}");
        }
        for text in [
            "", "23", "24:00", "12:60", "9:5", ":30", "12:", "+1:30", "1:+3", "230", "1é3", "ab:cd",
        ] {
            assert_eq!(clock_time(text), None, "{text}");
        }
    }

    #[test]
    fn it_should_open_under_the_button_and_stay_on_its_display() {
        let area = RECT {
            left: 0,
            top: 30,
            right: 1000,
            bottom: 700,
        };
        let at = |x, y| place(POINT { x, y }, (300, 100), area);
        assert_eq!(at(500, 40), (350, 40));
        assert_eq!(at(990, 40), (700, 40));
        assert_eq!(at(5, 5), (0, 30));
        assert_eq!(at(500, 690), (350, 600));
    }

    /// The real dialog, never shown. With `MUELLE_BOX_PREVIEW`, a folder, it
    /// writes a picture of it there, dark and light.
    #[test]
    #[ignore = "Hidden dialog of its own; takes no focus"]
    fn native_box_only_accepts_times_it_can_keep() -> anyhow::Result<()> {
        for dark in [true, false] {
            menu::apply_theme(dark);
            let ask = Ask::new(POINT { x: 600, y: 40 }, dark, Some(Answer::Minutes(20)));
            let template = template();
            // SAFETY: As in `ask`, but not modal and never shown.
            unsafe {
                let hwnd = CreateDialogIndirectParamW(
                    None,
                    template.as_ptr().cast(),
                    None,
                    Some(dialog),
                    LPARAM(&raw const ask as isize),
                )?;
                assert!(!IsWindowVisible(hwnd).as_bool());
                let ok = GetDlgItem(Some(hwnd), OK)?;
                assert_eq!(typed(hwnd), Some(Answer::Minutes(20)));
                for (text, minutes) in [
                    (w!("0"), None),
                    (w!("90"), Some(90)),
                    (w!(""), None),
                    (w!("1440"), Some(1440)),
                    (w!("1441"), None),
                    (w!("abc"), None),
                    (w!("25"), Some(25)),
                ] {
                    SetDlgItemTextW(hwnd, MINUTES, text)?;
                    assert_eq!(typed(hwnd), minutes.map(Answer::Minutes));
                    assert_eq!(IsWindowEnabled(ok).as_bool(), minutes.is_some());
                }
                // Writing a time chooses it; the round buttons go back and forth.
                for (text, time) in [
                    (w!("7:0"), None),
                    (w!("7:05"), Some(Answer::Until(7, 5))),
                    (w!("25:00"), None),
                    (w!("23:30"), Some(Answer::Until(23, 30))),
                ] {
                    SetDlgItemTextW(hwnd, CLOCK, text)?;
                    assert_eq!(typed(hwnd), time);
                    assert_eq!(IsWindowEnabled(ok).as_bool(), time.is_some());
                }
                choose(hwnd, FOR);
                assert_eq!(typed(hwnd), Some(Answer::Minutes(25)));
                choose(hwnd, UNTIL);
                assert_eq!(typed(hwnd), Some(Answer::Until(23, 30)));
                if let Some(folder) = std::env::var_os("MUELLE_BOX_PREVIEW") {
                    let name = if dark { "dark.png" } else { "light.png" };
                    picture(hwnd, &std::path::Path::new(&folder).join(name))?;
                }
                DestroyWindow(hwnd)?;
                OPEN.store(0, Ordering::Relaxed);
            }
        }
        Ok(())
    }

    /// # Safety
    /// `hwnd` is a live window of this thread.
    unsafe fn picture(hwnd: HWND, path: &std::path::Path) -> anyhow::Result<()> {
        // Frame, inside, background and controls.
        const ALL: isize = 2 | 4 | 8 | 16;
        let mut rect = RECT::default();
        unsafe { GetWindowRect(hwnd, &raw mut rect)? };
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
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
        let mut bits = std::ptr::null_mut();
        // SAFETY: The bitmap holds width * height pixels until it is deleted.
        let pixels = unsafe {
            let hdc = CreateCompatibleDC(None);
            let bitmap = CreateDIBSection(
                None,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                None,
                0,
            )?;
            let old = SelectObject(hdc, bitmap.into());
            SendMessageW(
                hwnd,
                WM_PRINT,
                Some(WPARAM(hdc.0 as usize)),
                Some(LPARAM(ALL)),
            );
            let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize);
            let rgb: Vec<u8> = bgra
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0]])
                .collect();
            SelectObject(hdc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(hdc);
            rgb
        };
        let file = std::fs::File::create(path)?;
        let mut encoder = png::Encoder::new(file, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header()?.write_image_data(&pixels)?;
        Ok(())
    }
}
