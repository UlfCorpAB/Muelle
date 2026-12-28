//! Keeps the menu bar's work timer going: a second at a time while it counts
//! down, nothing otherwise.
use super::{
    App,
    desktop::{set_timer, stop_timer},
};
use crate::work_timer;
use anyhow::Result;
use muelle_core::work_timer::WorkTimer;
use muelle_shell::chime;
use std::time::Instant;

/// The next second.
pub(super) const TIMER: usize = 37;

impl App {
    /// Shows the time left on every bar, sounds the end, and waits for the
    /// next second. Also called after a click, which may have started it.
    pub(super) fn time_work(&mut self) -> Result<()> {
        stop_timer(TIMER);
        let now = Instant::now();
        if work_timer::change(|timer| timer.ran_out(now)) {
            chime::play();
        }
        if let Some(wait) = work_timer::get().wait(now) {
            // Rounded up, so as not to come back just before it.
            set_timer(TIMER, wait.as_millis() as u32 + 1);
        }
        if let Some(bar) = &mut self.menubar {
            bar.timer_tick(&self.gfx)?;
        }
        self.control_center_seconds()
    }

    /// Without a menu bar there would be no way to see it or stop it.
    pub(super) fn forget_work(&mut self) {
        stop_timer(TIMER);
        work_timer::change(WorkTimer::cancel);
    }
}
