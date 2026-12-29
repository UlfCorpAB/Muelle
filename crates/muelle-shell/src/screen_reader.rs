//! Whether a screen reader is running. Windows' own switch for it
//! (`SPI_GETSCREENREADER`) is set by programs that may never put it back.
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::CloseHandle,
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    },
};

/// Narrator, NVDA, JAWS, Fusion and ZoomText, SuperNova, Window-Eyes, System
/// Access, ZDSR and Sense Reader.
const PROGRAMS: [&str; 13] = [
    "narrator.exe",
    "nvda.exe",
    "jfw.exe",
    "fusion.exe",
    "zoomtext.exe",
    "zt.exe",
    "snova.exe",
    "supernova.exe",
    "wineyes.exe",
    "sa.exe",
    "zdsr.exe",
    "zdsrmain.exe",
    "sensereader.exe",
];

fn is_one(program: &str) -> bool {
    PROGRAMS
        .iter()
        .any(|name| program.eq_ignore_ascii_case(name))
}

/// How long an answer holds.
const HOLDS: Duration = Duration::from_secs(2);
static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// Looks through the programs running, unless it did so just before: that
/// takes some eight milliseconds, which a menu should not wait for.
#[must_use]
pub fn runs() -> bool {
    let mut last = LAST.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((_, runs)) = last.filter(|(asked, _)| asked.elapsed() < HOLDS) {
        return runs;
    }
    let runs = look();
    *last = Some((Instant::now(), runs));
    runs
}

fn look() -> bool {
    // SAFETY: The snapshot is closed below, and the entry has its size set.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            // Better a plain menu than one that cannot be read.
            return true;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        let mut found = false;
        while more && !found {
            let end = entry.szExeFile.iter().position(|&unit| unit == 0);
            let name = &entry.szExeFile[..end.unwrap_or(entry.szExeFile.len())];
            found = is_one(&String::from_utf16_lossy(name));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readers_should_be_known_however_their_name_is_written() {
        assert!(is_one("Narrator.exe"));
        assert!(is_one("nvda.exe"));
        assert!(!is_one("explorer.exe"));
        assert!(!is_one("nvda_service.exe"));
    }

    #[test]
    #[ignore = "Looks at the programs running on this PC"]
    fn native_looking_for_one_should_be_quick() {
        let took = || {
            let started = Instant::now();
            (runs(), started.elapsed())
        };
        let (first, again) = (took(), took());
        println!("{first:?}, then {again:?}");
        assert!(first.1.as_millis() < 30 && again.1.as_micros() < 200);
    }
}
