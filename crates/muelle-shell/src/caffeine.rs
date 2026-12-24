//! Caffeine: keeps the computer and its displays awake while it is on, and
//! the user available in chat apps (see `presence`).
//!
//! It asks Windows itself with a power request, as video players do. Windows
//! lists it with its reason in `powercfg /requests`, and drops it if Muelle
//! ends in any way.

mod presence;

pub use presence::idle;

use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            Power::{
                POWER_REQUEST_TYPE, PowerClearRequest, PowerCreateRequest,
                PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest,
            },
            SystemServices::POWER_REQUEST_CONTEXT_VERSION,
            Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
        },
    },
    core::{PWSTR, Result, w},
};

/// The display stays on, and the computer does not go to sleep.
const KEPT: [POWER_REQUEST_TYPE; 2] = [PowerRequestDisplayRequired, PowerRequestSystemRequired];

struct Request(HANDLE);

// SAFETY: A power request belongs to the process: any thread may use it.
unsafe impl Send for Request {}

impl Request {
    fn new() -> Result<Self> {
        let reason = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(w!("Muelle: Caffeine").as_ptr().cast_mut()),
            },
        };
        // SAFETY: Windows copies the reason, a constant it does not change.
        let request = Self(unsafe { PowerCreateRequest(&raw const reason)? });
        for kept in KEPT {
            // SAFETY: Our own live request; dropped if one is refused.
            unsafe { PowerSetRequest(request.0, kept)? };
        }
        Ok(request)
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // SAFETY: Our own request, closed once. Clearing what was not set
        // has no effect.
        unsafe {
            for kept in KEPT {
                let _ = PowerClearRequest(self.0, kept);
            }
            let _ = CloseHandle(self.0);
        }
    }
}

/// How long it was turned on for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    pub lasts: Duration,
    /// The hour and minute it was asked to last until, if it was that.
    pub until: Option<(u32, u32)>,
}

struct On {
    _request: Request,
    /// Without it (no thread to be had) the computer still stays awake.
    _presence: Option<presence::Presence>,
    /// For how long it was turned on, and since when; without it, until it
    /// is turned off.
    time: Option<(Time, Instant)>,
}

static ON: Mutex<Option<On>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<On>> {
    ON.lock().unwrap_or_else(PoisonError::into_inner)
}

#[must_use]
pub fn is_on() -> bool {
    state().is_some()
}

/// Turns it on until it is turned off, or off. If Windows refuses, it stays
/// off.
pub fn set(on: bool) -> Result<()> {
    if on {
        return keep(None);
    }
    *state() = None;
    Ok(())
}

/// Turns it on for a time that starts now, or until it is turned off. The
/// caller has the timer: see `left`.
pub fn keep(time: Option<Time>) -> Result<()> {
    let mut state = state();
    let time = time.map(|time| (time, Instant::now()));
    match &mut *state {
        Some(on) => on.time = time,
        None => {
            *state = Some(On {
                _request: Request::new()?,
                _presence: presence::Presence::new()
                    .inspect_err(|error| crate::log::line(&format!("cafeína: {error}")))
                    .ok(),
                time,
            });
        }
    }
    Ok(())
}

/// The time it was turned on for, if it is on for a time.
#[must_use]
pub fn time() -> Option<Time> {
    state().as_ref()?.time.map(|(time, _)| time)
}

/// What is left of that time: zero once it is over.
#[must_use]
pub fn left() -> Option<Duration> {
    let (time, since) = state().as_ref()?.time?;
    Some(time.lasts.saturating_sub(since.elapsed()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState};

    /// What Windows is keeping on now, for any program.
    fn kept_by_windows() -> u32 {
        let mut state = 0u32;
        // SAFETY: Writes a ULONG, as this level answers.
        let status = unsafe {
            CallNtPowerInformation(
                SystemExecutionState,
                None,
                0,
                Some((&raw mut state).cast()),
                size_of::<u32>() as u32,
            )
        };
        assert!(status.is_ok(), "{status:?}");
        state
    }

    #[test]
    fn windows_should_keep_awake_only_while_it_is_on() -> Result<()> {
        // ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
        const AWAKE: u32 = 3;
        assert!(!is_on());
        let before = kept_by_windows() & AWAKE;
        for _ in 0..2 {
            set(true)?;
            set(true)?;
            assert!(is_on());
            assert_eq!(kept_by_windows() & AWAKE, AWAKE);
            set(false)?;
            set(false)?;
            assert!(!is_on());
            // Something else may have been keeping it awake all along.
            assert_eq!(kept_by_windows() & AWAKE, before);
        }

        // For a time: chosen again it starts over, and turning it on
        // without one forgets it.
        let hour = Duration::from_secs(3600);
        let lasting = |lasts| {
            Some(Time {
                lasts,
                until: Some((23, 30)),
            })
        };
        keep(lasting(hour))?;
        assert_eq!(time(), lasting(hour));
        assert!(left().is_some_and(|left| left <= hour && left > hour / 2));
        assert_eq!(kept_by_windows() & AWAKE, AWAKE);
        keep(lasting(Duration::ZERO))?;
        assert_eq!(left(), Some(Duration::ZERO));
        assert!(is_on(), "only its timer turns it off");
        keep(None)?;
        assert!(is_on() && time().is_none() && left().is_none());
        keep(lasting(hour))?;
        set(false)?;
        assert!(!is_on() && time().is_none() && left().is_none());
        assert_eq!(kept_by_windows() & AWAKE, before);
        Ok(())
    }
}
