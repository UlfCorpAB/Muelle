//! The sign-in on disk, encrypted for this Windows user (DPAPI): another
//! user of the PC, or the file copied elsewhere, cannot read it.

use crate::Error;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    },
    core::w,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Session {
    pub access: String,
    pub refresh: String,
    /// Seconds since 1970 when `access` runs out.
    pub expires: u64,
    /// Spotify refused to renew it.
    #[serde(default)]
    pub expired: bool,
}

fn path() -> Result<PathBuf, Error> {
    env::var_os("LOCALAPPDATA")
        .map(|folder| PathBuf::from(folder).join("Muelle").join("spotify.bin"))
        .ok_or_else(|| Error::Storage("sin LOCALAPPDATA".into()))
}

pub(crate) fn load() -> Result<Option<Session>, Error> {
    load_from(&path()?)
}

pub(crate) fn save(session: &Session) -> Result<(), Error> {
    save_to(&path()?, session)
}

pub(crate) fn forget() -> Result<(), Error> {
    match fs::remove_file(path()?) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(storage(&error)),
        _ => Ok(()),
    }
}

fn storage(error: &std::io::Error) -> Error {
    Error::Storage(error.kind().to_string())
}

fn load_from(path: &Path) -> Result<Option<Session>, Error> {
    let sealed = match fs::read(path) {
        Ok(sealed) => sealed,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(storage(&error)),
    };
    let plain = unprotect(&sealed)?;
    serde_json::from_slice(&plain)
        .map(Some)
        .map_err(|_| Error::Storage("ilegible".into()))
}

fn save_to(path: &Path, session: &Session) -> Result<(), Error> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| storage(&error))?;
    }
    let plain = serde_json::to_vec(session).map_err(|_| Error::Storage("json".into()))?;
    let sealed = protect(&plain)?;
    // Whole or not at all: a half-written file would read as disconnected.
    let partial = path.with_extension("tmp");
    fs::write(&partial, sealed).map_err(|error| storage(&error))?;
    fs::rename(&partial, path).map_err(|error| storage(&error))
}

fn protect(plain: &[u8]) -> Result<Vec<u8>, Error> {
    let input = blob(plain)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` points into `plain`, alive for the call; the output is
    // allocated by Windows and freed in `take`.
    unsafe {
        CryptProtectData(
            &input,
            w!("Muelle Spotify"),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|error| Error::Storage(error.message()))?;
        Ok(take(output))
    }
}

fn unprotect(sealed: &[u8]) -> Result<Vec<u8>, Error> {
    let input = blob(sealed)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: As in `protect`.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|error| Error::Storage(error.message()))?;
        Ok(take(output))
    }
}

fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, Error> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len())
            .map_err(|_| Error::Storage("demasiado grande".into()))?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Copies and frees a buffer Windows allocated.
///
/// # Safety
/// `blob` must come from a successful `CryptProtectData`/`CryptUnprotectData`.
unsafe fn take(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if blob.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: Windows allocated `cbData` bytes at `pbData`, freed once here.
    unsafe {
        let bytes = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(blob.pbData.cast())));
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_is_stored_encrypted_and_read_back() -> Result<(), Error> {
        let folder = env::temp_dir().join(format!("muelle-spotify-{}", std::process::id()));
        let path = folder.join("spotify.bin");
        assert_eq!(load_from(&path)?, None);
        let session = Session {
            access: "access-token-123".into(),
            refresh: "refresh-token-456".into(),
            expires: 42,
            expired: false,
        };
        save_to(&path, &session)?;
        let sealed = fs::read(&path).map_err(|error| storage(&error))?;
        assert!(!String::from_utf8_lossy(&sealed).contains("refresh-token-456"));
        assert_eq!(load_from(&path)?, Some(session));
        // Something else in its place reads as an error, not a session.
        fs::write(&path, b"{\"access\":\"x\"}").map_err(|error| storage(&error))?;
        assert!(load_from(&path).is_err());
        let _ = fs::remove_dir_all(&folder);
        Ok(())
    }
}
