//! The icon of a game that its launcher starts by an address
//! (`steam://rungameid/...`): the address has none, but the shortcut that the
//! launcher put in the Start menu names a file.
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// How deep the Start menu's folders are read.
const DEPTH: usize = 6;

/// The file and the index of the icon in it.
#[must_use]
pub fn icon_of(address: &str) -> Option<(String, i32)> {
    ["ProgramData", "APPDATA"]
        .into_iter()
        .filter_map(env::var_os)
        .find_map(|root| {
            let folder = PathBuf::from(root).join("Microsoft\\Windows\\Start Menu");
            find(&folder, address, DEPTH)
        })
}

fn find(folder: &Path, address: &str, depth: usize) -> Option<(String, i32)> {
    fs::read_dir(folder).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            return find(&path, address, depth.checked_sub(1)?);
        }
        if !path.extension()?.eq_ignore_ascii_case("url") {
            return None;
        }
        let shortcut = fs::read(&path).ok()?;
        icon_in(&String::from_utf8_lossy(&shortcut), address)
            .filter(|(file, _)| Path::new(file).is_file())
    })
}

/// The icon that a shortcut names, if it is a shortcut to `address`.
fn icon_in(shortcut: &str, address: &str) -> Option<(String, i32)> {
    let value = |name: &str| {
        shortcut.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    if !value("URL")?.eq_ignore_ascii_case(address) {
        return None;
    }
    let file = value("IconFile").filter(|file| !file.is_empty())?;
    let index = value("IconIndex").and_then(|index| index.parse().ok());
    Some((file.to_owned(), index.unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORTCUT: &str = "[InternetShortcut]\r\nIDList=\r\nIconIndex=2\r\n\
        URL=steam://rungameid/12\r\nIconFile=C:\\Games\\paper=1.ico\r\n";

    #[test]
    fn a_game_should_have_the_icon_its_shortcut_names() {
        let icon = Some((r"C:\Games\paper=1.ico".to_owned(), 2));
        assert_eq!(icon_in(SHORTCUT, "steam://rungameid/12"), icon);
        assert_eq!(icon_in(SHORTCUT, "steam://rungameid/1"), None);
        let without = SHORTCUT.replace("IconFile=C:\\Games\\paper=1.ico", "IconFile=");
        assert_eq!(icon_in(&without, "steam://rungameid/12"), None);
    }
}
