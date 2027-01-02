//! How other Muelle processes talk to the running dock.

use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{
            FindWindowW, PostMessageW, RegisterWindowMessageW, SPI_SETDESKWALLPAPER,
            WM_SETTINGCHANGE,
        },
    },
    core::{PCWSTR, w},
};

pub const DOCK_WINDOW_CLASS: PCWSTR = w!("MuelleWindow");
/// Name of the registered window message meaning "the configuration file changed".
pub const CONFIG_CHANGED: PCWSTR = w!("Muelle.ConfigChanged");
/// Name of the registered window message with the looks of the lock-screen clock
/// while one of its sliders is on the move: see [`ClockLooks`].
pub const CLOCK_LOOKS: PCWSTR = w!("Muelle.ClockLooks");
/// A direct selection in Settings requests a finite preview after reloading.
pub const PREVIEW_MASCOT: usize = 1;
/// `true` if a dock is running in this session.
#[must_use]
pub fn is_running() -> bool {
    // SAFETY: Read-only window lookup.
    unsafe { FindWindowW(DOCK_WINDOW_CLASS, None).is_ok() }
}

/// Tells the dock, if it is running, to reload its configuration. A window
/// message instead of a file watcher: the dock spends nothing while idle.
pub fn notify_config_changed() {
    notify_config_changed_with_preview(false);
}

/// Like `notify_config_changed`, with an explicit selection preview. No
/// character or pointer crosses processes; the saved config stays authoritative.
pub fn notify_config_changed_with_preview(preview_mascot: bool) {
    // SAFETY: Looks up a window and posts a message without associated data.
    unsafe {
        if let Ok(dock) = FindWindowW(DOCK_WINDOW_CLASS, None) {
            let message = RegisterWindowMessageW(CONFIG_CHANGED);
            let _ = PostMessageW(
                Some(dock),
                message,
                WPARAM(if preview_mascot { PREVIEW_MASCOT } else { 0 }),
                LPARAM(0),
            );
        }
    }
}

/// How thick and how translucent the lock-screen clock's numerals are, 0 to 100
/// each; what is `None` stays as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClockLooks {
    pub weight: Option<u8>,
    pub translucency: Option<u8>,
}

impl ClockLooks {
    const SAME: usize = 0xFF;

    /// Both of them, in what a window message can carry.
    #[must_use]
    pub fn pack(self) -> usize {
        let byte = |value: Option<u8>| value.map_or(Self::SAME, |value| value.min(100).into());
        byte(self.weight) | byte(self.translucency) << 8
    }

    #[must_use]
    pub fn unpack(packed: usize) -> Self {
        let value = |byte: usize| {
            let byte = byte & 0xFF;
            (byte != Self::SAME).then_some(byte.min(100) as u8)
        };
        Self {
            weight: value(packed),
            translucency: value(packed >> 8),
        }
    }

    /// These, and then those of `newer`.
    #[must_use]
    pub fn then(self, newer: Self) -> Self {
        Self {
            weight: newer.weight.or(self.weight),
            translucency: newer.translucency.or(self.translucency),
        }
    }
}

/// Shows the looks of the clock right away, for a slider on the move: nothing is
/// read, and only the clock is drawn again. They still have to be saved.
pub fn show_clock_looks(looks: ClockLooks) {
    // SAFETY: Looks up a window and posts a message without associated data.
    unsafe {
        if let Ok(dock) = FindWindowW(DOCK_WINDOW_CLASS, None) {
            let message = RegisterWindowMessageW(CLOCK_LOOKS);
            let _ = PostMessageW(Some(dock), message, WPARAM(looks.pack()), LPARAM(0));
        }
    }
}

/// Refreshes Muelle's backdrop after a successful wallpaper change. Posting
/// only to our window neither waits for nor wakes unrelated applications.
pub fn notify_wallpaper_changed() {
    // SAFETY: No pointers or borrowed data cross the process boundary.
    unsafe {
        if let Ok(dock) = FindWindowW(DOCK_WINDOW_CLASS, None) {
            let _ = PostMessageW(
                Some(dock),
                WM_SETTINGCHANGE,
                WPARAM(SPI_SETDESKWALLPAPER.0 as usize),
                LPARAM(0),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ClockLooks;

    #[test]
    fn looks_should_arrive_as_they_were_sent() {
        for (weight, translucency) in [
            (None, None),
            (Some(0), None),
            (None, Some(100)),
            (Some(58), Some(55)),
        ] {
            let looks = ClockLooks {
                weight,
                translucency,
            };
            assert_eq!(ClockLooks::unpack(looks.pack()), looks);
        }
        let past = ClockLooks::unpack(0x00FE);
        assert_eq!((past.weight, past.translucency), (Some(100), Some(0)));
    }

    #[test]
    fn newer_looks_should_win_and_keep_what_they_do_not_say() {
        let thick = ClockLooks {
            weight: Some(80),
            translucency: None,
        };
        let clear = ClockLooks {
            weight: None,
            translucency: Some(70),
        };
        let both = ClockLooks {
            weight: Some(80),
            translucency: Some(70),
        };
        assert_eq!(thick.then(clear), both);
        let thin = ClockLooks {
            weight: Some(10),
            ..both
        };
        assert_eq!(both.then(thin), thin);
    }
}
