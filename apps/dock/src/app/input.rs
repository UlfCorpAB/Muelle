//! Dock pointer tracking, presses and application activation choices.

use std::time::Instant;

use anyhow::Result;
use muelle_core::{magnify::magnify, spring::Spring};
use muelle_shell::{pins::app_exists, taskbar, tracker};
use windows::Win32::{
    Foundation::{HWND, POINT},
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetKeyState, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
            VK_CONTROL, VK_LBUTTON, VK_RBUTTON, VK_SHIFT,
        },
        WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, KillTimer, SM_SWAPBUTTON, SetTimer},
    },
};

use super::{
    App, DRAG_POLL_MS, DRAG_TIMER, Entry, FOCUS_OMEGA, HIDE_DELAY_MS, HIDE_TIMER, LEAVE_HALO,
    LEAVE_RECHECK_MS, LEAVE_TIMER, Outside, Press, Role, SHOW_DESKTOP_ID,
    preferences::{explorer_id, save_settings},
    window_of,
};

pub(crate) fn primary_button_down() -> bool {
    // GetAsyncKeyState reports physical buttons; WM_LBUTTON* is logical.
    // Respect Windows' left-handed mouse configuration.
    // SAFETY: Read-only system metrics and button state.
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(i32::from(key.0)) < 0
    }
}

pub(super) fn group_is_foreground(windows: &[isize], foreground: isize) -> bool {
    if !windows.contains(&foreground) {
        return false;
    }
    // The last app can still be reported as foreground after minimizing.
    // Decide from its current native state, not the tracker snapshot or the
    // foreground handle alone, or the next click only minimizes it again.
    let hwnd = HWND(foreground as *mut _);
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool()
            && !windows::Win32::UI::WindowsAndMessaging::IsIconic(hwnd).as_bool()
    }
}

impl App {
    pub(super) fn on_mouse_move(&mut self) -> Result<()> {
        // A player or browser can enter full screen without changing focus.
        // Do not let a stale reveal-strip message raise the dock above it.
        if !self.hovering {
            self.update_fullscreen()?;
        }
        if self.fullscreen {
            return Ok(());
        }
        if self.stage.is_none() {
            return Ok(());
        }
        let mut point = POINT::default();
        // SAFETY: `point` remains alive for the duration of the call.
        unsafe { GetCursorPos(&mut point)? };
        let was_hovering = self.hovering;
        let result = self.move_pointer(point);
        if !was_hovering && self.hovering {
            taskbar::dismiss_hidden_tooltips();
        }
        result
    }

    pub(super) fn move_pointer(&mut self, point: POINT) -> Result<()> {
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        let (along, across) = stage.to_dock(point);
        if self.update_drag(point) {
            self.aim(along, across);
            return self.drag_to(point);
        }
        let Some(stage) = &self.stage else {
            return Ok(());
        };

        // Keep the active-area boundary aligned with the icons as they grow.
        let rise = stage.icon * (stage.magnifier.max_scale - 1.0) * self.amount.value;
        let (along, across) = stage.to_dock(point);
        // The fixed weather card occupies the same Dock input bounds, but
        // must never start icon magnification when Windows routes a move here.
        let over_weather = stage.weather_place.is_some_and(|p| {
            let start = stage
                .to_dock(POINT {
                    x: p.bounds.left,
                    y: p.bounds.top,
                })
                .0;
            let end = stage
                .to_dock(POINT {
                    x: p.bounds.right,
                    y: p.bounds.bottom,
                })
                .0;
            along >= start.min(end)
        });
        if self.hovering && across < -rise - LEAVE_HALO * stage.scale {
            return self.on_mouse_leave();
        }

        // The Show Desktop button leaves the wave as it finds it, at rest or
        // not: starting it there, or letting it go, would move the button
        // from under the pointer that is about to press it.
        let on_button = self.past_button(along);
        self.aim(along, across);
        let amount = if over_weather {
            0.0
        } else if on_button {
            self.amount.target
        } else {
            1.0
        };
        if !self.hovering || self.amount.target != amount || self.slide.target != 0.0 {
            // Every part of the reveal strip opens the Dock. The weather tail
            // holds it open without magnifying apps; it is not a pointer exit.
            self.hovering = true;
            self.amount.target = amount;
            self.slide.target = 0.0;
            self.last_frame = Instant::now();
            // SAFETY: Timer on our own window; killing a timer that is not set is harmless.
            unsafe {
                let _ = KillTimer(Some(self.input), HIDE_TIMER);
            }
            self.place_windows()?;
        }
        // Every move, not only on entering: a menu or a drag that captures
        // the mouse cancels the request, and without it the dock would
        // never hear the pointer leave and stay magnified.
        self.track_leave()?;
        self.render()?;
        self.aim_preview();
        Ok(())
    }

    /// Whether `along` is at or past the Show Desktop button, where it is
    /// drawn now.
    pub(super) fn past_button(&self, along: f32) -> bool {
        self.stage.as_ref().is_some_and(|stage| {
            magnify(
                &stage.layout,
                self.focus.value,
                self.amount.value,
                &stage.magnifier,
            )
            .end_button(&stage.layout)
            .is_some_and(|button| along >= button.x)
        })
    }

    /// The pointer is at `along` on the dock. The magnification eases after
    /// it through a spring, so the icons speed up and slow down with the
    /// hand instead of jumping with each mouse message; the animation loop
    /// then draws it once per display refresh. A dock at rest has nothing
    /// to glide from, so its wave starts right under the pointer.
    ///
    /// The wave stays with the icons: it goes no further than their end, so
    /// the Show Desktop button past it neither magnifies nor moves them.
    pub(super) fn aim(&mut self, along: f32, across: f32) {
        (self.cursor, self.across) = (along, across);
        let along = match &self.stage {
            Some(stage) if stage.layout.end_button > 0.0 => along.min(stage.layout.icons_end()),
            _ => along,
        };
        if self.amount.value == 0.0 {
            self.focus = Spring::at(along, FOCUS_OMEGA);
            return;
        }
        if !self.is_animating() {
            // The loop has been asleep: its first step must not count the
            // idle time, or the spring would jump straight to the pointer.
            self.last_frame = Instant::now();
        }
        self.focus.target = along;
    }

    pub(super) fn track_leave(&self) -> Result<()> {
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.input,
            dwHoverTime: 0,
        };
        // SAFETY: `track` is a valid structure with its size initialized.
        unsafe { TrackMouseEvent(&mut track)? };
        Ok(())
    }

    /// A menu closed: it held the mouse, so the dock heard nothing of where
    /// the pointer went meanwhile. Settle the magnifier on where it is now.
    pub(super) fn after_menu(&mut self) -> Result<()> {
        self.menu_open = false;
        self.app_tray_after_menu()?;
        self.start_after_menu();
        let mut point = POINT::default();
        // SAFETY: Read-only queries.
        let pointer = unsafe {
            if GetCursorPos(&mut point).is_ok() {
                windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(point)
            } else {
                HWND::default()
            }
        };
        self.weather_after_menu(pointer);
        if pointer == self.input {
            self.on_mouse_move()
        } else {
            self.on_mouse_leave()
        }
    }

    pub(super) fn on_tracked_mouse_leave(&mut self) -> Result<()> {
        // Moving/resizing the magnified input area can queue a leave before
        // the pointer re-enters. Do not discard a newer hover/dwell on delivery.
        if self.pointer_over_input() {
            // Not at once: when the input area moved under a still pointer
            // (to another display, say), Windows has not seen the pointer
            // enter it yet and answers a new leave request with another
            // leave straight away. That loop kept the dock frozen and
            // invisible for over a second at full CPU, and kept away the
            // mouse move that ends it: posted messages come before input.
            // A timer fires only once the queue is empty, after that move.
            // SAFETY: Timer on our own window.
            unsafe { SetTimer(Some(self.input), LEAVE_TIMER, LEAVE_RECHECK_MS, None) };
            return Ok(());
        }
        self.on_mouse_leave()
    }

    /// The leave recheck: still over the dock, or gone meanwhile.
    pub(super) fn recheck_leave(&mut self) -> Result<()> {
        if self.pointer_over_input() {
            return self.on_mouse_move();
        }
        self.on_mouse_leave()
    }

    fn pointer_over_input(&self) -> bool {
        let mut point = POINT::default();
        // SAFETY: Read-only pointer and window queries.
        unsafe {
            GetCursorPos(&mut point).is_ok()
                && windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(point) == self.input
        }
    }

    pub(super) fn on_mouse_leave(&mut self) -> Result<()> {
        if !self.hovering || self.drag.is_some() || self.drag_over || self.menu_open {
            return Ok(());
        }
        self.hovering = false;
        self.forget_jump_aim();
        if self.preview.is_none() {
            self.close_preview();
        }
        self.amount.target = 0.0;
        self.last_frame = Instant::now();
        if self.config.hides_automatically() {
            // SAFETY: Timer on our own window.
            unsafe { SetTimer(Some(self.input), HIDE_TIMER, HIDE_DELAY_MS, None) };
        }
        self.place_windows()?;
        self.render()
    }

    /// Only running or pinned apps, and groups, can be dragged; Explorer only
    /// while pinned, to take it out. The other fixed items stay put.
    /// On another display than the main one, nothing can: the pins and the
    /// order are the main dock's, which is not there to see it.
    pub(super) fn is_draggable(&self, entry: &Entry) -> bool {
        matches!(entry.role, Role::App | Role::Group)
            && (self.stage.as_ref()).is_some_and(|stage| self.is_main_dock(stage.key.screen))
            && entry.id.as_ref().is_some_and(|id| {
                self.roster.is_pinned(id) || *id != explorer_id() && self.roster.is_running(id)
            })
    }

    pub(super) fn on_press(&mut self) -> Result<()> {
        self.close_preview();
        self.note_start_press();
        self.close_panels();
        // Any press on the dock closes an unfolded group; on the group
        // itself, `on_click` then leaves it closed.
        self.group_was_open = self.group_view.as_ref().map(|view| view.group_id.clone());
        self.close_group_view();
        let Some(at) = self.pointer_at_click()? else {
            return Ok(());
        };
        if self.on_button {
            self.press = Some(Press {
                id: SHOW_DESKTOP_ID.to_owned(),
                at,
                draggable: false,
            });
            self.render()?;
        } else {
            let Some(entry) = self.hovered.and_then(|index| self.entries.get(index)) else {
                return Ok(());
            };
            let draggable = self.is_draggable(entry);
            self.press = entry.id.clone().map(|id| Press { id, at, draggable });
        }
        if self.press.is_some() {
            // Capture is best effort: this non-activating window also polls
            // until release, including when the pointer leaves the dock.
            // Fixed icons need the same release/cancel path: otherwise a
            // button-up outside the dock can leave a press holding it open.
            // SAFETY: Both calls target our window on its owning thread.
            unsafe {
                SetCapture(self.input);
                SetTimer(Some(self.input), DRAG_TIMER, DRAG_POLL_MS, None);
            }
        }
        Ok(())
    }

    /// Button messages can arrive before a coalesced WM_MOUSEMOVE. Resolve
    /// the actual pointer again so a quick click never uses an older icon.
    pub(super) fn pointer_at_click(&mut self) -> Result<Option<POINT>> {
        let mut point = POINT::default();
        // SAFETY: Read-only queries with a live point buffer.
        unsafe {
            GetCursorPos(&mut point)?;
            if windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(point) != self.input {
                return Ok(None);
            }
        }
        self.hover_at(point)?;
        self.track_leave()?;
        Ok(Some(point))
    }

    pub(super) fn activate_for_pointer(&self) -> bool {
        let front = tracker::foreground_window();
        // Ordinary app clicks stay non-activating so clicking the active app
        // still minimizes it. Shell flyouts are not tracked application
        // windows: accepting this real click deactivates them before launch.
        self.stage.is_some()
            && front != 0
            && front != self.input.0 as isize
            && !tracker::is_desktop(HWND(front as *mut _))
            && !self.windows.iter().any(|window| window.hwnd == front)
    }

    pub(super) fn leave_if_outside(&mut self, point: POINT) -> Result<()> {
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        let zone = stage.hover_zone;
        let inside = point.x >= zone.left
            && point.x < zone.right
            && point.y >= zone.top
            && point.y < zone.bottom;
        if inside {
            Ok(())
        } else {
            self.on_mouse_leave()
        }
    }

    /// On icon click, launches a closed app or brings its windows to the
    /// foreground. Clicking the app that is already in front minimizes it, as
    /// the Windows taskbar does; the next click brings it back.
    pub(super) fn on_click(&mut self, pressed_id: &str) -> Result<Option<Outside>> {
        let group_was_open = self.group_was_open.take();
        if self.pointer_at_click()?.is_none() {
            return Ok(None);
        }
        if pressed_id == SHOW_DESKTOP_ID {
            return Ok(self.on_button.then_some(Outside::ShowDesktop));
        }
        let Some(entry) = self.hovered.and_then(|index| self.entries.get(index)) else {
            return Ok(None);
        };
        let (Some(id), role) = (entry.id.clone(), entry.role) else {
            return Ok(None);
        };
        if id != pressed_id {
            return Ok(None);
        }

        Ok(match role {
            Role::App => self.click_app(id),
            // A click unfolds the group; another click on it folds it back.
            Role::Group => {
                if group_was_open.as_deref() != Some(id.as_str()) {
                    self.open_group_view(&id)?;
                }
                None
            }
            Role::Start => self.toggle_start()?,
            // The window `aim_peek` shows for it.
            Role::Away => match self.shown_windows(&id).first() {
                Some(&hwnd) => self.bring_here(hwnd)?,
                None => None,
            },
            Role::Window => window_of(&id).and_then(|hwnd| self.activating(vec![hwnd])),
            Role::Shortcuts => self.folder_menu(id)?,
            Role::Folder | Role::Trash => Some(Outside::Open(id)),
        })
    }

    /// What clicking the app `id` does, in the dock or in an unfolded group:
    /// open it, bring its windows to the front, or minimize them if it is the
    /// app in front.
    pub(super) fn click_app(&mut self, id: String) -> Option<Outside> {
        let windows = self.shown_windows(&id);
        // As on the Windows taskbar: Shift+click opens another window of the
        // app, Ctrl+Shift+click opens it as administrator.
        // SAFETY: Read-only keyboard state queries.
        let (shift, ctrl) = unsafe {
            (
                GetKeyState(i32::from(VK_SHIFT.0)) < 0,
                GetKeyState(i32::from(VK_CONTROL.0)) < 0,
            )
        };
        if shift {
            self.start_bounce(id.clone(), None);
            return Some(if ctrl {
                Outside::OpenAsAdmin(id)
            } else {
                Outside::Open(id)
            });
        }
        if windows.is_empty() && !app_exists(&id) {
            // Uninstalled while the dock was running: it leaves the dock
            // instead of failing to open.
            if self.prune_missing_apps() {
                save_settings(&self.roster, &self.config);
                if let Err(error) = self.refresh() {
                    muelle_shell::log::line(&format!("app desinstalada: {error:#}"));
                }
            }
            None
        } else if windows.is_empty() {
            self.start_bounce(id.clone(), None);
            Some(Outside::Open(id))
        } else if group_is_foreground(&windows, tracker::foreground_window()) {
            Some(self.minimizing(windows))
        } else {
            self.activating(windows)
        }
    }
}

#[cfg(test)]
mod activation_tests {
    use super::group_is_foreground;
    use windows::{
        Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, IsIconic, IsWindowVisible, SW_HIDE,
                SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, ShowWindow, WS_EX_TOOLWINDOW,
                WS_OVERLAPPEDWINDOW,
            },
        },
        core::w,
    };

    struct Window(HWND);
    impl Window {
        fn new() -> windows::core::Result<Self> {
            // An off-screen test-owned tool window, never the user's apps.
            unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    w!("STATIC"),
                    w!("Muelle activation test"),
                    WS_OVERLAPPEDWINDOW,
                    -32000,
                    -32000,
                    160,
                    120,
                    None,
                    None,
                    None,
                    None,
                )
                .map(Self)
            }
        }
        fn raw(&self) -> isize {
            self.0.0 as isize
        }
    }
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    #[ignore = "Requires Windows window management; modifies test-owned windows only"]
    fn a_minimized_foreground_window_must_restore_on_the_first_dock_click()
    -> windows::core::Result<()> {
        let target = Window::new()?;
        unsafe {
            let _ = ShowWindow(target.0, SW_SHOWMINNOACTIVE);
        }
        assert!(unsafe { IsIconic(target.0) }.as_bool());
        // Minimized windows retain WS_VISIBLE. Checking visibility or a
        // potentially stale tracker snapshot alone cannot settle this case.
        assert!(unsafe { IsWindowVisible(target.0) }.as_bool());
        assert!(
            !group_is_foreground(&[target.raw()], target.raw()),
            "a minimized foreground handle must not select Minimize again"
        );
        let peer = Window::new()?;
        unsafe {
            let _ = ShowWindow(peer.0, SW_SHOWNOACTIVATE);
        }
        assert!(!group_is_foreground(
            &[target.raw(), peer.raw()],
            target.raw()
        ));
        Ok(())
    }

    #[test]
    #[ignore = "Requires Windows window management; modifies test-owned windows only"]
    fn only_a_visible_restored_foreground_member_selects_minimize() -> windows::core::Result<()> {
        let target = Window::new()?;
        let other = Window::new()?;
        unsafe {
            let _ = ShowWindow(target.0, SW_SHOWNOACTIVATE);
        }
        assert!(group_is_foreground(&[target.raw()], target.raw()));
        assert!(!group_is_foreground(&[target.raw()], other.raw()));
        assert!(!group_is_foreground(&[], target.raw()));
        unsafe {
            let _ = ShowWindow(target.0, SW_HIDE);
        }
        assert!(!group_is_foreground(&[target.raw()], target.raw()));
        Ok(())
    }
}

/// The Show Desktop button's pointer path, replayed on an offscreen dock.
#[cfg(test)]
mod button_tests {
    use super::super::{
        Press, SHOW_DESKTOP_ID,
        visibility::tests::{Fixture, queue},
        weather::input_tests::mount_with,
    };
    use anyhow::Result;
    use muelle_core::{frame::DockEdge, spring::Spring};
    use windows::Win32::Foundation::POINT;

    const LENGTH: f32 = 24.0;

    #[test]
    #[ignore = "Offscreen pointer replay only; no live Dock, focus or mouse changes"]
    fn native_button_lights_up_without_waking_or_moving_the_wave_on_every_edge() -> Result<()> {
        let _queue = queue()?;
        let mut fixture = Fixture::new()?;
        let app = &mut fixture.app;
        for edge in [DockEdge::Bottom, DockEdge::Left, DockEdge::Right] {
            let (button, icon) = mount_with(app, edge, false, LENGTH, 0)?;
            app.hovering = false;
            app.amount = Spring::at(0.0, 24.0);

            // Straight onto it: lit, held open, and the icons stay at rest.
            app.move_pointer(button)?;
            assert!(app.hovering && app.on_button, "{edge:?}");
            assert_eq!(app.amount.target, 0.0);
            assert!(app.hovered.is_none());

            // Onto the icons: they magnify and it goes dark.
            app.move_pointer(icon)?;
            assert!(!app.on_button);
            assert_eq!(app.amount.target, 1.0);

            // From magnified icons onto it: it stays put, and so do they,
            // wherever on it the pointer goes.
            app.amount = Spring::at(1.0, 24.0);
            let Some(stage) = &app.stage else {
                anyhow::bail!("no stage");
            };
            let (end, frame) = (stage.layout.elastic_width, stage.frame);
            app.focus = Spring::at(end, 24.0);
            let spread = stage.magnifier.max_growth();
            let along = (0..(LENGTH + spread) as usize)
                .map(|step| end + step as f32)
                .filter(|&along| app.past_button(along))
                .take(LENGTH as usize)
                .collect::<Vec<_>>();
            assert_eq!(along.len(), LENGTH as usize);
            for along in along {
                let (x, y) = frame.point(along, 30.0);
                app.move_pointer(POINT {
                    x: x.round() as i32,
                    y: y.round() as i32,
                })?;
                assert!(app.on_button, "{edge:?} at {along}");
                assert_eq!((app.amount.target, app.focus.target), (1.0, end));
                assert!(app.hovered.is_none());
            }

            app.on_mouse_leave()?;
            assert!(!app.on_button);
        }
        Ok(())
    }

    #[test]
    #[ignore = "Offscreen pointer replay only; no live Dock, focus or mouse changes"]
    fn native_button_is_not_pressed_by_a_drag_a_menu_or_a_release_elsewhere() -> Result<()> {
        let _queue = queue()?;
        let mut fixture = Fixture::new()?;
        let app = &mut fixture.app;
        let (button, icon) = mount_with(app, DockEdge::Bottom, false, LENGTH, 0)?;
        // Files dragged in over it: it stays dark, and the icons still
        // magnify once the drag gets to them.
        app.drag_over = true;
        app.hover_at(button)?;
        assert!(app.hovering && !app.on_button);
        assert_eq!(app.amount.target, 0.0);
        app.hover_at(icon)?;
        assert_eq!(app.amount.target, 1.0);
        app.drag_over = false;
        app.on_mouse_leave()?;
        app.amount = Spring::at(0.0, 24.0);

        app.move_pointer(button)?;
        assert!(app.on_button);
        app.menu_open = true;
        app.render()?;
        assert!(!app.on_button);
        app.menu_open = false;
        // The real pointer is nowhere near this offscreen dock.
        app.press = Some(Press {
            id: SHOW_DESKTOP_ID.into(),
            at: button,
            draggable: false,
        });
        assert!(app.on_release()?.is_none());
        assert!(app.press.is_none() && app.drag.is_none());
        Ok(())
    }
}
