//! Keeps the user "available" while Caffeine is on.
//!
//! Teams and other chat apps show someone as away once Windows has had no key
//! or mouse input for some minutes, and a power request does not count as
//! input. So F15, a key keyboards no longer have, is let go of once in a
//! while, as the Caffeine app does.

use std::{
    sync::{
        Mutex, PoisonError,
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use windows::Win32::{
    System::SystemInformation::GetTickCount,
    UI::Input::KeyboardAndMouse::{
        GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
        LASTINPUTINFO, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput, VK_F15,
    },
};

const EVERY: Duration = Duration::from_secs(59);
/// Someone at the computer needs no help: the key is left alone.
const AT_WORK: Duration = Duration::from_secs(30);
/// Windows notes the input at once or, if it takes longer, not at all.
const NOTED: Duration = Duration::from_millis(50);

/// Lets go of F15 now and then, until dropped.
pub(super) struct Presence {
    _stop: Sender<()>,
}

impl Presence {
    pub(super) fn new() -> std::io::Result<Self> {
        Self::start(EVERY, AT_WORK)
    }

    fn start(every: Duration, at_work: Duration) -> std::io::Result<Self> {
        let (stop, stopped) = channel();
        thread::Builder::new()
            .name("caffeine".into())
            .spawn(move || {
                while stopped.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                    if idle() >= at_work {
                        press();
                    }
                }
            })?;
        Ok(Self { _stop: stop })
    }
}

/// When our last key was noted, and when the user's own input before it was,
/// in the system's milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ours {
    noted: u32,
    user: u32,
}

static OURS: Mutex<Option<Ours>> = Mutex::new(None);

/// When the user last did something, given when the last input was.
fn user_input(last: u32, ours: Option<Ours>) -> u32 {
    ours.filter(|ours| ours.noted == last)
        .map_or(last, |ours| ours.user)
}

fn last_input() -> Option<u32> {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `last` has its size set and lives for the call.
    unsafe { GetLastInputInfo(&mut last) }
        .as_bool()
        .then_some(last.dwTime)
}

fn since(moment: u32) -> Duration {
    // SAFETY: No arguments.
    let now = unsafe { GetTickCount() };
    Duration::from_millis(u64::from(now.wrapping_sub(moment)))
}

/// Sends `input` and returns when Windows noted it, if it did.
fn send(input: INPUT, before: u32) -> Option<u32> {
    // SAFETY: One complete event of the declared size.
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    let sent = Instant::now();
    loop {
        let noted = last_input().filter(|noted| *noted != before);
        if noted.is_some() || sent.elapsed() >= NOTED {
            return noted;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Lets go of F15 or, if Windows drops it (as it may for the program in
/// front), moves the mouse by nothing.
fn press() {
    // Held throughout, so that nobody takes the key for the user's meanwhile.
    let mut ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(before) = last_input() else {
        return;
    };
    let noted = send(key(), before).or_else(|| send(still_mouse(), before));
    if let Some(noted) = noted {
        let user = user_input(before, *ours);
        *ours = Some(Ours { noted, user });
    }
}

fn key() -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_F15,
                dwFlags: KEYEVENTF_KEYUP,
                ..Default::default()
            },
        },
    }
}

fn still_mouse() -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: MOUSEEVENTF_MOVE,
                ..Default::default()
            },
        },
    }
}

/// How long the user has touched neither keyboard nor mouse, leaving out
/// Caffeine's own key.
#[must_use]
pub fn idle() -> Duration {
    let ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
    last_input().map_or(Duration::ZERO, |last| since(user_input(last, *ours)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_own_key_should_not_count_as_the_user() {
        assert_eq!(user_input(100, None), 100);
        let ours = Some(Ours {
            noted: 500,
            user: 100,
        });
        assert_eq!(user_input(500, ours), 100);
        // The user came back after it.
        assert_eq!(user_input(700, ours), 700);
    }

    #[test]
    fn it_should_come_well_before_anyone_looks_away() {
        // Teams waits five minutes.
        assert!(EVERY + AT_WORK < Duration::from_secs(120));
    }

    /// Needs hands off the keyboard and mouse for a few seconds.
    #[test]
    #[ignore = "sends F15 to this computer"]
    fn native_key_resets_what_chat_apps_see_but_not_the_users_own_time() {
        let windows = || last_input().map(since).unwrap_or_default();
        let quiet = Duration::from_secs(2);
        let waited = (0..400).any(|_| {
            thread::sleep(Duration::from_millis(100));
            windows() >= quiet
        });
        assert!(waited, "someone is using the computer");
        for _ in 0..2 {
            press();
            assert!(windows() < Duration::from_secs(1));
            assert!(idle() >= quiet);
            thread::sleep(NOTED);
        }
        for input in [key, still_mouse] {
            // Past the clock tick of the one before.
            thread::sleep(NOTED);
            let before = last_input().unwrap_or_default();
            assert!(send(input(), before).is_some());
            thread::sleep(NOTED);
            press();
            println!("Windows: {:?}, the user: {:?}", windows(), idle());
            assert!(windows() < Duration::from_secs(1));
        }
    }

    /// The real thread, hurried. Needs hands off the keyboard and mouse for
    /// some seconds within its 40.
    #[test]
    #[ignore = "sends F15 to this computer"]
    fn native_thread_presses_the_key_until_it_is_dropped() -> std::io::Result<()> {
        let second = Duration::from_secs(1);
        let windows = || last_input().map(since).unwrap_or_default();
        let on = Presence::start(second, second)?;
        // Six seconds in a row without the user; from the third on, Windows
        // must never see two without input.
        let mut most = Duration::ZERO;
        let mut quiet = 0;
        let kept = (0..800).any(|_| {
            thread::sleep(Duration::from_millis(50));
            if idle() < Duration::from_millis(200) {
                (quiet, most) = (0, Duration::ZERO);
            } else {
                quiet += 1;
                if quiet > 40 {
                    most = most.max(windows());
                }
            }
            quiet >= 120
        });
        println!("kept: {kept}, Windows saw at most {most:?}");
        assert!(kept, "someone was using the computer");
        assert!(most < second * 2);
        drop(on);
        thread::sleep(second * 3);
        println!("after: Windows {:?}, the user {:?}", windows(), idle());
        assert!(windows() >= second * 2 || idle() < second * 3);
        Ok(())
    }
}
