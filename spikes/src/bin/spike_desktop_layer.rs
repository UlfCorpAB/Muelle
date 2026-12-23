//! Prototype: a window that lives on the desktop, above the wallpaper and its
//! icons and below every app, and is still there after Win+D.
//!
//! Usage: `spike_desktop_layer [toggle] [seconds]`. Shows three coloured
//! squares, each held on the desktop in its own way, and prints the stacking
//! order whenever it changes, refresh by refresh:
//! - A (red): no owner; put back right above the desktop when Windows says
//!   the order changed;
//! - B (green): owned by `Progman`;
//! - C (blue): owned by whichever window holds the desktop's icons.
//!
//! With `toggle` it presses Win+D after 2 s and again after 5 s.

use std::{cell::RefCell, env, time::Instant};

use windows::{
    UI::{
        Color,
        Composition::{Compositor, Desktop::DesktopWindowTarget},
    },
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Dwm::DwmFlush,
        System::{
            LibraryLoader::GetModuleHandleW,
            WinRT::{
                Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
                DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
            },
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, EVENT_OBJECT_REORDER,
                EVENT_SYSTEM_FOREGROUND, EnumWindows, FindWindowExW, GW_HWNDPREV, GWL_EXSTYLE,
                GWLP_HWNDPARENT, GetClassNameW, GetShellWindow, GetWindow, GetWindowLongW,
                HWND_TOP, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_SHOWWINDOW,
                SetWindowLongPtrW, SetWindowPos, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
                WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{BOOL, Interface, Result, w},
};
use windows_numerics::Vector2;

const SIDE: i32 = 150;

thread_local! {
    static SQUARES: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static START: Instant = Instant::now();
}

fn at() -> f32 {
    START.with(|start| start.elapsed().as_secs_f32())
}

fn class_name(hwnd: HWND) -> String {
    let mut name = [0u16; 64];
    // SAFETY: The buffer lives for the call.
    let len = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..len.max(0) as usize])
}

/// The top-level window that holds the desktop's icons.
fn icon_host() -> Option<HWND> {
    let holds = |hwnd: HWND| {
        // SAFETY: Read-only search among a window's children.
        unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None) }.is_ok()
    };
    // SAFETY: Read-only searches.
    unsafe {
        let shell = GetShellWindow();
        if holds(shell) {
            return Some(shell);
        }
        let mut worker = FindWindowExW(None, None, w!("WorkerW"), None).ok()?;
        loop {
            if holds(worker) {
                return Some(worker);
            }
            worker = FindWindowExW(None, Some(worker), w!("WorkerW"), None).ok()?;
        }
    }
}

/// Puts `hwnd` right above the desktop's icons, below every app.
fn settle(hwnd: HWND) {
    let Some(host) = icon_host() else { return };
    // SAFETY: Moves only our own window in the order.
    unsafe {
        let above = GetWindow(host, GW_HWNDPREV).unwrap_or_default();
        if above == hwnd {
            return;
        }
        let topmost = GetWindowLongW(above, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        let after = if above.is_invalid() || topmost {
            HWND_TOP
        } else {
            above
        };
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
        );
    }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    _: i32,
    thread: u32,
    _: u32,
) {
    let name = class_name(hwnd);
    if event == EVENT_SYSTEM_FOREGROUND || matches!(name.as_str(), "#32769" | "Progman" | "WorkerW")
    {
        let what = if event == EVENT_SYSTEM_FOREGROUND {
            "foreground"
        } else {
            "reorder"
        };
        println!(
            "{:7.3}   event {what} {name} (object {object}, thread {thread})",
            at()
        );
        SQUARES.with_borrow(|squares| {
            if let Some(&square) = squares.first() {
                settle(square);
            }
        });
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Forwards our own window's message.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// The visible windows from front to back, naming the ones that matter and
/// counting the rest.
fn order(squares: &[HWND]) -> String {
    unsafe extern "system" fn add(hwnd: HWND, list: LPARAM) -> BOOL {
        // SAFETY: The vector outlives the synchronous enumeration.
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(hwnd) };
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: Same as above.
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM((&raw mut windows) as isize));
    }
    let host = icon_host();
    let mut text = String::new();
    let mut others = 0;
    for hwnd in windows {
        // SAFETY: Read-only queries.
        let (visible, topmost) = unsafe {
            (
                IsWindowVisible(hwnd).as_bool(),
                GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0,
            )
        };
        let name = match squares.iter().position(|&square| square == hwnd) {
            Some(index) => ["A", "B", "C"][index].to_owned(),
            None if Some(hwnd) == host => format!("[icons:{}]", class_name(hwnd)),
            None if !visible || topmost => continue,
            None if matches!(class_name(hwnd).as_str(), "Progman" | "WorkerW") => class_name(hwnd),
            None => {
                others += 1;
                continue;
            }
        };
        if others > 0 {
            text.push_str(&format!("({others} windows) "));
            others = 0;
        }
        text.push_str(&name);
        text.push(' ');
    }
    if others > 0 {
        text.push_str(&format!("({others} windows)"));
    }
    text
}

fn main() -> Result<()> {
    let toggle = env::args().nth(1).as_deref() == Some("toggle");
    let seconds: f32 = env::args()
        .nth(2)
        .and_then(|text| text.parse().ok())
        .unwrap_or(8.0);
    // SAFETY: Ordinary start-up of a UI thread, then its own windows.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?;
        let compositor = Compositor::new()?;
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("MuelleSpikeDesktop"),
            ..Default::default()
        });

        let shell = GetShellWindow();
        println!(
            "shell window: {} (extended style {:08x}), icons in: {}",
            class_name(shell),
            GetWindowLongW(shell, GWL_EXSTYLE),
            icon_host().map(class_name).unwrap_or_default()
        );

        let mut targets: Vec<DesktopWindowTarget> = Vec::new();
        for index in 0..3 {
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("MuelleSpikeDesktop"),
                w!(""),
                WS_POPUP,
                300 + index * (SIDE + 20),
                300,
                SIDE,
                SIDE,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let owner = match index {
                1 => Some(shell),
                2 => icon_host(),
                _ => None,
            };
            if let Some(owner) = owner {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner.0 as isize);
            }
            let target = compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(hwnd, false)?;
            let square = compositor.CreateSpriteVisual()?;
            square.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
            let level = |on: bool| if on { 230 } else { 60 };
            square.SetBrush(&compositor.CreateColorBrushWithColor(Color {
                A: 255,
                R: level(index == 0),
                G: level(index == 1),
                B: level(index == 2),
            })?)?;
            target.SetRoot(&square)?;
            targets.push(target);
            SQUARES.with_borrow_mut(|squares| squares.push(hwnd));
            settle(hwnd);
        }

        let hooks = [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_REORDER].map(|event| {
            SetWinEventHook(
                event,
                event,
                None,
                Some(on_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        });

        let squares = SQUARES.with_borrow(Clone::clone);
        let mut last = String::new();
        let mut presses = if toggle { vec![5.0, 2.0] } else { Vec::new() };
        let mut msg = MSG::default();
        while at() < seconds {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            if presses.last().is_some_and(|&press| at() >= press) {
                presses.pop();
                println!("{:7.3} -- Win+D", at());
                muelle_shell::launcher::show_desktop();
            }
            let now = order(&squares);
            if now != last {
                println!("{:7.3} {now}", at());
                last = now;
            }
            let _ = DwmFlush();
        }
        for hook in hooks {
            let _ = UnhookWinEvent(hook);
        }
        drop(targets);
    }
    Ok(())
}
