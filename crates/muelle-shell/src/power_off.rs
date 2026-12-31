//! Sleep, restart and shut down, as Windows' own Start does them: an app with
//! something unsaved can still hold a restart up and ask.
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_NOT_ALL_ASSIGNED, GetLastError, HANDLE, LUID},
        Security::{
            AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
            TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
        },
        System::{
            Power::SetSuspendState,
            Shutdown::{
                EWX_HYBRID_SHUTDOWN, EWX_REBOOT, EWX_RESTARTAPPS, EWX_SHUTDOWN, EXIT_WINDOWS_FLAGS,
                ExitWindowsEx, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
            },
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::{Error, Result},
};

/// On a thread of its own: it only comes back once the computer wakes up.
pub fn sleep() -> Result<()> {
    allow()?;
    let started = std::thread::Builder::new()
        .name("muelle-sleep".into())
        .spawn(|| {
            // SAFETY: Takes plain values.
            if !unsafe { SetSuspendState(false, false, false) } {
                crate::log::line(&format!("suspender: {}", Error::from_thread()));
            }
        });
    started.map(|_| ()).map_err(Into::into)
}

/// Apps that asked for it open again after a restart.
pub fn restart() -> Result<()> {
    leave(EWX_REBOOT | EWX_RESTARTAPPS)
}

/// With what makes the next start quick, where that is switched on.
pub fn shut_down() -> Result<()> {
    leave(EWX_SHUTDOWN | EWX_HYBRID_SHUTDOWN)
}

fn leave(how: EXIT_WINDOWS_FLAGS) -> Result<()> {
    allow()?;
    let why = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    // SAFETY: Takes plain values.
    unsafe { ExitWindowsEx(how, why) }
}

/// Everyone may do it, but has to say so first.
fn allow() -> Result<()> {
    // SAFETY: The token is ours and closed again; the structures live through
    // the calls.
    unsafe {
        let mut token = HANDLE::default();
        let access = TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY;
        OpenProcessToken(GetCurrentProcess(), access, &raw mut token)?;
        let mut which = LUID::default();
        let allowed = LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &raw mut which)
            .and_then(|()| {
                let mut wanted = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    ..Default::default()
                };
                wanted.Privileges[0].Luid = which;
                wanted.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
                AdjustTokenPrivileges(token, false, Some(&raw const wanted), 0, None, None)
            })
            .and_then(|()| {
                // It succeeds, too, when nothing was granted.
                if GetLastError() == ERROR_NOT_ALL_ASSIGNED {
                    Err(ERROR_NOT_ALL_ASSIGNED.into())
                } else {
                    Ok(())
                }
            });
        let _ = CloseHandle(token);
        allowed
    }
}

#[cfg(test)]
mod tests {
    /// Only the permission: nothing here may put the computer to sleep.
    #[test]
    fn this_program_should_be_allowed_to_ask() {
        assert!(super::allow().is_ok());
    }
}
