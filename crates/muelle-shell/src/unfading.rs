//! Windows fades its menus in, and a chosen row out. All programs share one
//! surface for that, and it does not survive having a menu taken away in the
//! middle of it: from then on every fading menu in the session came up blank
//! white (seen 2026-12-29; only signing out makes a new one). So whoever
//! touches another program's menu holds one of these from before it opens
//! until it is gone.
use std::sync::Mutex;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETMENUANIMATION, SPI_GETSELECTIONFADE, SPI_SETMENUANIMATION, SPI_SETSELECTIONFADE,
    SYSTEM_PARAMETERS_INFO_ACTION, SystemParametersInfoW,
};
use windows::core::BOOL;

const EFFECTS: [(SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_ACTION); 2] = [
    (SPI_GETMENUANIMATION, SPI_SETMENUANIMATION),
    (SPI_GETSELECTIONFADE, SPI_SETSELECTIONFADE),
];

/// How many need it, and which effects were on before the first.
static HELD: Mutex<(usize, [bool; 2])> = Mutex::new((0, [false; 2]));

/// No menu fades for as long as this lives. For this session only: nothing
/// is saved, and Windows' settings keep what the user chose.
pub struct Unfading(());

fn is_on(effect: SYSTEM_PARAMETERS_INFO_ACTION) -> bool {
    let mut on = BOOL(0);
    // SAFETY: A valid output of the size it takes.
    let read =
        unsafe { SystemParametersInfoW(effect, 0, Some((&raw mut on).cast()), Default::default()) };
    read.is_ok() && on.as_bool()
}

fn turn(effect: SYSTEM_PARAMETERS_INFO_ACTION, on: bool) {
    // SAFETY: These take the value itself in place of a pointer.
    let _ = unsafe {
        SystemParametersInfoW(
            effect,
            0,
            Some(usize::from(on) as *mut _),
            Default::default(),
        )
    };
}

impl Unfading {
    #[must_use]
    pub fn hold() -> Self {
        let mut held = HELD.lock().unwrap_or_else(|error| error.into_inner());
        if held.0 == 0 {
            held.1 = EFFECTS.map(|(get, _)| is_on(get));
            for ((_, set), _) in EFFECTS.iter().zip(held.1).filter(|(_, on)| *on) {
                turn(*set, false);
            }
        }
        held.0 += 1;
        Self(())
    }
}

impl Drop for Unfading {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap_or_else(|error| error.into_inner());
        held.0 -= 1;
        if held.0 == 0 {
            for ((_, set), _) in EFFECTS.iter().zip(held.1).filter(|(_, on)| *on) {
                turn(*set, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "turns this PC's menu fade off for a moment, and on again"]
    fn native_menus_should_fade_again_afterwards() {
        let now = || EFFECTS.map(|(get, _)| is_on(get));
        let before = now();
        let started = std::time::Instant::now();
        let first = Unfading::hold();
        println!("off in {:?}", started.elapsed());
        assert_eq!(now(), [false; 2]);
        let second = Unfading::hold();
        drop(first);
        assert_eq!(now(), [false; 2], "somebody still needs it");
        drop(second);
        assert_eq!(now(), before);
    }
}
