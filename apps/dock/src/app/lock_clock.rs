//! The lock-screen clock's life in the dock: whether there is one, where, and
//! when it says something else. The window is in `crate::lock_clock`.
use super::{
    App,
    desktop::{set_timer, stop_timer},
    millis,
};
use crate::{
    gfx::lock_clock::Design,
    lock_clock::{LockClock, Reading, placement::spot},
};
use anyhow::Result;
use chrono::Timelike;
use muelle_core::clock::until_next_minute;
use muelle_shell::{desktop_layer, system};
use std::time::Duration;

/// The next minute.
pub(super) const MINUTE_TIMER: usize = 33;
/// What the last minute left has faded out.
pub(super) const FADED_TIMER: usize = 34;
const FADED_MS: u32 = 600;

#[derive(Default)]
pub(super) struct State {
    view: Option<LockClock>,
}

impl State {
    pub(super) fn window(&self) -> Option<isize> {
        self.view.as_ref().map(LockClock::window)
    }
}

impl App {
    pub(super) fn sync_lock_clock(&mut self) {
        let done = if self.config.lock_clock {
            self.put_lock_clock()
        } else {
            self.remove_lock_clock();
            Ok(())
        };
        if let Err(error) = done {
            self.remove_lock_clock();
            crate::recovery::graphics_error(&error);
            muelle_shell::log::line(&format!("reloj de bloqueo: {error:#}"));
        }
    }

    pub(super) fn remove_lock_clock(&mut self) {
        self.lock_clock.view = None;
        stop_timer(MINUTE_TIMER);
        stop_timer(FADED_TIMER);
    }

    fn put_lock_clock(&mut self) -> Result<()> {
        let Some(monitor) = system::primary_monitor() else {
            // No display for now.
            return Ok(());
        };
        let spot = spot(
            Design::of(&self.config),
            self.config.lock_clock_placement,
            self.config.lock_clock_size,
            &monitor,
        );
        let glass = crate::appearance::current().glass;
        let animate = self.lock_clock_can_animate();
        match &mut self.lock_clock.view {
            Some(clock) => {
                if clock.arrange(&self.gfx, spot, glass, animate)? {
                    set_timer(FADED_TIMER, FADED_MS);
                }
            }
            None => {
                let mut clock = LockClock::new(&self.gfx, spot, glass)?;
                clock.tell(&self.gfx, Reading::now(), false)?;
                self.lock_clock.view = Some(clock);
            }
        }
        wait_for_the_next_minute();
        Ok(())
    }

    /// Brings the clock up to date. Behind other windows it is without the
    /// fade, so that it is right as soon as they are gone.
    pub(super) fn update_lock_clock(&mut self) -> Result<()> {
        let Some(clock) = &self.lock_clock.view else {
            return Ok(());
        };
        if self.desktop.locked {
            stop_timer(MINUTE_TIMER);
            return Ok(());
        }
        wait_for_the_next_minute();
        let reading = Reading::now();
        if reading == *clock.reading() {
            return Ok(());
        }
        let animate = self.lock_clock_can_animate();
        if let Some(clock) = &mut self.lock_clock.view
            && clock.tell(&self.gfx, reading, animate)?
        {
            set_timer(FADED_TIMER, FADED_MS);
        }
        Ok(())
    }

    /// Whether anyone would see it move, and wants to.
    fn lock_clock_can_animate(&self) -> bool {
        self.lock_clock.view.as_ref().is_some_and(|clock| {
            system::animations_enabled()
                && !system::energy_saver_on()
                && desktop_layer::shows(clock.window(), clock.card(), self.windows_on_screen())
        })
    }

    pub(super) fn forget_faded_time(&mut self) -> Result<()> {
        stop_timer(FADED_TIMER);
        match &mut self.lock_clock.view {
            Some(clock) => clock.forget_faded(),
            None => Ok(()),
        }
    }

    pub(super) fn refresh_lock_clock_backdrop(&self) -> Result<()> {
        match &self.lock_clock.view {
            Some(clock) => clock.refresh_backdrops(&self.gfx),
            None => Ok(()),
        }
    }
}

fn wait_for_the_next_minute() {
    let now = chrono::Local::now().time();
    let seconds = f64::from(now.num_seconds_from_midnight()) + f64::from(now.nanosecond()) / 1e9;
    // Timers can be a little early.
    let wait = until_next_minute(seconds) + Duration::from_millis(30);
    set_timer(MINUTE_TIMER, millis(wait));
}
