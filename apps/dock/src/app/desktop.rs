//! What the dock keeps on the desktop, under every app: the clock widget and
//! the lock-screen clock. They share what holds them there and what tells
//! them that something around them changed.
use super::{App, MAIN_WINDOW, lifecycle::main_window};
use anyhow::Result;
use muelle_shell::{desktop_layer::Keeper, tracker};
use std::sync::atomic::Ordering;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer, WM_APP},
};

/// The order of the windows on screen changed.
pub(super) const REORDERED: u32 = WM_APP + 121;
/// Look at what is around the clocks, once a change has settled.
pub(super) const CHECK_TIMER: usize = 30;
/// Find their places again: the work area changed.
pub(super) const PLACE_TIMER: usize = 32;

/// Closing an app brings the desktop to the front for a moment before the
/// next app: long enough not to see it.
const CHECK_DELAY_MS: u32 = 120;
const PLACE_DELAY_MS: u32 = 300;

#[derive(Default)]
pub(super) struct State {
    keeper: Option<Keeper>,
    /// The windows it holds, from top to bottom.
    held: Vec<isize>,
    pub(super) locked: bool,
    /// The check timer is running.
    checking: bool,
}

pub(super) fn set_timer(timer: usize, delay_ms: u32) {
    // SAFETY: A timer on our own window; setting it again starts it over.
    unsafe {
        SetTimer(Some(main_window()), timer, delay_ms, None);
    }
}

pub(super) fn stop_timer(timer: usize) {
    // SAFETY: Our own timer.
    unsafe {
        let _ = KillTimer(Some(main_window()), timer);
    }
}

/// Tells the dock's window something, with a point or nothing.
pub(super) fn post(message: u32, what: usize, at: u32) {
    // SAFETY: A scalar notification to our own window.
    unsafe {
        let _ = PostMessageW(
            Some(HWND(MAIN_WINDOW.load(Ordering::Relaxed) as *mut _)),
            message,
            WPARAM(what),
            LPARAM(at as i32 as isize),
        );
    }
}

/// Called while the dock may be busy: the work area often changes because of
/// the dock itself.
pub(super) fn work_area_changed() {
    set_timer(PLACE_TIMER, PLACE_DELAY_MS);
}

impl App {
    /// Makes, removes, moves or redraws the clocks to match the settings, the
    /// displays and the theme.
    pub(super) fn sync_desktop(&mut self) {
        self.sync_clock();
        self.sync_lock_clock();
        if let Err(error) = self.hold_on_desktop() {
            muelle_shell::log::line(&format!("capa del escritorio: {error:#}"));
            self.remove_clock();
            self.remove_lock_clock();
        }
        self.desktop_changed();
    }

    fn hold_on_desktop(&mut self) -> Result<()> {
        let windows: Vec<isize> = self
            .clock
            .windows()
            .into_iter()
            .chain(self.lock_clock.window())
            .collect();
        if windows == self.desktop.held && (windows.is_empty() || self.desktop.keeper.is_some()) {
            return Ok(());
        }
        self.desktop.keeper = None;
        self.desktop.held.clear();
        if !windows.is_empty() {
            let keeper = Keeper::start(windows.clone(), main_window().0 as isize, REORDERED)?;
            self.desktop.keeper = Some(keeper);
            self.desktop.held = windows;
        }
        Ok(())
    }

    /// Something the clocks depend on may have changed: another window in
    /// front, moved, opened or closed.
    pub(super) fn desktop_changed(&mut self) {
        // Not started over: a program that keeps itself on top all the time
        // would put it off for ever.
        if !self.desktop.held.is_empty() && !self.desktop.checking {
            self.desktop.checking = true;
            set_timer(CHECK_TIMER, CHECK_DELAY_MS);
        }
    }

    pub(super) fn check_desktop(&mut self) -> Result<()> {
        stop_timer(CHECK_TIMER);
        self.desktop.checking = false;
        self.look_around(true)
    }

    /// The user's windows that have a place on screen.
    pub(super) fn windows_on_screen(&self) -> impl Iterator<Item = isize> {
        self.windows
            .iter()
            .map(|window| window.hwnd)
            .filter(|hwnd| tracker::is_on_screen(*hwnd))
    }

    /// The time jumped, or passed without us.
    pub(super) fn tell_time(&mut self) -> Result<()> {
        self.move_hands()?;
        self.update_lock_clock()
    }

    pub(super) fn desktop_locked(&mut self, locked: bool) -> Result<()> {
        self.desktop.locked = locked;
        self.tell_time()
    }

    /// Explorer started over, with a new desktop.
    pub(super) fn settle_desktop(&mut self) {
        if let Some(keeper) = &self.desktop.keeper {
            keeper.settle();
        }
        self.desktop_changed();
    }

    pub(super) fn refresh_desktop_backdrops(&self) -> Result<()> {
        self.refresh_clock_backdrop()?;
        self.refresh_lock_clock_backdrop()
    }
}
