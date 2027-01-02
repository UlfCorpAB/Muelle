//! The lock-screen clock's life in the dock: whether there is one, where, when
//! it says something else, and how it makes way for the dock. The window is in
//! `crate::lock_clock`.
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
use muelle_config::Config;
use muelle_core::{clock::until_next_minute, frame::DockEdge, layout::Rect, spring::Spring};
use muelle_shell::{desktop_layer, dock_link::ClockLooks, system};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

/// The next minute.
pub(super) const MINUTE_TIMER: usize = 33;
/// What the last minute left has faded out.
pub(super) const FADED_TIMER: usize = 34;
const FADED_MS: u32 = 600;
/// How long after a slider in Settings moved what is saved may be older than
/// what it showed.
const MOVING: Duration = Duration::from_secs(1);

pub(super) struct State {
    view: Option<LockClock>,
    /// How far it stands over its place, in pixels, for the dock that came up
    /// under it. The same spring as the dock's slide: they move as one.
    lift: Spring,
    /// How far it is drawn over it.
    drawn: f32,
    /// When a slider in Settings last moved.
    shown: Option<Instant>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            view: None,
            lift: Spring::at(0.0, 1.0),
            drawn: 0.0,
            shown: None,
        }
    }
}

impl State {
    pub(super) fn window(&self) -> Option<isize> {
        self.view.as_ref().map(LockClock::window)
    }

    pub(super) fn is_moving(&self) -> bool {
        !self.lift.is_settled()
    }

    pub(super) fn step(&mut self, dt: f32) {
        self.lift.step(dt);
        // The rest of the way is too little to be seen.
        if (self.lift.value - self.lift.target).abs() < 0.05 && self.lift.velocity.abs() < 2.0 {
            self.lift = Spring::at(self.lift.target, self.lift.omega);
        }
    }

    fn jump(&mut self, lift: f32) {
        self.lift = Spring::at(lift, self.lift.omega);
    }

    fn draw(&mut self) -> Result<()> {
        if self.drawn != self.lift.value
            && let Some(clock) = &self.view
        {
            clock.lift(self.lift.value)?;
            self.drawn = self.lift.value;
        }
        Ok(())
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

    /// A slider in Settings is on the move: only the clock changes. It is saved
    /// there.
    pub(super) fn show_clock_looks(&mut self, looks: ClockLooks) {
        if let Some(weight) = looks.weight {
            self.config.lock_clock_weight = weight;
        }
        if let Some(translucency) = looks.translucency {
            self.config.lock_clock_translucency = translucency;
        }
        self.sync_lock_clock();
        self.lock_clock.shown = Some(Instant::now());
    }

    /// The slider goes on while what it was at is being saved: the clock must
    /// not go back to that.
    pub(super) fn keep_clock_looks(&self, saved: &mut Config) {
        if self
            .lock_clock
            .shown
            .is_some_and(|at| at.elapsed() < MOVING)
        {
            saved.lock_clock_weight = self.config.lock_clock_weight;
            saved.lock_clock_translucency = self.config.lock_clock_translucency;
        }
    }

    pub(super) fn remove_lock_clock(&mut self) {
        self.lock_clock = State::default();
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
        let moved = self.lock_clock.view.as_ref().map(LockClock::spot) != Some(spot);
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
                self.lock_clock.drawn = 0.0;
            }
        }
        if moved {
            // In another place, or there for the first time: nothing to see
            // it come from.
            self.lock_clock.jump(self.lock_clock_rise());
            self.lock_clock.draw()?;
        }
        wait_for_the_next_minute();
        Ok(())
    }

    /// How far the clock has to be over its place for the dock as it is, or as
    /// it is about to be.
    fn lock_clock_rise(&self) -> f32 {
        let (Some(clock), Some(stage)) = (&self.lock_clock.view, &self.stage) else {
            return 0.0;
        };
        if self.fullscreen || self.slide.target != 0.0 || stage.frame.edge != DockEdge::Bottom {
            return 0.0;
        }
        let dock = stage.screen_rect(Rect {
            x: 0.0,
            y: 0.0,
            width: stage.layout.width,
            height: stage.layout.height,
        });
        // As long as it gets under the pointer, or it would bring the clock up
        // and down while its icons grow.
        let dock = RECT {
            left: stage.hover_zone.left,
            right: stage.hover_zone.right,
            ..dock
        };
        clock.spot().rise_over(dock) as f32
    }

    /// Sends the clock up or back down with the dock. Before the dock's springs
    /// take a step, so that both set off in the same frame.
    pub(super) fn aim_lock_clock(&mut self) {
        let rise = self.lock_clock_rise();
        if rise == self.lock_clock.lift.target {
            return;
        }
        if !self.is_animating() {
            self.last_frame = Instant::now();
        }
        let seen = self.lock_clock.view.as_ref().is_some_and(|clock| {
            system::animations_enabled()
                && desktop_layer::shows(clock.window(), clock.card(), self.windows_on_screen())
        });
        let lift = &mut self.lock_clock.lift;
        lift.omega = self.slide.omega;
        lift.target = rise;
        if !seen {
            // Behind a window it is in its place as soon as that is gone.
            self.lock_clock.jump(rise);
        }
    }

    pub(super) fn lift_lock_clock(&mut self) {
        self.aim_lock_clock();
        if let Err(error) = self.lock_clock.draw() {
            // The dock goes on without it.
            muelle_shell::log::line(&format!("reloj de bloqueo: {error:#}"));
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        visibility::tests::{Fixture, queue},
        weather::input_tests::mount_with,
    };
    use anyhow::Context as _;
    use muelle_config::{ClockSize, LockClockPlacement};
    use system::Monitor;

    /// A dock and a clock past the edge of the displays: none of it is shown.
    #[test]
    #[ignore = "own hidden windows past the edge of the displays"]
    fn native_clock_should_rise_and_settle_with_the_dock() -> Result<()> {
        let _queue = queue()?;
        let mut fixture = Fixture::new()?;
        let app = &mut fixture.app;
        mount_with(app, DockEdge::Bottom, false, 0.0, 0)?;
        let stage = app.stage.as_mut().context("no dock")?;
        let dock = stage.screen_rect(Rect {
            x: 0.0,
            y: 0.0,
            width: stage.layout.width,
            height: stage.layout.height,
        });
        // Its display ends 12 pixels under it, and the clock is over its end.
        let bottom = dock.bottom + 12;
        let screen = RECT {
            left: dock.right - 2560,
            top: bottom - 1440,
            right: dock.right + 100,
            bottom,
        };
        let monitor = Monitor {
            screen,
            work_left: screen.left,
            work_top: screen.top,
            work_right: screen.right,
            work_bottom: screen.bottom,
            scale: 1.0,
        };
        let spot = spot(
            Design::of(&Config::default()),
            LockClockPlacement::BottomRight,
            ClockSize::Small,
            &monitor,
        );
        let rise = spot.rise_over(dock) as f32;
        assert!(rise > 10.0, "{rise}");
        app.lock_clock.view = Some(LockClock::new(&app.gfx, spot, false)?);
        app.config.auto_hide = true;

        // Hidden, and then on its way up: the clock goes as far as the dock does.
        app.slide = Spring::at(1.0, 24.0);
        app.lift_lock_clock();
        assert_eq!(
            (app.lock_clock.lift.value, app.lock_clock.drawn),
            (0.0, 0.0)
        );
        let follow = |app: &mut App, to: f32| {
            app.slide.target = to;
            for frame in 0..240 {
                app.aim_lock_clock();
                app.slide.step(1.0 / 144.0);
                app.lock_clock.step(1.0 / 144.0);
                app.lift_lock_clock();
                if system::animations_enabled() {
                    let apart = app.lock_clock.drawn - rise * (1.0 - app.slide.value);
                    assert!(apart.abs() < 0.2, "{to} {frame}: {apart}");
                }
            }
            assert!(!app.lock_clock.is_moving() && app.slide.is_settled());
            assert_eq!(app.lock_clock.drawn, rise * (1.0 - to));
        };
        follow(app, 0.0);
        follow(app, 1.0);
        follow(app, 0.0);

        // A full-screen app takes the dock away, and then nothing is under it.
        app.fullscreen = true;
        assert_eq!(app.lock_clock_rise(), 0.0);
        app.fullscreen = false;
        assert_eq!(app.lock_clock_rise(), rise);
        // A dock that ends before it does not move it.
        let stage = app.stage.as_mut().context("no dock")?;
        stage.hover_zone.right = spot.window.left;
        assert_eq!(app.lock_clock_rise(), 0.0);
        app.remove_lock_clock();
        assert_eq!(app.lock_clock_rise(), 0.0);
        Ok(())
    }

    #[test]
    #[ignore = "own hidden windows past the edge of the displays"]
    fn native_clock_should_keep_what_a_slider_shows_while_it_moves() -> Result<()> {
        let _queue = queue()?;
        let mut fixture = Fixture::new()?;
        let app = &mut fixture.app;
        // Nothing to draw: only what is kept counts here.
        app.config.lock_clock = false;
        let weight = |weight| ClockLooks {
            weight: Some(weight),
            translucency: None,
        };
        let clear = app.config.lock_clock_translucency;
        app.show_clock_looks(weight(80));
        assert_eq!(app.config.lock_clock_weight, 80);
        assert_eq!(app.config.lock_clock_translucency, clear);

        // What was saved on the way does not take it back.
        let on_the_way = Config {
            lock_clock_weight: 70,
            ..app.config.clone()
        };
        let mut saved = on_the_way.clone();
        app.keep_clock_looks(&mut saved);
        assert_eq!(saved.lock_clock_weight, 80);
        // A while after the last move, the file is right.
        app.lock_clock.shown = Instant::now().checked_sub(MOVING);
        let mut saved = on_the_way;
        app.keep_clock_looks(&mut saved);
        assert_eq!(saved.lock_clock_weight, 70);
        Ok(())
    }
}
