use super::*;
use std::time::{Duration, Instant};
use windows::Win32::{
    System::SystemInformation::GetTickCount,
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO, VK_F23, VK_F24},
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, HWND_MESSAGE,
            PM_REMOVE, SW_HIDE, SW_SHOWNOACTIVATE, SetForegroundWindow, ShowWindow,
            WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};
use windows::core::w;

const HEARD: u32 = WM_APP + 1;

struct Listener(HWND);

impl Listener {
    fn new() -> Result<Self> {
        // SAFETY: A window of our own that is never shown.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("Static"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .map(Self)
    }

    /// How often it was told, in a third of a second.
    fn heard(&self) -> usize {
        let until = Instant::now() + Duration::from_millis(330);
        let mut heard = 0;
        while Instant::now() < until {
            let mut msg = MSG::default();
            // SAFETY: This thread's own queue.
            while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                heard += usize::from(msg.message == HEARD);
                // SAFETY: As it came.
                unsafe { DispatchMessageW(&raw const msg) };
            }
            thread::sleep(Duration::from_millis(5));
        }
        heard
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: Our own window.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// As if by a keyboard: not marked as ours.
fn strokes(keys: &[(VIRTUAL_KEY, bool)]) {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(key, down)| {
            let flags = if down {
                KEYBD_EVENT_FLAGS(0)
            } else {
                KEYEVENTF_KEYUP
            };
            let mut input = press(key, 0, flags);
            input.Anonymous.ki.dwExtraInfo = 0;
            input
        })
        .collect();
    // SAFETY: The array lives through the call.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

/// F24 stands in for the Windows key: no keyboard here has it.
#[test]
#[ignore = "presses F23 and F24 on this PC for a second"]
fn native_hook_should_tell_a_key_pressed_alone_from_a_shortcut() -> Result<()> {
    let listener = Listener::new()?;
    let watch = WinKey::watching([VK_F24, VK_F24], listener.0.0 as isize, HEARD)?;
    let alone = [(VK_F24, true), (VK_F24, false)];
    strokes(&alone);
    assert_eq!(listener.heard(), 1, "pressed alone");
    strokes(&[
        (VK_F24, true),
        (VK_F23, true),
        (VK_F23, false),
        (VK_F24, false),
    ]);
    assert_eq!(listener.heard(), 0, "a shortcut");
    strokes(&alone);
    strokes(&alone);
    assert_eq!(listener.heard(), 2, "twice in a row");
    drop(watch);
    strokes(&alone);
    assert_eq!(listener.heard(), 0, "no longer watched");
    Ok(())
}

/// Another program's key press, as the keyboard's own are to the dock.
#[test]
#[ignore = "only for the test below"]
fn press_f24_for_another_program() {
    if std::env::var_os("MUELLE_PRESS_F24").is_some() {
        strokes(&[(VK_F24, true), (VK_F24, false)]);
    }
}

/// A window past the edge of the displays has the keyboard for a moment, and
/// gives it back.
#[test]
#[ignore = "takes the keyboard for a moment; needs a PC idle for ten seconds"]
fn native_key_should_let_a_window_take_the_keyboard() -> Result<()> {
    let given_up = Instant::now() + Duration::from_secs(3600);
    while idle_for() < Duration::from_secs(10) {
        assert!(Instant::now() < given_up, "somebody is at the PC");
        thread::sleep(Duration::from_millis(500));
    }
    // SAFETY: A window of our own, given back below; the rest reads or
    // returns the keyboard.
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("Static"),
            None,
            WS_POPUP,
            20_000,
            100,
            4,
            4,
            None,
            None,
            None,
            None,
        )?;
        let listener = Listener::new()?;
        let _watch = WinKey::watching([VK_F24, VK_F24], listener.0.0 as isize, HEARD)?;
        let mut taken = Vec::new();
        for _ in 0..5 {
            let before = GetForegroundWindow();
            std::process::Command::new(std::env::current_exe().map_err(Error::from)?)
                .args([
                    "win_key::tests::press_f24_for_another_program",
                    "--exact",
                    "--ignored",
                ])
                .env("MUELLE_PRESS_F24", "1")
                .stdout(std::process::Stdio::null())
                .status()
                .map_err(Error::from)?;
            assert_eq!(listener.heard(), 1);
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            taken.push(crate::launcher::take_front(window.0 as isize));
            let _ = SetForegroundWindow(before);
            let _ = ShowWindow(window, SW_HIDE);
        }
        let _ = DestroyWindow(window);
        assert!(taken.iter().all(|taken| *taken), "{taken:?}");
    }
    Ok(())
}

fn idle_for() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: The result lives through the call.
    unsafe {
        let _ = GetLastInputInfo(&raw mut last);
        Duration::from_millis(u64::from(GetTickCount().wrapping_sub(last.dwTime)))
    }
}

/// Whether Windows' own Start (or Search) is on screen.
fn start_is_open() -> bool {
    crate::start_menu::panels()
        .iter()
        .any(|window| crate::tracker::is_on_screen(window.0 as isize))
}

/// The real key, once, and only while nobody is at the PC.
#[test]
#[ignore = "presses the Windows key; needs MUELLE_PRESS_WIN=1 and an idle PC"]
fn native_windows_key_should_not_open_windows_start() -> Result<()> {
    if std::env::var_os("MUELLE_PRESS_WIN").is_none() {
        return Ok(());
    }
    let given_up = Instant::now() + Duration::from_secs(3600);
    let away = Duration::from_secs(45);
    while idle_for() < away {
        assert!(Instant::now() < given_up, "somebody is at the PC");
        thread::sleep(Duration::from_secs(2));
    }
    assert!(!start_is_open());
    let listener = Listener::new()?;
    let _watch = WinKey::start(listener.0.0 as isize, HEARD)?;
    strokes(&[(VK_LWIN, true), (VK_LWIN, false)]);
    let mut opened = false;
    let mut heard = 0;
    for _ in 0..4 {
        heard += listener.heard();
        opened |= start_is_open();
    }
    println!("told {heard} times, Windows' Start opened: {opened}");
    if opened {
        strokes(&[(VK_LWIN, true), (VK_LWIN, false)]);
    }
    assert!(heard == 1 && !opened);
    Ok(())
}
