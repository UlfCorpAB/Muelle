//! The desktop clock's life in the dock: whether there is one, where, how it
//! moves with what is on screen, and what the mouse does to it. The window
//! and the drawing are in `crate::clock`.
use super::{
    App, MAIN_WINDOW, MenuItem, MenuRequest, MenuTarget, Outside, lifecycle::main_window, millis,
    preferences::save_settings,
};
use crate::{
    clock::{
        DesktopClock, Front, Key, Pace, Surroundings, Touch, is_quiet,
        placement::{self, Area},
    },
    menu,
    strings::text,
};
use anyhow::Result;
use chrono::Timelike;
use muelle_config::{ClockPlace, ClockSize};
use muelle_core::clock::until_next_minute;
use muelle_shell::{
    desktop_layer::{self, Keeper},
    pins,
    system::{self, Monitor, displays},
    tracker,
};
use std::{sync::atomic::Ordering, time::Duration};
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, WPARAM},
    UI::WindowsAndMessaging::{
        GetSystemMetrics, KillTimer, PostMessageW, SM_CXDRAG, SetTimer, WM_APP,
    },
};

/// The mouse on the clock: a [`Touch`], and where.
pub(super) const TOUCHED: u32 = WM_APP + 120;
/// The order of the windows on screen changed.
pub(super) const REORDERED: u32 = WM_APP + 121;
/// Look at what is around the clock, once a change has settled.
pub(super) const CHECK_TIMER: usize = 30;
/// Move the hands, or put them back in time.
pub(super) const HANDS_TIMER: usize = 31;
/// Find its place again: the work area changed.
pub(super) const PLACE_TIMER: usize = 32;

/// Closing an app brings the desktop to the front for a moment before the
/// next app: long enough not to see it.
const CHECK_DELAY_MS: u32 = 120;
const PLACE_DELAY_MS: u32 = 300;
/// How often the compositor's hands are compared with Windows' time.
const RESYNC: Duration = Duration::from_secs(10 * 60);

const SMALL: u32 = 1;
const MEDIUM: u32 = 2;
const LARGE: u32 = 3;
const SETTINGS: u32 = 4;
const REMOVE: u32 = 5;

/// Windows' own Clock app, and where a click leads on a PC without it.
const CLOCK_APP: &str = "shell:AppsFolder\\Microsoft.WindowsAlarms_8wekyb3d8bbwe!App";
const DATE_SETTINGS: &str = "ms-settings:dateandtime";

#[derive(Default)]
pub(super) struct State {
    /// Dropped before the windows it holds.
    keeper: Option<Keeper>,
    view: Option<DesktopClock>,
    grip: Option<Grip>,
    locked: bool,
    /// The check timer is running.
    checking: bool,
}

/// A press on the clock.
#[derive(Clone, Copy)]
struct Grip {
    pointer: POINT,
    /// Of the clock, when it was pressed.
    corner: (i32, i32),
    dragging: bool,
}

/// Where the clock belongs now.
struct Home {
    key: Key,
    at: (i32, i32),
}

/// Forwards the mouse from the clock's window to the dock.
pub(crate) fn signal(touch: usize, at: u32) {
    // SAFETY: A scalar notification to our own window.
    unsafe {
        let _ = PostMessageW(
            Some(HWND(MAIN_WINDOW.load(Ordering::Relaxed) as *mut _)),
            TOUCHED,
            WPARAM(touch),
            LPARAM(at as i32 as isize),
        );
    }
}

fn set_timer(timer: usize, delay_ms: u32) {
    // SAFETY: A timer on our own window; setting it again starts it over.
    unsafe {
        SetTimer(Some(main_window()), timer, delay_ms, None);
    }
}

fn stop_timer(timer: usize) {
    // SAFETY: Our own timer.
    unsafe {
        let _ = KillTimer(Some(main_window()), timer);
    }
}

/// Called while the dock may be busy: the work area often changes because of
/// the dock itself.
pub(super) fn work_area_changed() {
    set_timer(PLACE_TIMER, PLACE_DELAY_MS);
}

/// Seconds since midnight.
fn time_of_day() -> f64 {
    let now = chrono::Local::now().time();
    f64::from(now.num_seconds_from_midnight()) + f64::from(now.nanosecond()) / 1e9
}

fn area(monitor: &Monitor) -> Area {
    Area {
        left: monitor.work_left,
        top: monitor.work_top,
        right: monitor.work_right,
        bottom: monitor.work_bottom,
        scale: monitor.scale,
    }
}

fn side(size: ClockSize, scale: f32) -> u32 {
    (size.side() as f32 * scale).round() as u32
}

fn save_choice(key: &str, value: serde_json::Value) -> Result<()> {
    muelle_config::update_preferences(
        &muelle_config::default_path(),
        serde_json::Map::from_iter([(key.to_owned(), value)]),
    )?;
    Ok(())
}

impl App {
    /// Makes, removes, moves or redraws the clock to match the settings, the
    /// displays and the theme.
    pub(super) fn sync_clock(&mut self) {
        let done = if self.config.desktop_clock {
            self.put_clock()
        } else {
            self.remove_clock();
            Ok(())
        };
        if let Err(error) = done {
            crate::recovery::graphics_error(&error);
            muelle_shell::log::line(&format!("reloj del escritorio: {error:#}"));
        }
    }

    fn remove_clock(&mut self) {
        self.clock = State {
            locked: self.clock.locked,
            ..State::default()
        };
        for timer in [CHECK_TIMER, HANDS_TIMER, PLACE_TIMER] {
            stop_timer(timer);
        }
    }

    fn put_clock(&mut self) -> Result<()> {
        // It finds its place when it is let go of.
        if self.clock.grip.is_some_and(|grip| grip.dragging) {
            return Ok(());
        }
        let Some(home) = self.clock_home() else {
            // No display for now.
            return Ok(());
        };
        if self.clock.view.is_some() {
            self.fit_clock(&home, false)?;
        } else {
            let clock = DesktopClock::new(&self.gfx, home.key, home.at)?;
            let windows = clock.windows();
            self.clock.view = Some(clock);
            // Before it shows, so that it does not start by fading.
            self.look_around(false)?;
            let keeper = Keeper::start(windows, main_window().0 as isize, REORDERED);
            match keeper {
                Ok(keeper) => self.clock.keeper = Some(keeper),
                Err(error) => {
                    self.remove_clock();
                    return Err(error.into());
                }
            }
            self.time_hands();
        }
        self.clock_surroundings_changed();
        Ok(())
    }

    fn clock_home(&self) -> Option<Home> {
        let place = self
            .config
            .desktop_clock_place
            .clone()
            .unwrap_or_else(placement::initial);
        let monitor = place
            .display
            .as_deref()
            .and_then(|id| displays::selected(&displays::connected(), id))
            .or_else(system::primary_monitor)?;
        let side = side(self.config.desktop_clock_size, monitor.scale);
        Some(Home {
            key: Key {
                side,
                scale: monitor.scale,
                look: crate::appearance::current(),
            },
            at: placement::corner(place.x, place.y, side as i32, area(&monitor)),
        })
    }

    fn fit_clock(&mut self, home: &Home, glide: bool) -> Result<()> {
        let Some(clock) = &mut self.clock.view else {
            return Ok(());
        };
        if clock.redraw(&self.gfx, home.key)? {
            clock.set_pace(&self.gfx, clock.pace(), time_of_day())?;
        }
        if glide {
            clock.glide_to(&self.gfx, home.at)
        } else {
            clock.move_to(home.at)
        }
    }

    /// Something the clock depends on may have changed: another window in
    /// front, moved, opened or closed.
    pub(super) fn clock_surroundings_changed(&mut self) {
        // Not started over: a program that keeps itself on top all the time
        // would put it off for ever.
        if self.clock.view.is_some() && !self.clock.checking {
            self.clock.checking = true;
            set_timer(CHECK_TIMER, CHECK_DELAY_MS);
        }
    }

    pub(super) fn check_clock(&mut self) -> Result<()> {
        stop_timer(CHECK_TIMER);
        self.clock.checking = false;
        self.look_around(true)
    }

    /// Gives the clock the pace and the colour that suit what is on screen.
    fn look_around(&mut self, animate: bool) -> Result<()> {
        let Some(clock) = &mut self.clock.view else {
            return Ok(());
        };
        let open = || {
            self.windows
                .iter()
                .map(|window| window.hwnd)
                .filter(|hwnd| tracker::is_on_screen(*hwnd))
        };
        let foreground = tracker::foreground_window();
        let front = if tracker::is_wallpaper(HWND(foreground as *mut _)) {
            Front::Desktop
        } else if open().any(|hwnd| hwnd == foreground) {
            Front::App
        } else {
            Front::Passing
        };
        let [_, visual] = clock.windows();
        let around = Surroundings {
            hidden: self.clock.locked || !desktop_layer::shows(visual, clock.card(), open()),
            fullscreen: system::monitor_rects()
                .into_iter()
                .any(tracker::foreground_is_fullscreen),
            energy_saver: system::energy_saver_on(),
            animations_off: !system::animations_enabled(),
        };
        let quiet = is_quiet(front, open().next().is_some(), clock.is_quiet());
        let pace = around.pace();
        if pace != clock.pace() {
            clock.set_pace(&self.gfx, pace, time_of_day())?;
            self.time_hands();
        }
        if let Some(clock) = &mut self.clock.view {
            clock.set_quiet(
                &self.gfx,
                quiet,
                animate && pace != Pace::Rest && !around.animations_off,
            )?;
        }
        Ok(())
    }

    /// Next look at the hands, by how they move. A hidden clock looks once a
    /// minute whether it still is, in case Windows did not say.
    fn time_hands(&self) {
        let Some(clock) = self.clock.view.as_ref().filter(|_| !self.clock.locked) else {
            stop_timer(HANDS_TIMER);
            return;
        };
        let wait = match clock.pace() {
            Pace::Sweep => RESYNC,
            // Timers can be a little early.
            Pace::Minutes | Pace::Rest => {
                until_next_minute(time_of_day()) + Duration::from_millis(30)
            }
        };
        set_timer(HANDS_TIMER, millis(wait));
    }

    pub(super) fn move_hands(&mut self) -> Result<()> {
        self.look_around(true)?;
        if let Some(clock) = &mut self.clock.view
            && clock.pace() != Pace::Rest
        {
            clock.set_pace(&self.gfx, clock.pace(), time_of_day())?;
        }
        self.time_hands();
        Ok(())
    }

    pub(super) fn clock_locked(&mut self, locked: bool) -> Result<()> {
        self.clock.locked = locked;
        self.move_hands()
    }

    /// Explorer started over, with a new desktop.
    pub(super) fn settle_clock(&mut self) {
        if let Some(keeper) = &self.clock.keeper {
            keeper.settle();
        }
        self.clock_surroundings_changed();
    }

    pub(super) fn refresh_clock_backdrop(&self) -> Result<()> {
        match &self.clock.view {
            Some(clock) => clock.refresh_backdrops(&self.gfx),
            None => Ok(()),
        }
    }

    pub(super) fn clock_touched(&mut self, touch: usize, at: POINT) -> Result<Option<Outside>> {
        let (Some(touch), Some(clock)) = (Touch::from_message(touch), &mut self.clock.view) else {
            return Ok(None);
        };
        match touch {
            Touch::Press => {
                self.clock.grip = Some(Grip {
                    pointer: at,
                    corner: clock.at(),
                    dragging: false,
                });
            }
            Touch::Move => self.drag_clock(at)?,
            Touch::Release => match self.clock.grip.take() {
                Some(grip) if grip.dragging => self.drop_clock(at)?,
                Some(_) => {
                    let installed = pins::app_exists(CLOCK_APP);
                    let target = if installed { CLOCK_APP } else { DATE_SETTINGS };
                    return Ok(Some(Outside::Open(target.to_owned())));
                }
                None => {}
            },
            Touch::Cancel => {
                if let Some(grip) = self.clock.grip.take()
                    && grip.dragging
                {
                    clock.glide_to(&self.gfx, grip.corner)?;
                    clock.lift(&self.gfx, false)?;
                }
            }
            Touch::Menu if !self.menu_open && self.clock.grip.is_none() => {
                return Ok(Some(self.clock_menu(at)));
            }
            Touch::Menu => {}
        }
        Ok(None)
    }

    fn drag_clock(&mut self, at: POINT) -> Result<()> {
        let (Some(grip), Some(clock)) = (&mut self.clock.grip, &mut self.clock.view) else {
            return Ok(());
        };
        let (dx, dy) = (at.x - grip.pointer.x, at.y - grip.pointer.y);
        if !grip.dragging {
            // SAFETY: Read-only system metric.
            let slack = unsafe { GetSystemMetrics(SM_CXDRAG) }.max(4);
            if dx.abs() < slack && dy.abs() < slack {
                return Ok(());
            }
            grip.dragging = true;
            clock.lift(&self.gfx, true)?;
        }
        let Some(monitor) = system::monitor_at(at) else {
            return Ok(());
        };
        clock.move_to(placement::within(
            (grip.corner.0 + dx, grip.corner.1 + dy),
            clock.key().side as i32,
            area(&monitor),
        ))
    }

    /// Lines the clock up where it was dropped, and remembers the place.
    fn drop_clock(&mut self, at: POINT) -> Result<()> {
        self.drag_clock(at)?;
        let Some(clock) = &self.clock.view else {
            return Ok(());
        };
        if let Some(monitor) = system::monitor_at(at) {
            let side = side(self.config.desktop_clock_size, monitor.scale);
            let (x, y) = placement::nearest(clock.at(), side as i32, area(&monitor));
            let display = displays::connected()
                .into_iter()
                .find(|display| display.monitor.screen == monitor.screen)
                .map(|display| display.id);
            self.config.desktop_clock_place = Some(ClockPlace { display, x, y });
            save_settings(&self.roster, &self.config);
        }
        if let Some(home) = self.clock_home() {
            self.fit_clock(&home, true)?;
        }
        if let Some(clock) = &self.clock.view {
            clock.lift(&self.gfx, false)?;
        }
        self.clock_surroundings_changed();
        Ok(())
    }

    fn clock_menu(&self, at: POINT) -> Outside {
        let t = text();
        let size = |command, label: &str, size| MenuItem::Action {
            command,
            label: label.to_owned(),
            checked: self.config.desktop_clock_size == size,
            enabled: true,
            icon: None,
        };
        Outside::Menu(MenuRequest {
            gfx: self.gfx.clone(),
            target: MenuTarget::Clock,
            items: vec![
                size(SMALL, t.clock_small, ClockSize::Small),
                size(MEDIUM, t.clock_medium, ClockSize::Medium),
                size(LARGE, t.clock_large, ClockSize::Large),
                MenuItem::Separator,
                MenuItem::action(SETTINGS, t.settings),
                MenuItem::Separator,
                MenuItem::action(REMOVE, t.clock_remove),
            ],
            anchor: at,
            placement: menu::Placement::Below,
            look: crate::appearance::current(),
        })
    }

    pub(super) fn clock_command(&mut self, command: u32) -> Result<Option<Outside>> {
        let size = match command {
            SMALL => ClockSize::Small,
            MEDIUM => ClockSize::Medium,
            LARGE => ClockSize::Large,
            SETTINGS => return Ok(Some(Outside::OpenSettings)),
            REMOVE => {
                save_choice("desktopClock", serde_json::Value::Bool(false))?;
                self.config.desktop_clock = false;
                self.sync_clock();
                return Ok(None);
            }
            _ => return Ok(None),
        };
        save_choice("desktopClockSize", serde_json::to_value(size)?)?;
        self.config.desktop_clock_size = size;
        self.sync_clock();
        Ok(None)
    }
}
