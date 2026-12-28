//! Where Session Desk is: its pipe and its program.
use std::{
    env,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW},
    },
    core::w,
};

/// For trying Muelle out: the path of Session Desk's test copy, which has
/// made-up songs and a pipe of its own.
const TEST_COPY: &str = "MUELLE_DESK_TEST";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub pipe: &'static str,
    /// Its program, if it is installed.
    pub program: Option<PathBuf>,
}

impl Place {
    #[must_use]
    pub fn find() -> Self {
        match env::var_os(TEST_COPY).filter(|path| !path.is_empty()) {
            Some(copy) => Self {
                pipe: r"\\.\pipe\session-desk-test",
                program: Some(copy.into()),
            },
            None => Self {
                pipe: r"\\.\pipe\session-desk",
                program: installed(),
            },
        }
    }
}

fn installed() -> Option<PathBuf> {
    let usual =
        || Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join(r"Session Desk\Session Desk.exe"));
    let there = |path: &PathBuf| path.is_file();
    registered().filter(there).or_else(|| usual().filter(there))
}

/// Where its installer says it is.
fn registered() -> Option<PathBuf> {
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: The buffer and its size live through the call.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Session Desk"),
            w!("DisplayIcon"),
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if read != ERROR_SUCCESS {
        return None;
    }
    let end = value.iter().position(|unit| *unit == 0)?;
    program_in(&String::from_utf16_lossy(&value[..end]))
}

/// The path in an icon's place: `"C:\a b.exe",0`, `C:\a b.exe`.
fn program_in(icon: &str) -> Option<PathBuf> {
    let icon = icon.trim();
    let path = match icon.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => match icon.rsplit_once(',') {
            Some((path, index)) if index.trim().parse::<i32>().is_ok() => path,
            _ => icon,
        },
    };
    let path = Path::new(path);
    path.is_absolute().then(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_should_be_found_however_its_icon_is_written() {
        let expected = Some(PathBuf::from(r"C:\Some, one\Session Desk.exe"));
        for icon in [
            r"C:\Some, one\Session Desk.exe",
            r"C:\Some, one\Session Desk.exe,0",
            r#""C:\Some, one\Session Desk.exe""#,
            r#""C:\Some, one\Session Desk.exe",-3"#,
        ] {
            assert_eq!(program_in(icon), expected, "{icon}");
        }
        for icon in ["", "\"", "Session Desk.exe", ",0"] {
            assert_eq!(program_in(icon), None, "{icon}");
        }
    }
}
