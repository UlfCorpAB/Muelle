//! Window tracking, restore/minimize flights and Alt+Tab following.

use std::{sync::atomic::Ordering, time::Instant};

use anyhow::Result;
use muelle_core::bounce;
use muelle_shell::{
    launcher, log, status,
    system::{animations_enabled, set_window_transitions},
    tracker::{self, CornerPress},
};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VIRTUAL_KEY, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_LWIN, VK_MENU,
            VK_RIGHT, VK_RWIN, VK_SHIFT, VK_TAB, VK_UP,
        },
        WindowsAndMessaging::{
            EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, GetWindowThreadProcessId, KillTimer, SetTimer,
            WINEVENT_OUTOFCONTEXT,
        },
    },
};

use crate::{
    flight::{Armed, Flight, Minimizing, Placement as FlightPlacement},
    menubar::PlayingClick,
    press_watch::PressWatch,
    shell_work::{self, Action as ShellAction},
};

use super::{
    ARM_HOOK, ARM_PRESS_MS, ARM_RELEASE_MS, ARM_TIMER, ARMED_WINDOW, App, HIDE_TIMER, LAST_FRONT,
    MISSED_PRESS, Outside, Role, SWITCHER_APPEAR, SWITCHER_ECHO, SWITCHER_POLL_MS, SWITCHER_TIMER,
    SwitcherFollow,
    events::on_win_event,
    feedback::active_attention_window,
    preferences::{explorer_id, save_settings},
    window_id,
};

/// Where the switcher's selection lands once the windows marked `false` in
/// `alive` close: it stays at the same place in the list (the next window
/// takes the closed one's place), or on the new last one. `None` if none is
/// left.
pub(super) fn selection_after_closing(index: usize, alive: &[bool]) -> Option<usize> {
    let left = alive.iter().filter(|&&on| on).count();
    if left == 0 {
        return None;
    }
    let closed_before = alive[..index.min(alive.len())]
        .iter()
        .filter(|&&on| !on)
        .count();
    Some((index - closed_before).min(left - 1))
}

/// Asks Spotify, off the dock's thread, which artist is playing `title` and
/// opens their page there; a search for `artist` when Spotify cannot say
/// (not connected, offline, or already playing something else). The names
/// are never logged.
fn open_artist_page(title: String, artist: String) {
    let spawned = std::thread::Builder::new()
        .name("muelle-spotify".into())
        .spawn(move || {
            let page = match muelle_spotify::artist_page(&title) {
                Ok(page) => page,
                Err(muelle_spotify::Error::NotConnected) => None,
                Err(error) => {
                    log::line(&format!("spotify: {error}; se busca al artista"));
                    None
                }
            };
            let link = page.unwrap_or_else(|| muelle_spotify::search_link(&artist));
            if let Err(error) = shell_work::dispatch(ShellAction::Open { id: link }) {
                log::line(&format!("spotify: enlace no abierto: {error:#}"));
            }
        });
    if let Err(error) = spawned {
        log::line(&format!("spotify: {error}"));
    }
}

impl App {
    /// Screen rectangle, at rest and with the window's aspect ratio, where a
    /// minimized window lives in the dock: its app's icon, or its own
    /// thumbnail slot with "show minimized windows". The genie flies into it
    /// and back out of it.
    pub(super) fn minimized_slot(&self, hwnd: isize, aspect: f32) -> Option<RECT> {
        let stage = self.stage.as_ref()?;
        let id = if !self.config.show_minimized {
            self.windows
                .iter()
                .find(|window| window.hwnd == hwnd)?
                .app_id
                .clone()
        } else {
            window_id(hwnd)
        };
        // An app in a group lives in its group's icon.
        let index = self
            .entries
            .iter()
            .position(|entry| entry.id.as_deref() == Some(id.as_str()))
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|entry| entry.members.contains(&id))
            })?;
        let rect = stage.frame.rect(stage.layout.slots.get(index)?.rect);
        let (width, height) = if aspect >= 1.0 {
            (rect.width, rect.width / aspect)
        } else {
            (rect.height * aspect, rect.height)
        };
        let left = rect.x + (rect.width - width) / 2.0;
        let top = rect.y + (rect.height - height) / 2.0;
        Some(RECT {
            left: left as i32,
            top: top as i32,
            right: (left + width) as i32,
            bottom: (top + height) as i32,
        })
    }

    /// A window starts minimizing: put it in the dock right away and fly it there.
    pub(super) fn on_minimize_start(&mut self, hwnd: isize) -> Result<()> {
        let armed = self.armed.take_if(|armed| armed.hwnd == hwnd);
        self.disarm();
        if armed.is_none() {
            self.note_missed_press(hwnd);
        }
        if self.fullscreen
            || self.minimized.contains(&hwnd)
            || !self.windows.iter().any(|window| window.hwnd == hwnd)
        {
            return Ok(());
        }
        // The window has already vanished (its system transition is off).
        // Its stand-in is up already if the dock saw this coming; otherwise
        // it goes up before anything else, or the desktop shows.
        match armed {
            Some(armed) if self.flights.is_empty() => {
                if let Some(flight) = Flight::launch(armed, self.config.genie_speed.seconds()) {
                    self.flights.push(flight);
                    self.last_frame = Instant::now();
                }
            }
            _ => self.show_stand_ins(&[hwnd]),
        }
        // Flying into its app's icon, the slot is known already: the strips
        // can leave before the dock is rebuilt.
        self.aim_flights();
        self.take_off_ready();
        self.minimized.push(hwnd);
        self.sync_thumbnails();
        self.refresh()?;
        self.aim_flights();
        self.take_off_ready();
        Ok(())
    }

    /// Starts every minimize flight whose slot and copy are both ready.
    pub(super) fn take_off_ready(&mut self) {
        let gfx = &self.gfx;
        for flight in &mut self.flights {
            flight.take_off_if_ready(gfx);
        }
    }

    fn genie_can_start(&self) -> bool {
        self.config.genie && animations_enabled() && self.flights.is_empty() && !self.fullscreen
    }

    /// The left button went down (`pressed`) or up anywhere on screen (see
    /// `press_watch`). On a window's minimize button, the window goes when it
    /// is released, so its genie gets ready now; once released anywhere, the
    /// minimize comes at once or not at all.
    pub(super) fn on_screen_press(&mut self, pressed: bool, point: POINT) -> Result<()> {
        if !pressed {
            if self.armed.is_some() {
                // SAFETY: Timer on our own window.
                unsafe { SetTimer(Some(self.input), ARM_TIMER, ARM_RELEASE_MS, None) };
            }
            return Ok(());
        }
        if self.armed.is_some() || !self.genie_can_start() {
            return Ok(());
        }
        match tracker::corner_press(point) {
            Some(CornerPress::Minimize(hwnd)) => self.arm_minimize(hwnd, ARM_PRESS_MS),
            Some(other) => self.missed_press = Some((other, Instant::now())),
            None => {}
        }
        Ok(())
    }

    /// Notes in the log a window that minimized right after a press in its
    /// corner that was not taken for its minimize button: where that app
    /// keeps its button, to recognize it next time.
    fn note_missed_press(&mut self, minimized: isize) {
        let Some((
            CornerPress::Other {
                hwnd,
                left,
                down,
                hit,
            },
            at,
        )) = self.missed_press.take()
        else {
            return;
        };
        if hwnd == minimized && at.elapsed() < MISSED_PRESS {
            muelle_shell::log::line(&format!(
                "genio sin aviso: {} se minimizó tras una pulsación a {left} px del borde \
                 derecho y {down} px del superior (respuesta {hit:?})",
                tracker::window_class(hwnd)
            ));
        }
    }

    /// Gets the genie of `hwnd` ready before the window goes: its stand-in
    /// covers it, looking just like it, and the screen copy starts (see
    /// [`Armed`]). Taken down if the window has not started minimizing
    /// within `limit_ms`, or if it moves, closes or opens another window
    /// meanwhile.
    pub(super) fn arm_minimize(&mut self, hwnd: isize, limit_ms: u32) {
        self.disarm();
        if !self.genie_can_start()
            || self.minimized.contains(&hwnd)
            || !self.windows.iter().any(|window| window.hwnd == hwnd)
        {
            return;
        }
        let Some(screen) = self.stage.as_ref().map(|stage| stage.key.screen) else {
            return;
        };
        let Some(frame) = tracker::rect_on_screen(hwnd) else {
            return;
        };
        self.armed = Armed::new(
            &self.gfx,
            Minimizing {
                hwnd,
                frame,
                screen,
                edge: self.position(),
                below: self.visual,
            },
        );
        if self.armed.is_none() {
            return;
        }
        ARMED_WINDOW.store(hwnd, Ordering::Relaxed);
        // SAFETY: Timer on our own window; the hook only watches the armed
        // window's app and is removed by `disarm`.
        unsafe {
            SetTimer(Some(self.input), ARM_TIMER, limit_ms, None);
            let mut process = 0;
            GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut process));
            let hook = SetWinEventHook(
                EVENT_OBJECT_DESTROY,
                EVENT_OBJECT_HIDE,
                None,
                Some(on_win_event),
                process,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            ARM_HOOK.store(hook.0 as isize, Ordering::Relaxed);
        }
    }

    /// Takes down a genie armed for a minimize that did not come.
    pub(super) fn disarm(&mut self) {
        self.armed = None;
        ARMED_WINDOW.store(0, Ordering::Relaxed);
        let hook = ARM_HOOK.swap(0, Ordering::Relaxed);
        // SAFETY: Our own timer, and the hook `arm_minimize` set, removed once.
        unsafe {
            let _ = KillTimer(Some(self.input), ARM_TIMER);
            if hook != 0 {
                let _ = UnhookWinEvent(HWINEVENTHOOK(hook as *mut _));
            }
        }
    }

    /// Watches presses only while a press on a minimize button can start a
    /// genie: never while an app has the screen to itself (a game), where
    /// every movement of the mouse would pass through the dock.
    pub(super) fn sync_press_watch(&mut self) {
        let wanted = self.config.genie && animations_enabled() && !self.fullscreen;
        if wanted && self.press_watch.is_none() {
            self.press_watch = PressWatch::start(self.input)
                .inspect_err(|error| muelle_shell::log::line(&format!("{error:#}")))
                .ok();
        } else if !wanted {
            self.press_watch = None;
        }
    }

    /// The dock minimizes `windows` itself: the genie of the one in front is
    /// made ready first, and that window goes first.
    pub(super) fn minimizing(&mut self, mut windows: Vec<isize>) -> Outside {
        let front = tracker::foreground_window();
        if let Some(index) = windows.iter().position(|&hwnd| hwnd == front) {
            windows[..=index].rotate_right(1);
            self.arm_minimize(front, ARM_RELEASE_MS);
        }
        Outside::Minimize(windows)
    }

    /// Live thumbnails exist only for minimized windows shown in the dock:
    /// none while they hide in their app's icon, so DWM draws nothing extra.
    pub(super) fn sync_thumbnails(&mut self) {
        let shown: &[isize] = if self.config.show_minimized {
            &self.minimized
        } else {
            &[]
        };
        self.thumbnails.sync(shown);
    }

    /// Turns off the system's transitions for every tracked window. Windows
    /// starts its own minimize animation before the dock hears about the
    /// minimize, and it cannot be cancelled afterwards, so it has to be off in
    /// advance for the genie to be the only animation. The cost: those windows
    /// also lose the system's maximize and close animations while the dock runs.
    pub(super) fn calm_windows(&mut self) {
        self.sync_press_watch();
        if !self.config.genie || !animations_enabled() {
            return;
        }
        let windows = &self.windows;
        self.calmed
            .retain(|hwnd| windows.iter().any(|window| window.hwnd == *hwnd));
        for window in windows {
            if !self.calmed.contains(&window.hwnd) {
                set_window_transitions(window.hwnd, false);
                self.calmed.push(window.hwnd);
            }
        }
    }

    pub(super) fn restore_transitions(&mut self) {
        for hwnd in self.calmed.drain(..) {
            set_window_transitions(hwnd, true);
        }
    }

    /// Brings windows to the front. A minimized one flies out of the dock if
    /// it flew in; otherwise it gets its system transitions back first, so it
    /// returns with the system's restore animation (the next `sync` turns
    /// them off again).
    pub(crate) fn activating(&mut self, windows: Vec<isize>) -> Option<Outside> {
        if self.start_restore_flight(&windows) {
            // `tick` restores the window when the genie reaches full size.
            return None;
        }
        for hwnd in &windows {
            if self.minimized.contains(hwnd) {
                set_window_transitions(*hwnd, true);
                self.calmed.retain(|calmed| calmed != hwnd);
            }
        }
        Some(Outside::Activate(windows))
    }

    /// The player's artwork, title or artist was clicked, on the bar at
    /// `mirror` or the primary one: shows the window the song plays in, or
    /// opens the app if it has none (Spotify closed to the notification
    /// area). The artist, when Spotify plays, opens their page there.
    pub(super) fn open_playing(
        &mut self,
        mirror: Option<HWND>,
        click: PlayingClick,
    ) -> Result<Option<Outside>> {
        let PlayingClick {
            source,
            title,
            artist,
        } = click;
        let windows = source.windows(&self.windows, &title);
        let outside = if let Some(artist) = artist.filter(|artist| !artist.is_empty()) {
            // Spotify comes forward now, and its artist page follows once
            // Spotify has said who that is. Without a window, the page opens
            // Spotify itself.
            open_artist_page(title, artist);
            if windows.is_empty() {
                None
            } else {
                self.activating(windows)
            }
        } else if !windows.is_empty() {
            self.activating(windows)
        } else if let Some(id) = source.opens() {
            if (self.entries.iter()).any(|entry| entry.id.as_deref() == Some(id)) {
                self.start_bounce(id.to_owned(), None);
            }
            Some(Outside::Open(id.to_owned()))
        } else {
            muelle_shell::log::line(&format!("app del reproductor no encontrada: {source:?}"));
            return Ok(None);
        };
        if let Some(bar) = &mut self.menubar {
            match mirror {
                Some(hwnd) => {
                    bar.with_bar(&self.gfx, hwnd.0 as isize, |bar| {
                        bar.dismiss_island(&self.gfx)
                    })?;
                }
                None => bar.dismiss_island(&self.gfx)?,
            }
        }
        Ok(outside)
    }

    /// Flies out of the dock the window that activating `windows` would
    /// restore. `false` if the genie does not apply and the caller must
    /// restore it directly.
    pub(super) fn start_restore_flight(&mut self, windows: &[isize]) -> bool {
        if !self.config.genie || !animations_enabled() {
            return false;
        }
        // Activation restores a window only when all of them are minimized,
        // and then only the first.
        let Some(&hwnd) = windows.first() else {
            return false;
        };
        // The tracker can lag behind a rapid restore/minimize. Never play an
        // old snapshot over a window that is already visible again.
        if !windows.iter().all(|window| unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsIconic(HWND(*window as *mut _)).as_bool()
        }) {
            return false;
        }
        // From here on the window comes back with Windows' own animation
        // instead: worth a line in the log.
        let without = |why: &str| {
            muelle_shell::log::line(&format!("restaurar sin genio: {why}"));
            false
        };
        if !self.flights.is_empty() {
            return without("otra animación en curso");
        }
        let Some(position) = self.snapshots.iter().position(|(owner, _)| *owner == hwnd) else {
            // Minimized before the dock started, all at once (Win+D), or
            // pushed out by the pictures of windows minimized since.
            return without(&format!(
                "sin imagen guardada ({} guardadas)",
                self.snapshots.len()
            ));
        };
        let Some(screen) = self.stage.as_ref().map(|stage| stage.key.screen) else {
            return false;
        };
        let flight = self.snapshots.get(position).and_then(|(_, snapshot)| {
            let slot = self.minimized_slot(hwnd, snapshot.aspect())?;
            Flight::restore(
                &self.gfx,
                hwnd,
                snapshot,
                slot,
                FlightPlacement {
                    screen,
                    edge: self.position(),
                    behind: (!self.config.show_minimized).then_some(self.visual),
                },
                self.config.genie_speed.seconds(),
            )
        });
        let Some(flight) = flight else {
            return without("sin hueco en el dock o la imagen no sirve");
        };
        self.snapshots.remove(position);
        self.flights.push(flight);
        self.last_frame = Instant::now();
        true
    }

    pub(super) fn start_flights(&mut self, windows: &[isize]) {
        self.show_stand_ins(windows);
        self.aim_flights();
    }

    /// Gives each new minimize flight its slot, now that the dock shows it.
    pub(super) fn aim_flights(&mut self) {
        let slots: Vec<(usize, Option<RECT>)> = self
            .flights
            .iter()
            .enumerate()
            .filter(|(_, flight)| flight.needs_aim())
            .map(|(index, flight)| (index, self.minimized_slot(flight.hwnd, flight.aspect())))
            .collect();
        for (index, slot) in slots {
            if let (Some(slot), Some(flight)) = (slot, self.flights.get_mut(index)) {
                flight.aim(&self.gfx, slot);
                if !self.config.show_minimized {
                    flight.tuck_under(self.visual);
                }
            }
        }
    }

    pub(super) fn show_stand_ins(&mut self, windows: &[isize]) {
        // Respect "Animation effects" being turned off in Windows settings.
        // One genie at a time: minimizing everything at once (Win+D) would
        // otherwise take a screen snapshot per window.
        if !self.config.genie || !animations_enabled() || !self.flights.is_empty() {
            return;
        }
        let Some(screen) = self.stage.as_ref().map(|stage| stage.key.screen) else {
            return;
        };
        for &hwnd in windows {
            let last_seen = self.last_rects.get(&hwnd).copied();
            let Some(frame) = tracker::rect_before_minimize(hwnd, last_seen) else {
                continue;
            };
            let minimizing = Minimizing {
                hwnd,
                frame,
                screen,
                edge: self.position(),
                below: self.visual,
            };
            if let Some(flight) =
                Flight::start(&self.gfx, minimizing, self.config.genie_speed.seconds())
            {
                self.flights.push(flight);
                self.last_frame = Instant::now();
                break;
            }
        }
    }

    /// Alt+Tab (or Task View) opened: an auto-hidden dock comes up to show
    /// the open apps until the switcher closes. It cannot follow the
    /// selection: Windows 11's switcher reports it to no one (no accessible
    /// focus, selection or name on its items; checked with MSAA and UIA).
    pub(super) fn task_switcher_opened(&mut self) -> Result<()> {
        // Only Alt+Tab (and Ctrl+Alt+Tab). Task View shares the switcher's
        // window, and on Windows 11 its virtual desktops sit along the
        // bottom edge, where the dock would cover them.
        // SAFETY: Read-only keyboard state query.
        let alt = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 };
        // After it closes, Windows sometimes hands the focus back to the
        // switcher's hidden window for a moment: not a new Alt+Tab.
        let echo = self
            .switch_ended
            .is_some_and(|ended| ended.elapsed() < SWITCHER_ECHO)
            && tracker::task_switcher_state() != Some(true);
        if self.switching || !alt || echo {
            return Ok(());
        }
        self.switching = true;
        self.close_preview();
        self.close_group_view();
        self.flights.clear();
        self.disarm();
        self.switch_started = Instant::now();
        // SAFETY: Timers on our own window.
        unsafe {
            SetTimer(Some(self.input), SWITCHER_TIMER, SWITCHER_POLL_MS, None);
            let _ = KillTimer(Some(self.input), HIDE_TIMER);
        }
        if self.config.hides_automatically() && !self.fullscreen {
            self.slide.target = 0.0;
            self.last_frame = Instant::now();
            self.place_windows()?;
            self.render()?;
        }
        if let Err(error) = self.start_following() {
            eprintln!("muelle: Alt+Tab: {error:#}");
        }
        Ok(())
    }

    pub(super) fn check_task_switcher(&mut self) -> Result<()> {
        let open = match tracker::task_switcher_state() {
            Some(shown) => shown || self.switch_started.elapsed() < SWITCHER_APPEAR,
            None => false,
        };
        if open {
            return self.follow_selection();
        }
        self.switching = false;
        self.switch_ended = Some(Instant::now());
        // SAFETY: Our own timer.
        unsafe {
            let _ = KillTimer(Some(self.input), SWITCHER_TIMER);
        }
        self.stop_following()?;
        self.hide_if_unused()
    }

    /// Starts following the switcher's selection, when it can be known:
    /// opened with Alt+Tab, and listing exactly this desktop's windows.
    ///
    /// Windows does not say which item is selected, so it is worked out the
    /// way the switcher moves: it lists the windows from the most recently
    /// used, starts on the second (the last with Alt+Shift+Tab), and each Tab
    /// moves one ahead, Shift+Tab one back.
    pub(super) fn start_following(&mut self) -> Result<()> {
        // SAFETY: Read-only keyboard state queries.
        let (alt, win, shift) = unsafe {
            (
                GetAsyncKeyState(i32::from(VK_MENU.0)) < 0,
                GetAsyncKeyState(i32::from(VK_LWIN.0)) < 0
                    || GetAsyncKeyState(i32::from(VK_RWIN.0)) < 0,
                GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0,
            )
        };
        if !alt || win {
            return Ok(());
        }
        // Topmost first, which is the order of last use.
        let order: Vec<isize> = self
            .tracker
            .list()
            .iter()
            .map(|window| window.hwnd)
            .collect();
        let edge_open = self.windows.iter().any(|window| {
            muelle_shell::browser_profiles::program(&window.app_id)
                .is_some_and(|program| program.ends_with("\\msedge.exe"))
        });
        if order.len() < 2 || status::alt_tab_lists_more_than_windows(edge_open) {
            return Ok(());
        }
        // Opened from the desktop or another unlisted window, the switcher
        // starts on the first window rather than the second.
        let from_listed = order.first() == Some(&LAST_FRONT.load(Ordering::Relaxed));
        let index = match (shift, from_listed) {
            (true, _) => order.len() - 1,
            (false, true) => 1,
            (false, false) => 0,
        };
        self.follow = Some(SwitcherFollow {
            order,
            index,
            // The Tab that opened the switcher is still down: not a new press.
            tab_down: true,
        });
        self.point_at_selection()
    }

    /// Moves the selection with each Tab press. Arrow keys can change it in
    /// ways that cannot be followed: the highlight then goes away rather
    /// than point at the wrong app.
    pub(super) fn follow_selection(&mut self) -> Result<()> {
        let Some(follow) = &mut self.follow else {
            return Ok(());
        };
        let down = |key: VIRTUAL_KEY| {
            // SAFETY: Read-only keyboard state query.
            unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
        };
        // Only these move the selection in ways that cannot be followed. A
        // click on an item switches to it and closes the switcher; a click
        // anywhere else, or moving the pointer, leaves the selection alone.
        let lost = [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_HOME, VK_END]
            .into_iter()
            .any(down);
        if lost {
            return self.stop_following();
        }
        // A window closed from the switcher (its "x", or Delete) leaves the
        // list, and the switcher keeps the selection on the same place.
        let before = follow.order.len();
        let index = follow.index;
        let alive: Vec<bool> = follow
            .order
            .iter()
            .map(|&hwnd| {
                let window = HWND(hwnd as *mut _);
                // SAFETY: Read-only queries; a closed window simply fails them.
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(window)).as_bool()
                        && windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(window)
                            .as_bool()
                }
            })
            .collect();
        let mut position = 0;
        follow.order.retain(|_| {
            position += 1;
            alive[position - 1]
        });
        let closed = follow.order.len() != before;
        let Some(selected) = selection_after_closing(index, &alive) else {
            return self.stop_following();
        };
        follow.index = selected;
        let tab = down(VK_TAB);
        let pressed = tab && !follow.tab_down;
        follow.tab_down = tab;
        if !pressed {
            return if closed {
                self.point_at_selection()
            } else {
                Ok(())
            };
        }
        let count = follow.order.len();
        follow.index = if down(VK_SHIFT) {
            (follow.index + count - 1) % count
        } else {
            (follow.index + 1) % count
        };
        self.point_at_selection()
    }

    /// Magnifies the dock icon of the selected window, as if the pointer
    /// rested on it, and shows its name.
    pub(super) fn point_at_selection(&mut self) -> Result<()> {
        let Some(follow) = &self.follow else {
            return Ok(());
        };
        let selected = follow.order[follow.index];
        let window_entry = window_id(selected);
        let app = self
            .windows
            .iter()
            .find(|window| window.hwnd == selected)
            .map(|window| window.app_id.clone());
        let index = self
            .entries
            .iter()
            .position(|entry| entry.id.as_deref() == Some(window_entry.as_str()))
            .or_else(|| {
                let app = app?;
                self.entries
                    .iter()
                    .position(|entry| entry.role == Role::App && entry.id.as_ref() == Some(&app))
                    .or_else(|| {
                        self.entries
                            .iter()
                            .position(|entry| entry.members.contains(&app))
                    })
            });
        let Some(index) = index else {
            // Open on another display only: it is not in this dock, but the
            // next one may be.
            return self.stop_pointing();
        };
        let Some(stage) = &self.stage else {
            return self.stop_following();
        };
        let Some(slot) = stage.layout.slots.get(index) else {
            return self.stop_following();
        };
        if self.hovering {
            return Ok(());
        }
        let along = slot.rect.x + slot.rect.width / 2.0;
        self.aim(along, 0.0);
        self.pointed = true;
        self.amount.target = 1.0;
        self.last_frame = Instant::now();
        self.render()
    }

    pub(super) fn stop_following(&mut self) -> Result<()> {
        self.follow = None;
        self.stop_pointing()
    }

    /// The magnifier lets go of the icon it rested on in Alt+Tab.
    fn stop_pointing(&mut self) -> Result<()> {
        if !self.pointed {
            return Ok(());
        }
        self.pointed = false;
        if !self.hovering {
            self.amount.target = 0.0;
            self.last_frame = Instant::now();
        }
        self.render()
    }

    pub(super) fn windows_of(&self, id: &str) -> Vec<isize> {
        self.windows
            .iter()
            .filter(|window| window.app_id == id)
            .map(|window| window.hwnd)
            .collect()
    }

    /// Refreshes open windows and recomposes the dock if anything changed.
    pub(super) fn sync(&mut self) -> Result<()> {
        let attention_changed = self.read_windows();
        if self
            .preview
            .as_ref()
            .is_some_and(|view| !view.matches(&self.shown_windows(&view.app_id)))
        {
            self.close_preview();
        }
        let windows = &self.windows;
        self.last_rects
            .retain(|hwnd, _| windows.iter().any(|window| window.hwnd == *hwnd));
        let tracked: Vec<isize> = self.windows.iter().map(|window| window.hwnd).collect();
        for hwnd in tracked {
            self.remember_rect(hwnd);
        }
        self.calm_windows();
        self.count_started_apps();
        let recent_before = self.roster.recent().to_vec();
        let mut refined = false;
        for window in &self.windows {
            if let Some(profile) = muelle_shell::browser_profiles::Profile::parse(&window.app_id)
                && profile.is_default()
            {
                refined |= self.roster.refine_pin(&profile.executable, &window.app_id);
            }
        }
        let mut changed = refined
            | self
                .roster
                .sync(self.windows.iter().map(|window| window.app_id.as_str()));
        // A window first seen before its profile properties were ready must
        // not leave a second, generic browser icon in the recent-app section.
        for window in &self.windows {
            if let Some(profile) = muelle_shell::browser_profiles::Profile::parse(&window.app_id) {
                changed |= self.roster.forget_recent(&profile.executable);
            }
        }
        if !self.config.pin_explorer {
            self.roster.forget_recent(&explorer_id());
        }
        if refined || self.roster.recent() != recent_before.as_slice() {
            save_settings(&self.roster, &self.config);
        }

        // The launching app has opened a window, so finish its current bounce.
        let now = Instant::now();
        for (id, bounce) in &mut self.bounces {
            if bounce.until.is_none() && self.roster.is_running(id) {
                let elapsed = now.duration_since(bounce.start).as_secs_f32();
                bounce.until = Some(bounce::end_of_hop(elapsed));
            }
        }

        let minimized_before = self.minimized.clone();
        let now_minimized: Vec<isize> = self
            .windows
            .iter()
            .filter(|window| window.minimized)
            .map(|window| window.hwnd)
            .collect();
        // A window still flying in was added at minimize start and may not
        // report as minimized yet.
        let flights = &self.flights;
        self.minimized.retain(|hwnd| {
            now_minimized.contains(hwnd) || flights.iter().any(|flight| flight.hwnd == *hwnd)
        });
        for hwnd in now_minimized {
            if !self.minimized.contains(&hwnd) {
                self.minimized.push(hwnd);
            }
        }
        self.sync_thumbnails();
        let minimized = &self.minimized;
        self.snapshots.retain(|(hwnd, _)| minimized.contains(hwnd));

        if changed || self.minimized != minimized_before {
            self.refresh()?;
        } else if self.stage.is_some() && self.displays.several() {
            // Another window of an open app, or one now on another display.
            self.refresh_dock()?;
        }
        let newly_minimized: Vec<isize> = self
            .minimized
            .iter()
            .copied()
            .filter(|hwnd| !minimized_before.contains(hwnd))
            .collect();
        if self.started && !self.fullscreen {
            self.start_flights(&newly_minimized);
        }
        self.started = true;
        if attention_changed {
            self.sync_badge_visuals()?;
            self.render()?;
        }
        // A foreground-window change may mean an app entered or exited full-screen mode.
        self.update_fullscreen()
    }

    pub(super) fn on_foreground_changed(&mut self) -> Result<()> {
        self.close_preview();
        let foreground = tracker::foreground_window();
        let identity_changed = self.tracker.refresh_browser(foreground);
        self.flights.retain(|flight| flight.is_current(foreground));
        if identity_changed {
            // A late browser/PWA identity changes grouping, not only z-order.
            // Reuse normal roster reconciliation instead of waiting for a new window.
            return self.sync();
        }
        // The app roster can stay identical while its windows change z-order.
        // Refresh their order so the next dock activation selects the actual
        // most recently used window rather than a stale group leader.
        let attention_changed = self.read_windows();
        #[cfg(feature = "recover-browser-z-order")]
        tracker::recover_browser_z_order(&self.windows, foreground);
        self.update_fullscreen()?;
        // One brought from another display comes to the front there.
        self.follow_moved_windows()?;
        if attention_changed {
            self.sync_badge_visuals()?;
            self.render()?;
        }
        Ok(())
    }

    /// The hidden taskbar got the focus (see `taskbar::is_hidden`): it goes
    /// to the window in front instead, or to the desktop when none is left,
    /// so that no tooltip of the invisible taskbar shows (issue #48).
    pub(super) fn leave_hidden_taskbar(&mut self) -> Result<()> {
        // WinEvent delivery is asynchronous; a newer app activation wins.
        if !muelle_shell::taskbar::is_hidden(HWND(tracker::foreground_window() as *mut _))
            || launcher::opening_hidden_icons()
        {
            return Ok(());
        }
        muelle_shell::taskbar::dismiss_hidden_tooltips();
        self.on_foreground_changed()?;
        let windows: Vec<isize> = self.windows.iter().map(|window| window.hwnd).collect();
        launcher::focus_front_or_desktop(&windows);
        Ok(())
    }

    pub(super) fn read_windows(&mut self) -> bool {
        self.windows = self
            .tracker
            .list_with_workspaces(self.config.show_other_workspaces);
        let changed = muelle_shell::browser_profiles::take_changed();
        for id in &changed {
            self.icons.invalidate(id);
            let _ = self.icons.get(id, "");
        }
        self.preview_order.update(&self.windows);
        let pruned = self
            .attention
            .retain(|hwnd| self.windows.iter().any(|window| window.hwnd == hwnd));
        self.attention.acknowledge(active_attention_window(
            &self.windows,
            tracker::foreground_window(),
        )) || pruned
    }

    /// Notes where `hwnd` is on screen. A maximized window forgets it: its
    /// rectangle then comes from the work area, and a stale one from before
    /// could be taken after it is un-maximized.
    pub(super) fn remember_rect(&mut self, hwnd: isize) {
        match tracker::screen_rect(hwnd) {
            Some((_, false)) => {
                if let Some(rect) = tracker::visible_rect(hwnd) {
                    self.last_rects.insert(hwnd, rect);
                }
            }
            Some((_, true)) => {
                self.last_rects.remove(&hwnd);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod switcher_tests {
    use super::selection_after_closing;

    #[test]
    fn selection_after_closing_should_keep_its_place_in_the_list() {
        // Nothing closed.
        assert_eq!(selection_after_closing(1, &[true, true, true]), Some(1));
        // A window before the selection closes: the selection moves up one.
        assert_eq!(selection_after_closing(2, &[true, false, true]), Some(1));
        // A window after it closes: nothing moves.
        assert_eq!(selection_after_closing(0, &[true, true, false]), Some(0));
        // The selected window closes: the next one takes its place.
        assert_eq!(selection_after_closing(1, &[true, false, true]), Some(1));
        // The selected window was the last: the new last one.
        assert_eq!(selection_after_closing(2, &[true, true, false]), Some(1));
        // Everything closed.
        assert_eq!(selection_after_closing(0, &[false, false]), None);
    }
}
