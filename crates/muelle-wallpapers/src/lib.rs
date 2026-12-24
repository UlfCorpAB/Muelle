//! The wallpapers of the gallery: downloaded on demand, checked, cached and
//! put on the desktop. Settings applies the one chosen, and the dock the next
//! one while the slideshow is on; nothing else changes Windows' wallpaper.

mod cache;
mod catalog;

use catalog::entry;

use std::{
    env,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        },
        UI::{
            Shell::{DesktopWallpaper, IDesktopWallpaper},
            WindowsAndMessaging::{
                SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
            },
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

static APPLYING: AtomicBool = AtomicBool::new(false);

struct ApplyGuard;
impl ApplyGuard {
    fn acquire() -> Result<Self, String> {
        APPLYING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| "A wallpaper change is already in progress".into())
    }
}
impl Drop for ApplyGuard {
    fn drop(&mut self) {
        APPLYING.store(false, Ordering::Release);
    }
}

struct Apartment(bool);
impl Apartment {
    fn new() -> Result<Self, String> {
        let status = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if status.is_err() && status != RPC_E_CHANGED_MODE {
            return Err(status.to_string());
        }
        Ok(Self(status.is_ok()))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct Text(PWSTR);
impl Drop for Text {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.0.cast())) };
    }
}

fn with_desktop<T>(
    action: impl FnOnce(&IDesktopWallpaper) -> Result<T, String>,
) -> Result<T, String> {
    let _apartment = Apartment::new()?;
    // The interface is released before its apartment, on this same worker.
    let desktop: IDesktopWallpaper =
        unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
            .map_err(|error| error.to_string())?;
    action(&desktop)
}

fn cache_dir() -> Result<PathBuf, String> {
    env::var_os("LOCALAPPDATA")
        .map(|root| PathBuf::from(root).join("Muelle").join("Wallpapers"))
        .ok_or_else(|| "The local application data folder is unavailable".into())
}

/// The number in the name of a gallery file, also of one the gallery no longer
/// has: its file stays in the cache, and may be the wallpaper in use.
fn number_of(root: &Path, current: &Path) -> Option<u8> {
    let name = current.file_name()?.to_str()?.to_ascii_lowercase();
    let id = name
        .strip_prefix("desktop-")?
        .strip_suffix(".jpg")?
        .parse()
        .ok()?;
    root.join(catalog::file_name(id))
        .to_string_lossy()
        .eq_ignore_ascii_case(&current.to_string_lossy())
        .then_some(id)
}

fn selected_path(root: &Path, current: &Path) -> Option<u8> {
    number_of(root, current).filter(|id| entry(*id).is_ok())
}

/// The file Windows has as wallpaper; none when each display has its own.
fn current_path() -> Result<Option<PathBuf>, String> {
    with_desktop(|desktop| {
        let text = Text(
            unsafe { desktop.GetWallpaper(PCWSTR::null()) }.map_err(|error| error.to_string())?,
        );
        if text.0.is_null() {
            return Ok(None);
        }
        let path = unsafe { text.0.to_string() }.map_err(|error| error.to_string())?;
        Ok((!path.is_empty()).then(|| path.into()))
    })
}

/// The wallpaper Windows last set, whatever it is. Quick, unlike the rest:
/// enough to notice a change.
#[must_use]
pub fn in_use() -> Option<PathBuf> {
    let mut path = [0u16; 260];
    // SAFETY: The buffer is as long as said, and Windows ends it with a NUL.
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            Some(path.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    let length = path.iter().position(|unit| *unit == 0)?;
    (length > 0).then(|| String::from_utf16_lossy(&path[..length]).into())
}

/// The gallery's wallpaper in use, if it is one of them. Reads from the disk
/// and the shell: not for a thread that draws.
pub fn selection() -> Result<Option<u8>, String> {
    let root = cache_dir()?;
    Ok(current_path()?.and_then(|path| selected_path(&root, &path)))
}

fn apply_at(
    id: u8,
    root: &Path,
    fetch: impl FnOnce(&catalog::Wallpaper, &mut std::fs::File) -> Result<(), String>,
    set: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let asset = entry(id)?;
    let path = cache::materialize(asset, root, fetch)?;
    set(&path)
}

/// Puts an image on every display.
fn set_desktop(path: &Path) -> Result<(), String> {
    let path = HSTRING::from(path.as_os_str());
    // One image goes to the entire desktop. Use the persisted system setting
    // and its normal shell notification: SetWallpaper(NULL) can return while
    // DWM still samples the old wallpaper.
    // SAFETY: SPI_SETDESKWALLPAPER reads the live, NUL-terminated path; the
    // Win32 signature uses PVOID but does not modify that string.
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(path.as_ptr().cast_mut().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|error| error.to_string())?;
    // The compositor's material keys do not include the wallpaper. Notify
    // only after the system operation, rather than waiting for a later
    // theme/colorization broadcast (which need not happen).
    muelle_shell::dock_link::notify_wallpaper_changed();
    Ok(())
}

/// Puts a wallpaper of the gallery on the desktop. Only accepts a catalog ID,
/// never a URL, caller-supplied path or executable. May download it, and the
/// shell's notification waits for every app: never on a thread with windows.
pub fn apply(id: u8) -> Result<(), String> {
    entry(id)?;
    let _guard = ApplyGuard::acquire()?;
    apply_at(id, &cache_dir()?, cache::download, set_desktop)
}

/// The gallery in the slideshow's order: what comes after `current`, all the
/// way round to it, but not itself. From the beginning with a wallpaper that
/// is not from the gallery.
fn following(ids: &[u8], current: Option<u8>) -> Vec<u8> {
    let start = current.map_or(0, |current| ids.partition_point(|id| *id <= current));
    ids[start..]
        .iter()
        .chain(&ids[..start])
        .copied()
        .filter(|id| Some(*id) != current)
        .collect()
}

fn advance_at(
    root: &Path,
    current: Option<&Path>,
    mut fetch: impl FnMut(&catalog::Wallpaper, &mut std::fs::File) -> Result<(), String>,
    set: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<u8, String> {
    let ids: Vec<u8> = catalog::all()?.iter().map(|asset| asset.id).collect();
    let current = current.and_then(|path| number_of(root, path));
    let mut failure = None;
    for id in following(&ids, current) {
        // One failed download is enough to know: from there on, only the
        // wallpapers that are already on this computer.
        let image = cache::materialize(entry(id)?, root, |asset, file| match &failure {
            None => fetch(asset, file),
            Some(_) => Err("offline".into()),
        });
        match image {
            Ok(path) => return set(&path).map(|()| id),
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    Err(failure.unwrap_or_else(|| "The gallery has no other wallpaper".into()))
}

/// The slideshow's step: the wallpaper after the one in use, or the next one
/// at hand without a connection. As slow as `apply`.
pub fn advance() -> Result<u8, String> {
    let _guard = ApplyGuard::acquire()?;
    let current = current_path()?;
    advance_at(
        &cache_dir()?,
        current.as_deref(),
        cache::download,
        set_desktop,
    )
}

#[cfg(test)]
mod tests;
