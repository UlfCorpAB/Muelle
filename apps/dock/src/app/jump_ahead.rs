//! An app's menu opens in about ten milliseconds, but its jump list takes
//! Windows 20 to 250 to read. So it is read ahead, on a thread of its own:
//! once the pointer rests on the icon for a moment, or else from the press of
//! the right button; the menu opens when it is let go.
use super::{
    App, Role,
    desktop::{set_timer, stop_timer},
};
use crate::menu;
use anyhow::Result;
use muelle_shell::{jumplist, log};
use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

pub(super) const TIMER: usize = 43;
const REST_MS: u32 = 70;
/// A list read longer ago is read again on the press.
const FRESH: Duration = Duration::from_secs(2);
/// And not used at all after so long: the press may have been missed.
const STALE: Duration = Duration::from_secs(10);

pub(super) struct Ahead {
    id: String,
    windows: Vec<isize>,
    started: Instant,
    groups: Receiver<Vec<jumplist::Group>>,
}

impl Ahead {
    fn read(id: String, windows: Vec<isize>, lists: bool) -> Option<Self> {
        let (sender, groups) = mpsc::sync_channel(1);
        let (of, its) = (id.clone(), windows.clone());
        thread::Builder::new()
            .name("muelle-jump-list".into())
            .spawn(move || {
                // Known by the time the menu asks.
                let _ = menu::needs_native_menu();
                if !lists {
                    return;
                }
                // SAFETY: COM for this thread; what is read holds none of it.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let _ = sender.send(jumplist::for_dock_item(&of, &its));
                if com.is_ok() {
                    // SAFETY: Pairs with the call above.
                    unsafe { CoUninitialize() };
                }
            })
            .inspect_err(|error| log::line(&format!("lista de accesos: {error}")))
            .ok()?;
        Some(Self {
            id,
            windows,
            started: Instant::now(),
            groups,
        })
    }

    fn is_for(&self, id: &str, windows: &[isize], within: Duration) -> bool {
        self.id == id && self.windows == windows && self.started.elapsed() < within
    }
}

impl App {
    /// The pointer moved over the dock.
    pub(super) fn aim_jump_list(&mut self) {
        let app = self.app_under_pointer();
        if app == self.ahead_aim {
            return;
        }
        match app {
            Some(_) => set_timer(TIMER, REST_MS),
            None => stop_timer(TIMER),
        }
        self.ahead_aim = app;
    }

    pub(super) fn forget_jump_aim(&mut self) {
        self.ahead_aim = None;
        stop_timer(TIMER);
    }

    fn app_under_pointer(&self) -> Option<String> {
        let entry = self.entries.get(self.hovered?)?;
        entry.id.clone().filter(|_| entry.role == Role::App)
    }

    /// It rests on an app, or the right button went down on one.
    pub(super) fn read_jump_list(&mut self) -> Result<()> {
        stop_timer(TIMER);
        if let Some(id) = self.app_under_pointer() {
            self.read_jump_list_of(id);
        }
        Ok(())
    }

    pub(super) fn read_jump_list_of(&mut self, id: String) {
        if self.menu_open {
            return;
        }
        let windows = self.windows_of(&id);
        let ready = |ahead: &Ahead| ahead.is_for(&id, &windows, FRESH);
        if !self.ahead.as_ref().is_some_and(ready) {
            self.ahead = Ahead::read(id, windows, self.config.jump_lists);
        }
    }

    /// What was read ahead, or else it is read now.
    pub(super) fn jump_list(&self, id: &str, windows: &[isize]) -> Vec<jumplist::Group> {
        self.ahead
            .as_ref()
            .filter(|ahead| ahead.is_for(id, windows, STALE))
            .and_then(|ahead| ahead.groups.recv().ok())
            .unwrap_or_else(|| jumplist::for_dock_item(id, windows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_should_be_used_for_its_own_app_and_not_for_long() {
        let (sender, groups) = mpsc::sync_channel(1);
        let ahead = Ahead {
            id: "a.exe".into(),
            windows: vec![1, 2],
            started: Instant::now(),
            groups,
        };
        assert!(ahead.is_for("a.exe", &[1, 2], FRESH));
        assert!(!ahead.is_for("b.exe", &[1, 2], FRESH));
        assert!(!ahead.is_for("a.exe", &[1], FRESH), "a window closed");
        assert!(!ahead.is_for("a.exe", &[1, 2], Duration::ZERO));
        // A thread that ended without one does not hold the menu up.
        drop(sender);
        assert!(ahead.groups.recv().is_err());
    }

    /// As the dock does it: read while the button is down, asked for as it
    /// is let go.
    #[test]
    #[ignore = "reads File Explorer's jump list"]
    fn native_a_list_read_ahead_should_not_hold_the_menu_up() -> Result<()> {
        use crate::{app::visibility::tests::Fixture, gfx::lock_clock::private_gfx};
        let (_queue, _gfx) = private_gfx()?;
        let mut app = Fixture::new()?.app;
        let id = crate::app::preferences::explorer_id();
        let started = Instant::now();
        app.read_jump_list_of(id.clone());
        let handed = started.elapsed();
        thread::sleep(Duration::from_millis(500));
        let started = Instant::now();
        let rows = app.jump_list(&id, &[]).len();
        let asked = started.elapsed();
        println!("handed on in {handed:?}, there in {asked:?}: {rows} groups");
        assert!(handed < Duration::from_millis(3) && asked < Duration::from_millis(1));
        Ok(())
    }
}
