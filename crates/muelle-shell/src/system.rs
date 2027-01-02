use std::{
    mem::size_of,
    sync::atomic::{AtomicBool, Ordering},
};
pub mod displays;

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
            MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
            MonitorFromWindow,
        },
        System::Com::CoTaskMemFree,
        System::Registry::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            RegGetValueW, RegSetKeyValueW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
            WindowsAndMessaging::{
                HWND_BROADCAST, SMTO_ABORTIFHUNG, SPI_GETCLIENTAREAANIMATION, SendMessageTimeoutW,
                SystemParametersInfoW, WM_SETTINGCHANGE,
            },
        },
    },
    core::{BOOL, PCWSTR, w},
};

/// Returns `true` if Windows uses the light theme for the taskbar and shell.
///
/// Assumes the dark theme on read failure (the Windows 11 shell default).
#[must_use]
pub fn uses_light_theme() -> bool {
    personalize(w!("SystemUsesLightTheme")).is_some_and(|value| value != 0)
}

/// Returns `true` while Windows draws see-through surfaces: "Transparency
/// effects" is on and energy saver is off (it turns them off). Otherwise the
/// system backdrop brush stops blurring and shows up black, so glass has to
/// be drawn solid. Also `false` on a Windows 10 that turned down
/// `enable_backdrop`.
#[must_use]
pub fn transparency_enabled() -> bool {
    if BACKDROP_REFUSED.load(Ordering::Relaxed) {
        return false;
    }
    // Missing means never changed, and the default is on.
    !energy_saver_on() && personalize(w!("EnableTransparency")) != Some(0)
}

/// Everything `transparency_enabled` goes by, for the log: a solid dock on
/// someone else's computer is otherwise a guess.
#[must_use]
pub fn glass_report() -> String {
    format!(
        "cristal: {} (Windows {}, efectos de transparencia {:?}, ahorro de energía {}, fondo {})",
        if transparency_enabled() { "sí" } else { "no" },
        windows_build().unwrap_or_default(),
        personalize(w!("EnableTransparency")),
        energy_saver_on(),
        if BACKDROP_REFUSED.load(Ordering::Relaxed) {
            "rechazado"
        } else {
            "admitido"
        },
    )
}

/// `true` while energy saver (battery saver on Windows 10) is on.
#[must_use]
pub fn energy_saver_on() -> bool {
    if let Some(on) = crate::power::notified_saver_state() {
        return on;
    }
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    const SAVER_ON: u8 = 1;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid structure the call fills in.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.SystemStatusFlag & SAVER_ON != 0
}

/// The input language of the window in front as two capital letters
/// ("ES", "EN"), or `None` with a single language installed: the Windows
/// taskbar only shows its language indicator when there is a choice.
#[must_use]
pub fn input_language() -> Option<String> {
    use windows::Win32::{
        Globalization::LCIDToLocaleName, UI::Input::KeyboardAndMouse::GetKeyboardLayoutList,
    };
    // SAFETY: Read-only queries; `name` is a valid buffer for the locale name.
    unsafe {
        if GetKeyboardLayoutList(None) < 2 {
            return None;
        }
        // Each thread has its own layout: the one that matters is in front.
        let language = (crate::keyboard::Context::current()?.layout as usize & 0xFFFF) as u32;
        let mut name = [0u16; 85];
        let len = usize::try_from(LCIDToLocaleName(language, Some(&mut name), 0)).ok()?;
        let tag = String::from_utf16_lossy(name.get(..len.checked_sub(1)?)?);
        let code = tag.split('-').next()?.to_uppercase();
        (!code.is_empty()).then_some(code)
    }
}

/// `true` on Windows 11 (build 22000 or later), `false` on Windows 10.
/// Read once: the version does not change while the dock runs.
#[must_use]
pub fn is_windows_11() -> bool {
    static WINDOWS_11: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WINDOWS_11.get_or_init(|| windows_build().is_none_or(|build| build >= 22000))
}

/// The Windows build number, e.g. 26100. Windows reports "10.0" for both
/// Windows 10 and 11; only the build tells them apart.
fn windows_build() -> Option<u32> {
    let mut buffer = [0u16; 16];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: `buffer` and `size` describe a valid buffer for the string.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len]).parse().ok()
}

/// A DWORD from the user's personalization settings.
/// The accent color chosen in Settings → Personalization → Colors, as
/// red, green and blue.
#[must_use]
pub fn accent_color() -> Option<[u8; 3]> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a valid 4-byte buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    // Stored as 0xAABBGGRR.
    let [r, g, b, _] = value.to_le_bytes();
    Some([r, g, b])
}

/// Whether Windows and its apps are in dark mode.
#[must_use]
pub fn uses_dark_apps() -> bool {
    personalize(w!("AppsUseLightTheme")) == Some(0)
}

/// Puts Windows and its apps in dark or light mode, as its settings do, and
/// tells every window. Telling can take a while: it has a thread of its own.
pub fn set_dark(dark: bool) {
    let light = u32::from(!dark);
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        // SAFETY: The number lives through the call.
        let done = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PERSONALIZE,
                name,
                REG_DWORD.0,
                Some((&raw const light).cast()),
                size_of::<u32>() as u32,
            )
        };
        if done.is_err() {
            crate::log::line(&format!("modo oscuro: error {}", done.0));
            return;
        }
    }
    std::thread::spawn(|| {
        let what = w!("ImmersiveColorSet");
        // SAFETY: The text is a constant; a window that hangs is passed over.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(what.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                200,
                None,
            );
        }
    });
}

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

fn personalize(name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a valid 4-byte buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PERSONALIZE,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .is_ok()
    .then_some(value)
}

/// Monitor bounds, work area, and scale in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    /// Full-screen bounds.
    pub screen: RECT,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    /// 1.0 = 96 DPI (100%).
    pub scale: f32,
}

/// Primary monitor. `None` only if Windows cannot describe it.
#[must_use]
pub fn primary_monitor() -> Option<Monitor> {
    // SAFETY: The origin is on the primary monitor in virtual screen coordinates.
    monitor_info(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

/// The monitor containing a screen point, with no fallback for gaps or disconnected displays.
#[must_use]
pub fn monitor_at(point: POINT) -> Option<Monitor> {
    // SAFETY: Read-only monitor lookup.
    monitor_info(unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) })
}

/// Bounds of the display `hwnd` is on, by most of its area. A minimized
/// window counts as where it was before.
#[must_use]
pub fn window_screen(hwnd: isize) -> Option<RECT> {
    // SAFETY: Read-only lookup; a window that is gone gets a display anyway.
    let monitor = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) };
    monitor_info(monitor).map(|monitor| monitor.screen)
}

/// Physical bounds of the connected displays, including negative coordinates.
#[must_use]
pub fn monitor_rects() -> Vec<RECT> {
    unsafe extern "system" fn append(_: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: EnumDisplayMonitors runs synchronously and supplies the
        // current monitor bounds. The caller owns the vector for that call.
        unsafe {
            (&mut *(data.0 as *mut Vec<RECT>)).push(*rect);
        }
        BOOL(1)
    }
    let mut screens = Vec::new();
    // SAFETY: The callback's vector lives through the synchronous enumeration.
    if unsafe {
        !EnumDisplayMonitors(
            None,
            None,
            Some(append),
            LPARAM((&raw mut screens) as isize),
        )
        .as_bool()
    } {
        screens.clear();
    }
    screens
}

fn monitor_info(handle: HMONITOR) -> Option<Monitor> {
    // SAFETY: Read-only queries using correctly sized structures.
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(handle, &mut info).as_bool() {
            return None;
        }
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        // Fall back to 96 DPI.
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        Some(Monitor {
            screen: info.rcMonitor,
            work_left: info.rcWork.left,
            work_top: info.rcWork.top,
            work_right: info.rcWork.right,
            work_bottom: info.rcWork.bottom,
            scale: dpi_x as f32 / 96.0,
        })
    }
}

/// Path to the user's Downloads folder, which may be on another drive.
#[must_use]
pub fn downloads_folder() -> Option<String> {
    // SAFETY: The returned string is copied and freed with the allocator that created it.
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        path
    }
}

/// `false` if the user turned off "Animation effects" in Windows settings.
#[must_use]
pub fn animations_enabled() -> bool {
    let mut enabled = BOOL::from(true);
    // SAFETY: `enabled` is a valid BOOL the call writes to.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        );
    }
    enabled.as_bool()
}

/// Enables or disables the DWM transitions (minimize, maximize, close
/// animations) of one window. It works across processes.
pub fn set_window_transitions(hwnd: isize, enabled: bool) {
    let disabled = BOOL::from(!enabled);
    // SAFETY: The value outlives the call; a window that has closed makes it fail harmlessly.
    unsafe {
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            windows::Win32::Foundation::HWND(hwnd as *mut _),
            windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const disabled).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

/// Set once Windows refuses to let the desktop show through our windows.
static BACKDROP_REFUSED: AtomicBool = AtomicBool::new(false);

/// Lets the system backdrop brush of one of our windows show the desktop
/// blurred; without this it appears black. Call it before the first
/// `transparency_enabled`, which reports solid glass if Windows refuses.
///
/// Windows 11 has an attribute for it. Windows 10 only has the undocumented
/// call its own shell uses, which paints nothing by itself either.
pub fn enable_backdrop(hwnd: isize) {
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
    };
    let hwnd = HWND(hwnd as *mut _);
    if is_windows_11() {
        let enable = BOOL::from(true);
        // SAFETY: The value outlives the call; a window that has closed makes
        // it fail harmlessly.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const enable).cast(),
                size_of::<BOOL>() as u32,
            );
        }
    } else if !accent_backdrop(hwnd) && !BACKDROP_REFUSED.swap(true, Ordering::Relaxed) {
        crate::log::line("cristal no disponible en este Windows 10: se dibuja sólido");
    }
}

/// The Windows 10 way (1809 or later): the accent state that only turns the
/// host backdrop brush on. The other states blur or tint the whole window.
fn accent_backdrop(hwnd: windows::Win32::Foundation::HWND) -> bool {
    use windows::{
        Win32::{
            Foundation::HWND,
            System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
        },
        core::s,
    };
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_HOSTBACKDROP: u32 = 5;
    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        color: u32,
        animation: u32,
    }
    #[repr(C)]
    struct CompositionAttribute {
        attribute: u32,
        data: *mut std::ffi::c_void,
        size: usize,
    }
    type SetAttribute = unsafe extern "system" fn(HWND, *mut CompositionAttribute) -> BOOL;

    let mut policy = AccentPolicy {
        state: ACCENT_ENABLE_HOSTBACKDROP,
        flags: 0,
        color: 0,
        animation: 0,
    };
    let mut attribute = CompositionAttribute {
        attribute: WCA_ACCENT_POLICY,
        data: (&raw mut policy).cast(),
        size: size_of::<AccentPolicy>(),
    };
    // SAFETY: user32 stays loaded for the whole process. The export has had
    // this signature since Windows 7, and both structures outlive the call.
    unsafe {
        let Some(set) = GetModuleHandleW(w!("user32.dll"))
            .ok()
            .and_then(|user32| GetProcAddress(user32, s!("SetWindowCompositionAttribute")))
        else {
            return false;
        };
        let set = std::mem::transmute::<unsafe extern "system" fn() -> isize, SetAttribute>(set);
        set(hwnd, &raw mut attribute).as_bool()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// 0..=100.
    pub percent: u8,
    pub charging: bool,
    pub saver: bool,
}

/// Battery state, or `None` on a computer without a battery.
#[must_use]
pub fn battery() -> Option<Battery> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid structure the call fills in.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    let saver = energy_saver_on();
    (status.BatteryFlag & NO_BATTERY == 0
        && status.BatteryFlag != UNKNOWN
        && status.BatteryLifePercent <= 100)
        .then_some(Battery {
            percent: status.BatteryLifePercent,
            charging: status.ACLineStatus == 1,
            saver,
        })
}

/// Current date and time in the regional format of the user, e.g. "vie 13 nov  19:42".
#[must_use]
pub fn clock_text() -> String {
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    let mut date = [0u16; 64];
    let mut time = [0u16; 32];
    // SAFETY: The buffers live for the calls, which return the length written
    // including the terminator (0 on failure).
    let (date_len, time_len) = unsafe {
        (
            GetDateFormatEx(
                None,
                Default::default(),
                None,
                w!("ddd d MMM"),
                Some(&mut date),
                None,
            ),
            GetTimeFormatEx(None, TIME_NOSECONDS, None, None, Some(&mut time)),
        )
    };
    let text =
        |buffer: &[u16], len: i32| String::from_utf16_lossy(&buffer[..(len - 1).max(0) as usize]);
    format!("{}  {}", text(&date, date_len), text(&time, time_len))
}

/// The time as the user's region writes it, in digits alone: "9:41".
#[must_use]
pub fn time_digits() -> String {
    use windows::Win32::{
        Globalization::{GetTimeFormatEx, TIME_NOSECONDS, TIME_NOTIMEMARKER},
        System::SystemInformation::GetLocalTime,
    };
    let mut text = [0u16; 32];
    // SAFETY: The buffer lives for the call, which returns the length
    // written including the terminator (0 on failure).
    let written = unsafe {
        GetTimeFormatEx(
            None,
            TIME_NOSECONDS | TIME_NOTIMEMARKER,
            None,
            None,
            Some(&mut text),
        )
    };
    let text = String::from_utf16_lossy(&text[..(written - 1).max(0) as usize]);
    hours_and_minutes(&text).unwrap_or_else(|| {
        // SAFETY: Reads the clock.
        let now = unsafe { GetLocalTime() };
        format!("{}:{:02}", now.wHour, now.wMinute)
    })
}

/// The two numbers in a time, whatever a region puts between them.
fn hours_and_minutes(text: &str) -> Option<String> {
    let mut numbers = text
        .split(|sign: char| !sign.is_ascii_digit())
        .filter(|part| !part.is_empty());
    let (hours, minutes) = (numbers.next()?, numbers.next()?);
    (numbers.next().is_none() && hours.len() <= 2 && minutes.len() == 2)
        .then(|| format!("{hours}:{minutes}"))
}

/// What a date shows, always in the order of the user's region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateForm {
    /// "Thu Apr 23", "Thu 23 Apr".
    Short,
    /// "Thursday, April 23", "Thursday 23 April".
    Long,
    /// "Thu, April 23", "Thu 23 April".
    ShortWeekday,
    /// "Thursday".
    Weekday,
    /// "April 23", "23 April".
    Day,
}

/// Today.
#[must_use]
pub fn date_text(form: DateForm) -> String {
    use windows::Win32::Globalization::{GetDateFormatEx, GetLocaleInfoEx, LOCALE_SMONTHDAY};
    use windows::core::{HSTRING, PCWSTR};
    let mut order = [0u16; 80];
    let mut date = [0u16; 80];
    // SAFETY: The buffers and the pattern live for the calls, which return
    // the length written including the terminator (0 on failure).
    unsafe {
        let written = GetLocaleInfoEx(PCWSTR::null(), LOCALE_SMONTHDAY, Some(&mut order));
        let order = String::from_utf16_lossy(&order[..(written - 1).max(0) as usize]);
        let pattern = HSTRING::from(date_pattern_of(form, &order));
        let written = GetDateFormatEx(
            None,
            Default::default(),
            None,
            &pattern,
            Some(&mut date),
            None,
        );
        let text = String::from_utf16_lossy(&date[..(written - 1).max(0) as usize]);
        match form {
            DateForm::Short => text,
            _ => capitalized(&text),
        }
    }
}

/// Many languages write weekdays in small letters, but not at the start.
fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// A time of day as the user's region writes it: "21:10", "9:10 PM".
#[must_use]
pub fn time_text(hour: u16, minute: u16) -> String {
    use windows::Win32::{
        Foundation::SYSTEMTIME,
        Globalization::{GetTimeFormatEx, TIME_NOSECONDS},
    };
    let time = SYSTEMTIME {
        wHour: hour,
        wMinute: minute,
        ..Default::default()
    };
    let mut text = [0u16; 32];
    // SAFETY: The time and the buffer live for the call, which returns the
    // length written including the terminator (0 on failure).
    let written =
        unsafe { GetTimeFormatEx(None, TIME_NOSECONDS, Some(&time), None, Some(&mut text)) };
    if written < 2 {
        return format!("{hour}:{minute:02}");
    }
    String::from_utf16_lossy(&text[..written as usize - 1])
}

/// A date without its year, short and as the user's region writes it: its
/// weekday alone ("Thu"), or the day and the month ("23 Apr").
#[must_use]
pub fn day_text(year: u16, month: u16, day: u16, weekday: bool) -> String {
    use windows::Win32::{
        Foundation::SYSTEMTIME,
        Globalization::{GetDateFormatEx, GetLocaleInfoEx, LOCALE_SMONTHDAY},
    };
    use windows::core::{HSTRING, PCWSTR};
    let date = SYSTEMTIME {
        wYear: year,
        wMonth: month,
        wDay: day,
        ..Default::default()
    };
    let (mut order, mut text) = ([0u16; 80], [0u16; 80]);
    // SAFETY: The buffers and the pattern live for the calls, which return
    // the length written including the terminator (0 on failure).
    let written = unsafe {
        let written = GetLocaleInfoEx(PCWSTR::null(), LOCALE_SMONTHDAY, Some(&mut order));
        let order = String::from_utf16_lossy(&order[..(written - 1).max(0) as usize]);
        let pattern = date_pattern(&order);
        let pattern = HSTRING::from(if weekday {
            "ddd"
        } else {
            pattern.trim_start_matches("ddd ")
        });
        GetDateFormatEx(
            None,
            Default::default(),
            Some(&date),
            &pattern,
            Some(&mut text),
            None,
        )
    };
    String::from_utf16_lossy(&text[..(written - 1).max(0) as usize])
}

/// From how a region writes a day and its month ("MMMM d"): with a short
/// month, after a short weekday.
fn date_pattern(month_and_day: &str) -> String {
    if !(month_and_day.contains('M') && month_and_day.contains('d')) {
        return "ddd d MMM".into();
    }
    // Some regions put the day first with a zero before it.
    let short = month_and_day.replace("MMMM", "MMM").replace("dd", "d");
    format!("ddd {short}")
}

/// The same for any form. In a long date a comma follows the weekday where the
/// month comes first, as in "Thursday, April 23".
fn date_pattern_of(form: DateForm, month_and_day: &str) -> String {
    let day = if month_and_day.contains('M') && month_and_day.contains('d') {
        month_and_day.replace("dd", "d")
    } else {
        "d MMMM".into()
    };
    let comma = if day.starts_with("MMM") { "," } else { "" };
    match form {
        DateForm::Short => date_pattern(month_and_day),
        DateForm::Long => format!("dddd{comma} {day}"),
        DateForm::ShortWeekday => format!("ddd{comma} {day}"),
        DateForm::Weekday => "dddd".into(),
        DateForm::Day => day,
    }
}

#[cfg(test)]
mod lock_clock_tests {
    use super::{
        DateForm, capitalized, date_pattern, date_pattern_of, date_text, day_text,
        hours_and_minutes, time_digits, time_text,
    };

    #[test]
    fn a_moment_should_be_written_whatever_the_region() {
        let time = time_text(21, 5);
        assert!(time.contains("05") && time.len() < 16, "{time}");
        let (weekday, date) = (day_text(2026, 12, 28, true), day_text(2026, 12, 28, false));
        assert!(!weekday.is_empty() && !weekday.contains("28"), "{weekday}");
        assert!(date.contains("28") && !date.contains("2026"), "{date}");
    }

    #[test]
    fn a_time_should_read_the_same_whatever_a_region_puts_in_it() {
        for (written, expected) in [
            ("9:41", Some("9:41")),
            ("09:41", Some("09:41")),
            ("9.41", Some("9:41")),
            ("21h41", Some("21:41")),
            (" 9:41 ", Some("9:41")),
            ("", None),
            ("941", None),
            ("9:41:30", None),
        ] {
            assert_eq!(hours_and_minutes(written).as_deref(), expected, "{written}");
        }
    }

    #[test]
    fn a_date_should_keep_the_order_of_its_region() {
        assert_eq!(date_pattern("MMMM d"), "ddd MMM d");
        assert_eq!(date_pattern("d MMMM"), "ddd d MMM");
        assert_eq!(date_pattern("MMMM dd"), "ddd MMM d");
        assert_eq!(date_pattern("M月d日"), "ddd M月d日");
        assert_eq!(date_pattern("d 'de' MMMM"), "ddd d 'de' MMM");
        assert_eq!(date_pattern(""), "ddd d MMM");
    }

    #[test]
    fn a_long_date_should_read_as_its_region_writes_it() {
        let long = |order| date_pattern_of(DateForm::Long, order);
        assert_eq!(long("MMMM d"), "dddd, MMMM d");
        assert_eq!(long("d MMMM"), "dddd d MMMM");
        assert_eq!(long("M月d日"), "dddd M月d日");
        assert_eq!(long(""), "dddd d MMMM");
        let stacked = date_pattern_of(DateForm::ShortWeekday, "MMMM dd");
        assert_eq!(stacked, "ddd, MMMM d");
        assert_eq!(date_pattern_of(DateForm::Day, "MMMM dd"), "MMMM d");
        assert_eq!(capitalized("söndag 3 januari"), "Söndag 3 januari");
        assert_eq!(capitalized("ärlig"), "Ärlig");
        assert_eq!(capitalized(""), "");
    }

    #[test]
    fn windows_should_give_a_time_and_a_date() {
        assert!(hours_and_minutes(&time_digits()).is_some());
        let digits = |form| date_text(form).chars().any(|sign| sign.is_ascii_digit());
        assert!(digits(DateForm::Short) && digits(DateForm::Long) && digits(DateForm::Day));
        assert!(!digits(DateForm::Weekday) && !date_text(DateForm::Weekday).is_empty());
    }
}

#[cfg(test)]
mod backdrop_tests {
    use super::*;
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP},
    };

    #[test]
    fn windows_takes_the_accent_backdrop_for_our_windows_only() -> windows::core::Result<()> {
        // SAFETY: A hidden window of a system class, destroyed below.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                None,
                None,
            )
        }?;
        assert!(accent_backdrop(window));
        // SAFETY: The window made above, on its own thread.
        unsafe { DestroyWindow(window) }?;
        assert!(!accent_backdrop(HWND::default()));
        Ok(())
    }
}
