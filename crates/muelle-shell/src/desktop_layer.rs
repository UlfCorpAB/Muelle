//! Keeps windows of ours on the desktop: above the wallpaper and its icons,
//! below every app, also while Windows shows the desktop (Win+D).
//!
//! Showing the desktop raises Explorer's window with the wallpaper and the
//! icons above every app, so a window that merely sits at the bottom goes
//! under it. Windows says nothing to the windows it leaves behind, but it
//! does report that the order of the top-level windows changed; each time,
//! ours go back right above Explorer's.
//!
//! A click on the desktop raises that window as well, only to put it back
//! within a few milliseconds. Ours follow it up once it has stayed there for a
//! moment: otherwise they flash over every app.
//!
//! Making them children of Explorer's window, or owned by it, would hold them
//! there without any of this, and other widgets do so. But that ties the
//! input of the two processes together, so a hung Explorer would freeze the
//! dock, and one that restarts would take our windows with it.

use std::{
    cell::{Cell, RefCell},
    iter::successors,
    rc::Rc,
    sync::mpsc::channel,
    thread,
};

use thiserror::Error;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            WindowsAndMessaging::{
                DispatchMessageW, EVENT_OBJECT_REORDER, EVENT_SYSTEM_FOREGROUND, FindWindowExW,
                GW_HWNDPREV, GWL_EXSTYLE, GetDesktopWindow, GetMessageW, GetShellWindow, GetWindow,
                GetWindowLongW, HWND_TOP, IsWindowVisible, KillTimer, MSG, PM_NOREMOVE,
                PeekMessageW, PostMessageW, PostThreadMessageW, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOOWNERZORDER, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
                SetTimer, SetWindowPos, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
                WM_QUIT, WM_TIMER, WS_EX_LAYERED, WS_EX_TOPMOST,
            },
        },
    },
    core::w,
};

use crate::tracker;

#[derive(Debug, Error)]
pub enum LayerError {
    #[error("no se pudo iniciar el hilo: {0}")]
    Thread(#[from] std::io::Error),
    #[error("Windows no avisa de los cambios de orden de las ventanas")]
    Hook,
}

/// Posted to the keeper's own thread: look at the order again.
const SETTLE: u32 = WM_APP;
/// More windows than any desktop has; the order can change while it is read.
const MAX_WINDOWS: usize = 4096;
/// How long the desktop has to be over the apps before ours follow it there:
/// a click on it takes under 20 ms, and Win+D leaves it up.
const RAISED_MS: u32 = 60;

/// Holds windows on the desktop from a thread of its own: while Windows
/// shows the desktop, the dock's thread is busy with every window that
/// minimizes, and the wallpaper would cover ours meanwhile.
pub struct Keeper {
    thread: u32,
}

impl Keeper {
    /// Shows `windows` on the desktop, from top to bottom, and keeps them
    /// there. Posts `message` to `notify` whenever the order of the windows
    /// on screen may have changed.
    ///
    /// # Errors
    ///
    /// If the thread or its hooks cannot be created.
    pub fn start(windows: Vec<isize>, notify: isize, message: u32) -> Result<Self, LayerError> {
        let (sender, receiver) = channel();
        thread::Builder::new()
            .name("muelle-desktop-layer".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // SAFETY: This thread owns its message queue and the hooks,
                // which it removes before it ends.
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    let hook = |event| {
                        SetWinEventHook(
                            event,
                            event,
                            None,
                            Some(on_event),
                            0,
                            0,
                            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                        )
                    };
                    let hooks = [hook(EVENT_OBJECT_REORDER), hook(EVENT_SYSTEM_FOREGROUND)];
                    let kept = Rc::new(Kept {
                        windows: windows
                            .into_iter()
                            .map(|hwnd| HWND(hwnd as *mut _))
                            .collect(),
                        notify: HWND(notify as *mut _),
                        message,
                        waiting: Cell::new(None),
                    });
                    KEPT.set(Some(Rc::clone(&kept)));
                    let working = hooks.iter().all(|hook| !hook.is_invalid());
                    let _ = sender.send(working.then(|| GetCurrentThreadId()));
                    if working {
                        kept.settle(true);
                        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                            if msg.hwnd.is_invalid() {
                                match msg.message {
                                    SETTLE => kept.settle(false),
                                    WM_TIMER if kept.stop_waiting(msg.wParam.0) => {
                                        kept.settle(true);
                                    }
                                    _ => {}
                                }
                            }
                            // The hooks are called from inside this loop.
                            DispatchMessageW(&msg);
                        }
                    }
                    for hook in hooks {
                        let _ = UnhookWinEvent(hook);
                    }
                }
            })?;
        match receiver.recv() {
            Ok(Some(thread)) => Ok(Self { thread }),
            _ => Err(LayerError::Hook),
        }
    }

    /// Looks at the order again: Explorer started over, with new windows.
    pub fn settle(&self) {
        self.post(SETTLE);
    }

    fn post(&self, message: u32) {
        // SAFETY: Posting to the queue created before the thread reported ready.
        unsafe {
            let _ = PostThreadMessageW(self.thread, message, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for Keeper {
    /// Does not wait for the thread: it may be moving one of the windows,
    /// which waits in turn for the thread that owns them, this one.
    fn drop(&mut self) {
        self.post(WM_QUIT);
    }
}

thread_local! {
    static KEPT: RefCell<Option<Rc<Kept>>> = const { RefCell::new(None) };
}

/// What it takes to have the windows right above the desktop's icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Stay,
    /// To another place in the order.
    Move {
        /// Behind this window, or in front of every app.
        behind: Option<isize>,
        /// The desktop has come over them. A click on it does that for a
        /// moment, and brings hidden windows along that are nobody's app.
        buried: bool,
    },
}

/// `above`: the windows over the desktop's icons, the nearest first. `kept`:
/// ours, from top to bottom.
fn step(
    above: impl IntoIterator<Item = isize>,
    kept: &[isize],
    is_topmost: impl Fn(isize) -> bool,
) -> Step {
    let above: Vec<isize> = above.into_iter().collect();
    if above.iter().take(kept.len()).eq(kept.iter().rev()) {
        return Step::Stay;
    }
    Step::Move {
        // Behind a window that is always on top, ours would be so too.
        behind: above
            .iter()
            .copied()
            .find(|hwnd| !kept.contains(hwnd))
            .filter(|&hwnd| !is_topmost(hwnd)),
        buried: kept.iter().any(|hwnd| !above.contains(hwnd)),
    }
}

struct Kept {
    /// From top to bottom.
    windows: Vec<HWND>,
    notify: HWND,
    message: u32,
    /// The timer that runs while the desktop has only just been raised.
    waiting: Cell<Option<usize>>,
}

impl Kept {
    /// Puts the windows right above the desktop's icons, unless they are
    /// there already. `stayed`: also when the desktop has come over them,
    /// without waiting to see whether it stays there.
    fn settle(&self, stayed: bool) {
        let Some(host) = icon_host() else { return };
        let kept: Vec<isize> = self.windows.iter().map(|hwnd| hwnd.0 as isize).collect();
        let hidden = self.windows.iter().any(|&hwnd| {
            // SAFETY: Read-only query.
            !unsafe { IsWindowVisible(hwnd) }.as_bool()
        });
        let after = match step(over(host), &kept, is_topmost) {
            // Shown where they are.
            Step::Stay if hidden => None,
            Step::Stay => return,
            Step::Move { buried: true, .. } if !stayed => return self.wait(),
            Step::Move { behind, .. } => Some(behind.map_or(HWND_TOP, |hwnd| HWND(hwnd as *mut _))),
        };
        self.place(after);
    }

    /// Shows them, and moves them behind `after`, if given.
    fn place(&self, after: Option<HWND>) {
        // Without SWP_NOSENDCHANGING, Windows would ask the dock's thread
        // first, and wait for it to be free. A deferred move of all of them
        // at once does not take that flag.
        let mut flags = SWP_NOMOVE
            | SWP_NOSIZE
            | SWP_NOACTIVATE
            | SWP_NOOWNERZORDER
            | SWP_NOSENDCHANGING
            | SWP_SHOWWINDOW;
        if after.is_none() {
            flags |= SWP_NOZORDER;
        }
        // The lowest first, with the drawings: each call ends once the
        // dock's thread has heard of it, up to 300 ms while it is busy.
        for &hwnd in self.windows.iter().rev() {
            // SAFETY: Moves only our own windows.
            unsafe {
                let _ = SetWindowPos(hwnd, after, 0, 0, 0, 0, flags);
            }
        }
    }

    /// Looks again in a moment, unless it is about to.
    fn wait(&self) {
        if self.waiting.get().is_none() {
            // SAFETY: A timer of this thread, which hears of it in its loop.
            let timer = unsafe { SetTimer(None, 0, RAISED_MS, None) };
            self.waiting.set((timer != 0).then_some(timer));
        }
    }

    /// Whether `timer` was the one that ran.
    fn stop_waiting(&self, timer: usize) -> bool {
        if self.waiting.get() != Some(timer) {
            return false;
        }
        self.waiting.set(None);
        // SAFETY: This thread's own timer.
        unsafe {
            let _ = KillTimer(None, timer);
        }
        true
    }
}

fn is_topmost(hwnd: isize) -> bool {
    // SAFETY: Read-only query; a window that is gone reads as a normal one.
    let style = unsafe { GetWindowLongW(HWND(hwnd as *mut _), GWL_EXSTYLE) } as u32;
    style & WS_EX_TOPMOST.0 != 0
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // Lists and trees inside apps report the order of their items as well.
    // SAFETY: Read-only query.
    if event == EVENT_OBJECT_REORDER && hwnd != unsafe { GetDesktopWindow() } {
        return;
    }
    let Some(kept) = KEPT.with_borrow(Clone::clone) else {
        return;
    };
    kept.settle(false);
    // SAFETY: A notification without data, never a call that waits.
    unsafe {
        let _ = PostMessageW(Some(kept.notify), kept.message, WPARAM(0), LPARAM(0));
    }
}

/// Explorer's window with the desktop's icons, which is looked up each time:
/// before Windows 11 24H2 the icons move from the shell's own window to
/// another one once a wallpaper animation has run, and a restarted Explorer
/// makes new ones.
fn icon_host() -> Option<HWND> {
    // SAFETY: Read-only searches; they fail for a window that is gone.
    unsafe {
        let holds_icons =
            |hwnd| FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None).is_ok();
        let shell = GetShellWindow();
        if !shell.is_invalid() && holds_icons(shell) {
            return Some(shell);
        }
        let mut worker = None;
        for _ in 0..MAX_WINDOWS {
            let next = FindWindowExW(None, worker, w!("WorkerW"), None).ok()?;
            if holds_icons(next) {
                return Some(next);
            }
            worker = Some(next);
        }
        None
    }
}

/// Whether any part of `rect` can be seen behind `apps`, the windows of the
/// user's apps, from where the window `hwnd` is in the order. One Windows may
/// draw see-through covers nothing.
#[must_use]
pub fn shows(hwnd: isize, rect: RECT, apps: impl IntoIterator<Item = isize>) -> bool {
    let above = windows_above(hwnd);
    let covers = apps
        .into_iter()
        .filter(|app| above.contains(app))
        .filter_map(opaque_rect);
    !is_covered(rect, covers)
}

fn windows_above(hwnd: isize) -> Vec<isize> {
    over(HWND(hwnd as *mut _)).collect()
}

/// The windows over `hwnd`, the nearest first.
fn over(hwnd: HWND) -> impl Iterator<Item = isize> {
    let next = |at: &HWND| {
        // SAFETY: Read-only query; it fails at the top, or if `at` closed.
        unsafe { GetWindow(*at, GW_HWNDPREV) }
            .ok()
            .filter(|next| !next.is_invalid())
    };
    successors(next(&hwnd), next)
        .take(MAX_WINDOWS)
        .map(|hwnd| hwnd.0 as isize)
}

/// What `hwnd` covers for sure, if anything.
fn opaque_rect(hwnd: isize) -> Option<RECT> {
    let window = HWND(hwnd as *mut _);
    // SAFETY: Read-only queries; a window that is gone reads as hidden.
    let hidden = unsafe {
        !IsWindowVisible(window).as_bool()
            || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0
    };
    if hidden || tracker::is_cloaked(window) {
        return None;
    }
    tracker::visible_rect(hwnd)
}

/// Whether `covers` hide all of `rect` between them.
fn is_covered(rect: RECT, covers: impl IntoIterator<Item = RECT>) -> bool {
    let mut left = vec![rect];
    for cover in covers {
        if left.is_empty() {
            break;
        }
        left = left
            .into_iter()
            .flat_map(|part| without(part, cover))
            .collect();
    }
    left.is_empty()
}

/// What is left of `part` around `cover`: up to four rectangles.
fn without(part: RECT, cover: RECT) -> impl Iterator<Item = RECT> {
    let top = cover.top.clamp(part.top, part.bottom);
    let bottom = cover.bottom.clamp(top, part.bottom);
    [
        RECT {
            bottom: top,
            ..part
        },
        RECT {
            top: bottom,
            ..part
        },
        RECT {
            top,
            bottom,
            right: cover.left.clamp(part.left, part.right),
            ..part
        },
        RECT {
            top,
            bottom,
            left: cover.right.clamp(part.left, part.right),
            ..part
        },
    ]
    .into_iter()
    .filter(|rect| rect.left < rect.right && rect.top < rect.bottom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::PM_REMOVE;

    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    const CLOCK: RECT = rect(100, 100, 300, 300);

    /// From top to bottom.
    const KEPT: [isize; 2] = [1, 2];
    /// This window and the ones after it are always on top.
    const PINNED: isize = 90;

    fn step_with(above: &[isize]) -> Step {
        step(above.iter().copied(), &KEPT, |hwnd| hwnd >= PINNED)
    }

    #[test]
    fn windows_right_above_the_icons_should_stay() {
        assert_eq!(step_with(&[2, 1, 10, 11, 90]), Step::Stay);
        assert_eq!(step_with(&[2, 1]), Step::Stay);
        assert_eq!(step([].into_iter(), &[], |_| false), Step::Stay);
    }

    #[test]
    fn windows_out_of_place_should_go_behind_the_lowest_app() {
        // The wrong way round, apart, and over an app.
        for above in [&[1, 2, 10, 90][..], &[2, 10, 1, 90], &[10, 2, 1, 90]] {
            let expected = Step::Move {
                behind: Some(10),
                buried: false,
            };
            assert_eq!(step_with(above), expected, "{above:?}");
        }
    }

    #[test]
    fn a_desktop_over_every_app_should_not_put_them_behind_one_always_on_top() {
        let expected = Step::Move {
            behind: None,
            buried: true,
        };
        for above in [&[90, 91][..], &[], &[1, 90]] {
            assert_eq!(step_with(above), expected, "{above:?}");
        }
    }

    #[test]
    fn a_desktop_that_comes_up_should_count_as_over_them_whatever_comes_along() {
        // 10 is a hidden window that rose with it; ours are below by now.
        for above in [&[10, 90][..], &[2, 10, 90]] {
            let expected = Step::Move {
                behind: Some(10),
                buried: true,
            };
            assert_eq!(step_with(above), expected, "{above:?}");
        }
    }

    #[test]
    fn a_clock_under_nothing_should_show() {
        assert!(!is_covered(CLOCK, []));
        // Beside it on every side, touching its edges.
        assert!(!is_covered(
            CLOCK,
            [
                rect(0, 0, 100, 400),
                rect(300, 0, 400, 400),
                rect(0, 0, 400, 100),
                rect(0, 300, 400, 400),
            ]
        ));
    }

    #[test]
    fn a_clock_under_a_larger_window_should_not_show() {
        assert!(is_covered(CLOCK, [rect(0, 0, 1920, 1080)]));
        assert!(is_covered(CLOCK, [CLOCK]));
    }

    #[test]
    fn a_clock_with_a_corner_or_a_hole_left_should_show() {
        assert!(!is_covered(CLOCK, [rect(0, 0, 299, 1080)]));
        assert!(!is_covered(
            CLOCK,
            [rect(0, 0, 200, 1080), rect(200, 0, 400, 299)]
        ));
        // A window smaller than the clock, over its middle.
        assert!(!is_covered(CLOCK, [rect(150, 150, 250, 250)]));
    }

    #[test]
    fn windows_side_by_side_should_cover_a_clock_between_them() {
        assert!(is_covered(
            CLOCK,
            [rect(0, 0, 200, 1080), rect(200, 0, 400, 1080)]
        ));
        assert!(is_covered(
            CLOCK,
            [
                rect(150, 150, 250, 250),
                rect(0, 0, 160, 1080),
                rect(240, 0, 400, 1080),
                rect(0, 0, 400, 160),
                rect(0, 240, 400, 400),
            ]
        ));
    }

    #[test]
    #[ignore = "Puts two windows of a few pixels on the desktop for a moment"]
    fn native_keeper_should_show_its_windows_right_above_the_icons() -> windows::core::Result<()> {
        use std::time::{Duration, Instant};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        };
        /// Runs this thread's messages, as the dock's does, until `done`.
        fn wait_for(done: impl Fn() -> bool) -> bool {
            let end = Instant::now() + Duration::from_secs(2);
            let mut msg = MSG::default();
            while Instant::now() < end {
                // SAFETY: This thread's own queue.
                unsafe {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                }
                if done() {
                    return true;
                }
                thread::sleep(Duration::from_millis(2));
            }
            false
        }
        let small = || {
            // SAFETY: A window of this test, without a parent.
            unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("Static"),
                    None,
                    WS_POPUP,
                    0,
                    0,
                    2,
                    2,
                    None,
                    None,
                    None,
                    None,
                )
            }
        };
        let windows = [small()?, small()?];
        let kept = windows.map(|hwnd| hwnd.0 as isize);
        let Some(host) = icon_host() else {
            panic!("Explorer shows no desktop");
        };
        // Right above the icons once other clocks there, the dock's, are left out.
        let in_place = || {
            let near: Vec<isize> = over(host).take(8).collect();
            let shown = windows
                .iter()
                // SAFETY: Read-only query.
                .all(|&hwnd| unsafe { IsWindowVisible(hwnd) }.as_bool());
            shown && kept.iter().all(|hwnd| near.contains(hwnd))
        };
        let keeper = Keeper::start(kept.to_vec(), 0, WM_APP);
        let placed = keeper.is_ok() && wait_for(in_place);
        drop(keeper);
        for hwnd in windows {
            // SAFETY: This test's own window, on its thread.
            unsafe { DestroyWindow(hwnd)? };
        }
        assert!(placed, "not shown above the icons");
        Ok(())
    }

    #[test]
    #[ignore = "Reads the order of this desktop's windows; changes nothing"]
    fn native_icon_host_is_at_the_bottom_of_the_order() {
        let Some(host) = icon_host() else {
            panic!("Explorer shows no desktop");
        };
        println!(
            "{} with {} windows above it",
            tracker::window_class(host.0 as isize),
            windows_above(host.0 as isize).len()
        );
        assert!(tracker::is_wallpaper(host));
    }
}
