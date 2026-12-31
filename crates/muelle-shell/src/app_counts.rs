//! How often Windows has seen each app opened from its Start, the taskbar and
//! the desktop (Explorer's `UserAssist`). It is undocumented, and only a
//! start: Muelle counts for itself from then on.

use std::path::PathBuf;

use windows::{
    Win32::{
        Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS},
        System::{
            Com::{CLSIDFromString, CoTaskMemFree},
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegEnumValueW,
                RegOpenKeyExW,
            },
        },
        UI::Shell::{KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath},
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

/// Programs, and shortcuts to them.
const KEYS: [PCWSTR; 2] = [
    w!(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count"
    ),
    w!(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}\Count"
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Count {
    /// In lower case: a program's or a shortcut's path, or an app's identity.
    pub what: String,
    pub times: u32,
    /// The last time, in seconds since 1970.
    pub at: u64,
}

#[must_use]
pub fn read() -> Vec<Count> {
    KEYS.iter().flat_map(|key| counts(*key)).collect()
}

fn counts(path: PCWSTR) -> Vec<Count> {
    let mut found = Vec::new();
    let mut key = HKEY::default();
    // SAFETY: Read-only calls with buffers of the sizes given; the key is
    // closed at the end.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, path, None, KEY_READ, &raw mut key) != ERROR_SUCCESS {
            return found;
        }
        for index in 0..20_000 {
            let mut name = [0u16; 1024];
            let mut length = name.len() as u32;
            let mut kind = REG_VALUE_TYPE::default().0;
            let mut data = [0u8; 128];
            let mut size = data.len() as u32;
            let result = RegEnumValueW(
                key,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &raw mut length,
                None,
                Some(&raw mut kind),
                Some(data.as_mut_ptr()),
                Some(&raw mut size),
            );
            match result {
                ERROR_SUCCESS => {}
                // One of another kind, which is far longer.
                ERROR_MORE_DATA => continue,
                _ => break,
            }
            let name = String::from_utf16_lossy(&name[..length as usize]);
            if let Some((times, at)) = parse(&data[..size as usize]) {
                let what = in_full(&turned(&name)).to_lowercase();
                found.push(Count { what, times, at });
            }
        }
        let _ = RegCloseKey(key);
    }
    found
}

/// The names are written with each letter 13 places on.
fn turned(name: &str) -> String {
    let turn = |sign: char, first: u8| (first + (sign as u8 - first + 13) % 26) as char;
    name.chars()
        .map(|sign| match sign {
            'a'..='z' => turn(sign, b'a'),
            'A'..='Z' => turn(sign, b'A'),
            sign => sign,
        })
        .collect()
}

/// How often and when last, of an entry as Windows writes it since 7.
fn parse(data: &[u8]) -> Option<(u32, u64)> {
    const SINCE_1601: u64 = 11_644_473_600;
    let times = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?);
    let at = u64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    let at = (at / 10_000_000).checked_sub(SINCE_1601)?;
    (data.len() == 72 && times > 0).then_some((times, at))
}

/// `{7C5A40EF-...}\Steam\steam.exe`, with the folder that the first part is.
fn in_full(name: &str) -> String {
    folder_of(name).map_or_else(
        || name.to_owned(),
        |(folder, rest)| folder.join(rest).to_string_lossy().into_owned(),
    )
}

fn folder_of(name: &str) -> Option<(PathBuf, &str)> {
    let (id, rest) = name.split_once('\\')?;
    if !id.starts_with('{') {
        return None;
    }
    // SAFETY: The strings live through the calls; the path is freed here.
    unsafe {
        let id = CLSIDFromString(&HSTRING::from(id)).ok()?;
        let path = SHGetKnownFolderPath(&raw const id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let folder = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        Some((PathBuf::from(folder?), rest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_should_be_turned_back() {
        assert_eq!(turned("Fgrnz.rkr {1NP1}"), "Steam.exe {1AC1}");
    }

    #[test]
    fn an_entry_should_give_its_count_and_time() {
        let mut data = [0u8; 72];
        data[4..8].copy_from_slice(&7u32.to_le_bytes());
        data[60..68].copy_from_slice(&((11_644_473_600 + 1_000) * 10_000_000u64).to_le_bytes());
        assert_eq!(parse(&data), Some((7, 1_000)));
        assert_eq!(parse(&data[..68]), None, "another kind of entry");
        data[4] = 0;
        assert_eq!(parse(&data), None, "never opened");
        assert_eq!(parse(&[0; 72]), None);
    }

    #[test]
    fn a_folder_should_be_written_out() {
        let program = in_full(r"{6D809377-6AF0-444B-8957-A3773F02200E}\App\app.exe");
        assert!(
            program
                .to_lowercase()
                .ends_with(r":\program files\app\app.exe")
        );
        assert_eq!(in_full("Some.App_1!App"), "Some.App_1!App");
        assert_eq!(in_full(r"C:\App\app.exe"), r"C:\App\app.exe");
    }

    #[test]
    #[ignore = "reads what has been opened on this PC; prints only how many"]
    fn native_counts_of_this_pc() {
        let counts = read();
        let programs = counts.iter().filter(|one| one.what.ends_with(".exe"));
        println!("{} counted, {} programs", counts.len(), programs.count());
        assert!(!counts.is_empty());
    }
}
