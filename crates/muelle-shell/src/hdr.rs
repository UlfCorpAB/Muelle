//! How bright ordinary content is on the displays in HDR: what Windows'
//! settings call "SDR content brightness". There is a public way to read it,
//! and the one Settings itself uses to change it. That one shows only values
//! meant to stay, and is dear: a hundred a second kept DWM at a whole
//! processor core. So while a slider moves, DWM is asked itself.
use std::sync::OnceLock;
use windows::{
    Win32::{
        Devices::Display::{
            DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
            DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
            DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
            DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL,
            DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo,
            DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
            QueryDisplayConfig,
        },
        Foundation::{LPARAM, LUID, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{BOOL, HRESULT, PCSTR, w},
};

/// Not in any header: what Settings sends for its slider.
const SET_SDR_WHITE_LEVEL: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(-18);

#[repr(C)]
struct SetWhiteLevel {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    level: u32,
    /// Whether it is to stay. Otherwise it is noted down, but not shown.
    last: u8,
}

/// `DwmpSDRToHDRBoost`, exported without its name: 1 is 80 nits. It shows at
/// once and nothing remembers it.
type Boost = unsafe extern "system" fn(HMONITOR, f64) -> HRESULT;
const BOOST: usize = 171;

fn boost() -> Option<Boost> {
    static FOUND: OnceLock<Option<Boost>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        // SAFETY: The system's own library, never let go of; the function
        // takes a display and a number, as others that adjust it found.
        unsafe {
            let dwm = LoadLibraryExW(w!("dwmapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let found = GetProcAddress(dwm, PCSTR(BOOST as *const u8))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                Boost,
            >(found))
        }
    })
}

/// Levels at the ends of Windows' slider: 80 and 480 nits.
const DARKEST: u32 = 1000;
const BRIGHTEST: u32 = 6000;

/// The displays that show HDR now.
#[derive(Clone, Debug)]
pub struct Displays(Vec<Display>);

#[derive(Clone, Debug)]
struct Display {
    target: (LUID, u32),
    /// Its `HMONITOR`, for DWM.
    monitor: Option<isize>,
}

impl Displays {
    /// `None` when no display is in HDR.
    #[must_use]
    pub fn find() -> Option<Self> {
        let (mut paths, mut modes) = (0, 0);
        // SAFETY: The counts, then buffers of those sizes, live through the
        // calls.
        let paths = unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &raw mut paths, &raw mut modes)
                .ok()
                .ok()?;
            let mut path_list = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
            let mut mode_list = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &raw mut paths,
                path_list.as_mut_ptr(),
                &raw mut modes,
                mode_list.as_mut_ptr(),
                None,
            )
            .ok()
            .ok()?;
            path_list.truncate(paths as usize);
            path_list
        };
        let mut found: Vec<Display> = Vec::new();
        for path in paths {
            let target = (path.targetInfo.adapterId, path.targetInfo.id);
            if !found.iter().any(|one| one.target == target) && is_hdr(target) {
                let monitor = monitor((path.sourceInfo.adapterId, path.sourceInfo.id));
                found.push(Display { target, monitor });
            }
        }
        (!found.is_empty()).then_some(Self(found))
    }

    /// Where Windows' slider would be, 0 to 100.
    #[must_use]
    pub fn percent(&self) -> Option<u8> {
        self.0
            .first()
            .and_then(|display| level(display.target))
            .map(percent)
    }

    /// Moves it on all of them; `last` when it is let go, for it to stay.
    pub fn set(&self, percent: u8, last: bool) {
        let level = level_of(percent);
        for display in &self.0 {
            if !last && display.show(level) {
                continue;
            }
            let result = set_level(display.target, level, last);
            if result != 0 {
                crate::log::line(&format!("brillo SDR en HDR: error {result}"));
            }
        }
    }
}

impl Display {
    /// Shows a level for now; whether DWM could.
    fn show(&self, level: u32) -> bool {
        let (Some(boost), Some(monitor)) = (boost(), self.monitor) else {
            return false;
        };
        // SAFETY: A number and a display; one that has gone is refused.
        unsafe { boost(HMONITOR(monitor as *mut _), f64::from(level) / 1000.0) }.is_ok()
    }
}

/// The `HMONITOR` that shows a source of the display configuration.
fn monitor(source: (LUID, u32)) -> Option<isize> {
    let kind = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(kind, source),
        ..Default::default()
    };
    // SAFETY: The packet lives through the call and says its size.
    if unsafe { DisplayConfigGetDeviceInfo(&raw mut name.header) } != 0 {
        return None;
    }
    unsafe extern "system" fn append(one: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
        // SAFETY: The caller's vector, for the length of its call.
        unsafe { (*(all.0 as *mut Vec<HMONITOR>)).push(one) };
        BOOL(1)
    }
    let mut all: Vec<HMONITOR> = Vec::new();
    // SAFETY: The vector lives through the enumeration, which is synchronous.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(append), LPARAM(&raw mut all as isize)) };
    let named = |one: &HMONITOR| {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: The structure says its size, that with a name.
        unsafe { GetMonitorInfoW(*one, (&raw mut info).cast()) }.as_bool()
            && info.szDevice == name.viewGdiDeviceName
    };
    all.into_iter().find(named).map(|one| one.0 as isize)
}

fn set_level(target: (LUID, u32), level: u32, last: bool) -> i32 {
    let change = SetWhiteLevel {
        header: header::<SetWhiteLevel>(SET_SDR_WHITE_LEVEL, target),
        level,
        last: u8::from(last),
    };
    // SAFETY: The packet lives through the call and says its size.
    unsafe { DisplayConfigSetDeviceInfo(&raw const change.header) }
}

fn percent(level: u32) -> u8 {
    let level = level.clamp(DARKEST, BRIGHTEST) - DARKEST;
    ((level * 100 + (BRIGHTEST - DARKEST) / 2) / (BRIGHTEST - DARKEST)) as u8
}

fn level_of(percent: u8) -> u32 {
    DARKEST + u32::from(percent.min(100)) * (BRIGHTEST - DARKEST) / 100
}

fn header<T>(
    kind: DISPLAYCONFIG_DEVICE_INFO_TYPE,
    (adapter, id): (LUID, u32),
) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: kind,
        size: size_of::<T>() as u32,
        adapterId: adapter,
        id,
    }
}

fn is_hdr(target: (LUID, u32)) -> bool {
    let kind = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
    let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
        header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(kind, target),
        ..Default::default()
    };
    // SAFETY: The packet lives through the call and says its size. All of
    // the union is one number; its second bit says that HDR is on.
    unsafe {
        DisplayConfigGetDeviceInfo(&raw mut info.header) == 0 && info.Anonymous.value & 0b10 != 0
    }
}

fn level(target: (LUID, u32)) -> Option<u32> {
    let kind = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
    let mut info = DISPLAYCONFIG_SDR_WHITE_LEVEL {
        header: header::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(kind, target),
        ..Default::default()
    };
    // SAFETY: As above.
    let read = unsafe { DisplayConfigGetDeviceInfo(&raw mut info.header) } == 0;
    read.then_some(info.SDRWhiteLevel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_should_go_as_windows_own() {
        assert_eq!(size_of::<SetWhiteLevel>(), 28);
        assert_eq!((percent(1000), percent(3500), percent(6000)), (0, 50, 100));
        assert_eq!((percent(0), percent(99_999)), (0, 100));
        for value in 0..=100 {
            assert_eq!(percent(level_of(value)), value);
        }
        assert_eq!(level_of(255), BRIGHTEST);
    }

    #[test]
    #[ignore = "moves the brightness by 0.08 nits for some seconds, and back"]
    fn native_brightness_takes_a_hundred_changes_a_second() {
        use std::time::{Duration, Instant};
        let Some(displays) = Displays::find() else {
            panic!("no display in HDR");
        };
        let display = &displays.0[0];
        let target = display.target;
        let Some(before) = level(target) else {
            panic!("no level");
        };
        let other = if before > DARKEST {
            before - 1
        } else {
            before + 1
        };
        let (mut calls, start) = (Duration::ZERO, Instant::now());
        for step in 0..500 {
            let to = if step % 2 == 0 { other } else { before };
            let call = Instant::now();
            assert!(display.show(to), "DWM refuses it");
            calls += call.elapsed();
            std::thread::sleep(Duration::from_millis(10).saturating_sub(call.elapsed()));
        }
        println!("{:?} a call, 500 in {:?}", calls / 500, start.elapsed());
        set_level(target, before, true);
        assert_eq!(level(target), Some(before), "as it was");
    }

    #[test]
    #[ignore = "reads the displays of whoever runs it; changes nothing"]
    fn native_displays_tell_their_brightness() {
        let start = std::time::Instant::now();
        let displays = Displays::find();
        println!(
            "{displays:?}, {:?} %, in {:?}",
            displays.as_ref().and_then(Displays::percent),
            start.elapsed()
        );
    }
}
