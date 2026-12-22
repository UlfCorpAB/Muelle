//! The Show Desktop button's drawer: a right-click stretches the button out
//! of the dock's end with the apps open on the other displays. Resting on one
//! shows its window where it is (see `peek`); a click brings it to the dock's
//! display. Another right-click there, picking a window or leaving it for
//! half a second slides it back in.

use std::time::{Duration, Instant};

use anyhow::Result;
use muelle_core::{magnify::magnify, spring::Spring};
use muelle_shell::{system::animations_enabled, tracker};
use windows::Win32::{
    Foundation::{POINT, RECT},
    UI::WindowsAndMessaging::{GetCursorPos, KillTimer, SetTimer},
};

use crate::peek::Peek;

use super::{App, Entry, Outside, Role, away_app};

/// Runs while the drawer is out, to tell when the pointer has left it.
pub(super) const FOLD_TIMER: usize = 23;
const FOLD_CHECK_MS: u32 = 50;
/// The drawer slides back in this long after the pointer leaves it.
const FOLD_DELAY: Duration = Duration::from_millis(500);
/// Speed of the drawer (about 300 ms).
const DRAWER_OMEGA: f32 = 20.0;
/// How far the pointer has to move, in logical pixels, after opening the
/// drawer before the icon that came out under it counts as pointed at.
const AIM_DISTANCE: f32 = 6.0;

pub(super) struct Drawer {
    /// 0 = shut, 1 = all the way out.
    motion: Spring,
    /// What it holds, in order. Kept as it was while it slides back in.
    apps: Vec<String>,
    /// Where the pointer was when it opened, until it moves from there.
    opened_at: Option<(f32, f32)>,
    /// Since when the pointer has been off it.
    left_at: Option<Instant>,
}

impl Drawer {
    fn new(apps: Vec<String>, at: (f32, f32), animated: bool) -> Self {
        Self {
            motion: Spring {
                target: 1.0,
                ..Spring::at(if animated { 0.0 } else { 1.0 }, DRAWER_OMEGA)
            },
            apps,
            opened_at: Some(at),
            left_at: None,
        }
    }

    pub(super) fn apps(&self) -> &[String] {
        &self.apps
    }

    pub(super) fn is_open(&self) -> bool {
        self.motion.target == 1.0
    }

    pub(super) fn is_moving(&self) -> bool {
        !self.motion.is_settled()
    }

    /// How far out it is now, from 0 to 1.
    pub(super) fn out(&self) -> f32 {
        self.motion.value.clamp(0.0, 1.0)
    }

    fn is_shut(&self) -> bool {
        !self.is_open() && !self.is_moving()
    }

    /// Whether the pointer, `on_it` or not at `now`, has been off it long
    /// enough to slide back in.
    fn left_for_good(&mut self, on_it: bool, now: Instant) -> bool {
        if on_it {
            self.left_at = None;
            return false;
        }
        let left_at = *self.left_at.get_or_insert(now);
        now.saturating_duration_since(left_at) >= FOLD_DELAY
    }

    /// Whether the pointer, now `at`, is still where it was when the drawer
    /// opened, give or take `distance`. Once it has moved, never again.
    fn untouched(&mut self, at: (f32, f32), distance: f32) -> bool {
        let still = self
            .opened_at
            .is_some_and(|from| (at.0 - from.0).hypot(at.1 - from.1) < distance);
        if !still {
            self.opened_at = None;
        }
        still
    }
}

/// Whether the drawer's icons are all that came or went from `before` to
/// `after`: the dock's own are the same, in the same places.
pub(super) fn toggles_drawer(before: &[Entry], after: &[Entry]) -> bool {
    let split = |entries: &[Entry]| {
        entries
            .iter()
            .position(|entry| entry.role == Role::Away)
            .unwrap_or(entries.len())
    };
    let (own, drawer) = before.split_at(split(before));
    let (own_after, drawer_after) = after.split_at(split(after));
    drawer.is_empty() != drawer_after.is_empty()
        && own
            .iter()
            .map(|entry| &entry.id)
            .eq(own_after.iter().map(|entry| &entry.id))
}

impl App {
    /// Whether the previews open, or about to, are of an app in the drawer.
    pub(super) fn previews_drawer(&self) -> bool {
        self.preview
            .as_ref()
            .map(|view| view.app_id.as_str())
            .or(self.preview_candidate.as_deref())
            .is_some_and(|id| away_app(id).is_some())
    }

    /// Right-click on the button or its drawer: slides it out, or back in.
    /// `false` if no app is open on another display.
    pub(super) fn toggle_drawer(&mut self) -> Result<bool> {
        if self.drawer.as_ref().is_some_and(Drawer::is_open) {
            self.fold_drawer()?;
            return Ok(true);
        }
        let Some(screen) = self.stage.as_ref().map(|stage| stage.key.screen) else {
            return Ok(false);
        };
        self.read_displays();
        let apps = self.apps_beyond(screen);
        if apps.is_empty() {
            return Ok(false);
        }
        self.wake();
        let at = (self.cursor, self.across);
        match &mut self.drawer {
            // On its way in: it turns around from where it is.
            Some(drawer) => {
                drawer.motion.target = 1.0;
                drawer.apps = apps;
                drawer.opened_at = Some(at);
                drawer.left_at = None;
            }
            None => self.drawer = Some(Drawer::new(apps, at, animations_enabled())),
        }
        // SAFETY: Timer on our own window; `watch_drawer` ends it.
        unsafe { SetTimer(Some(self.input), FOLD_TIMER, FOLD_CHECK_MS, None) };
        self.refresh_dock()?;
        Ok(true)
    }

    /// Slides the drawer back in, if it is out.
    pub(super) fn fold_drawer(&mut self) -> Result<()> {
        if !self.drawer.as_ref().is_some_and(Drawer::is_open) {
            return Ok(());
        }
        if !animations_enabled() {
            self.drawer = None;
            return self.refresh_dock();
        }
        self.wake();
        if let Some(drawer) = &mut self.drawer {
            drawer.motion.target = 0.0;
        }
        self.render()
    }

    /// Moves the drawer and the window shown elsewhere on by `dt` seconds.
    pub(super) fn step_drawer(&mut self, dt: f32) -> Result<()> {
        if let Some(peek) = &mut self.peek
            && !peek.step(dt)
        {
            self.peek = None;
        }
        let Some(drawer) = &mut self.drawer else {
            return Ok(());
        };
        if !drawer.is_moving() {
            return Ok(());
        }
        drawer.motion.step(dt);
        if drawer.is_shut() {
            self.drawer = None;
            return self.refresh_dock();
        }
        if self.hovering {
            // The icons pass under a pointer that stays put.
            self.aim(self.cursor, self.across);
        }
        Ok(())
    }

    /// Before the dock on `screen` is laid out: the open drawer holds what is
    /// open elsewhere now, and is gone once nothing is.
    pub(super) fn update_drawer(&mut self, screen: RECT) {
        if !self.drawer.as_ref().is_some_and(Drawer::is_open) {
            return;
        }
        let apps = self.apps_beyond(screen);
        if apps.is_empty() {
            self.drawer = None;
        } else if let Some(drawer) = &mut self.drawer {
            drawer.apps = apps;
        }
    }

    /// While the drawer is out: slides it back in once the pointer has been
    /// off it for a while, elsewhere on the dock or away from it.
    pub(super) fn watch_drawer(&mut self) -> Result<()> {
        if !self.drawer.as_ref().is_some_and(Drawer::is_open) {
            // SAFETY: Our own timer.
            unsafe {
                let _ = KillTimer(Some(self.input), FOLD_TIMER);
            }
            return Ok(());
        }
        // A menu or a drag has the pointer: the dock hears nothing of it.
        let on_it =
            self.menu_open || self.drag.is_some() || self.drag_over || self.points_at_drawer();
        if (self.drawer.as_mut()).is_some_and(|drawer| drawer.left_for_good(on_it, Instant::now()))
        {
            return self.fold_drawer();
        }
        Ok(())
    }

    /// Whether the pointer is on the drawer or the previews of its apps.
    fn points_at_drawer(&mut self) -> bool {
        if self
            .preview
            .as_ref()
            .is_some_and(|view| away_app(&view.app_id).is_some() && view.holds_pointer())
        {
            return true;
        }
        if !self.hovering {
            return false;
        }
        self.just_opened_drawer()
            || self.stage.as_ref().is_some_and(|stage| {
                magnify(
                    &stage.layout,
                    self.focus.value,
                    self.amount.value,
                    &stage.magnifier,
                )
                .in_drawer(self.cursor)
            })
    }

    /// Whether the drawer just opened under a pointer that has not moved
    /// since: it is not pointing at the icon that came out there.
    pub(super) fn just_opened_drawer(&mut self) -> bool {
        let (at, scale) = (
            (self.cursor, self.across),
            self.stage.as_ref().map_or(1.0, |stage| stage.scale),
        );
        self.drawer
            .as_mut()
            .is_some_and(|drawer| drawer.untouched(at, AIM_DISTANCE * scale))
    }

    /// Brings `hwnd`, picked in the drawer, to the display the pointer is on.
    pub(super) fn bring_here(&mut self, hwnd: isize) -> Result<Option<Outside>> {
        self.close_preview();
        self.fold_drawer()?;
        let mut at = POINT::default();
        // SAFETY: Valid output buffer for a read-only query.
        unsafe { GetCursorPos(&mut at)? };
        Ok(Some(Outside::MoveToScreen { hwnd, at }))
    }

    /// Shows the window under the pointer where it is, while previews of an
    /// app in the drawer are up: the one whose preview it is on or, on the
    /// app's icon, the window a click would bring.
    pub(super) fn aim_peek(&mut self) -> Result<()> {
        let Some(view) = &self.preview else {
            return Ok(());
        };
        if away_app(&view.app_id).is_none() {
            return Ok(());
        }
        let shown = self.peek.as_ref().and_then(Peek::window);
        let Some(hwnd) = view
            .window_at_cursor()?
            // On the way from the icon to a preview, or between two.
            .or_else(|| shown.filter(|_| !self.hovering))
            .or_else(|| self.shown_windows(&view.app_id).first().copied())
        else {
            return Ok(());
        };
        if shown == Some(hwnd) {
            return Ok(());
        }
        let Some(screen) = muelle_shell::system::window_screen(hwnd) else {
            return Ok(());
        };
        let Some(frame) = tracker::rect_on_screen(hwnd)
            .or_else(|| tracker::rect_before_minimize(hwnd, self.last_rects.get(&hwnd).copied()))
        else {
            return Ok(());
        };
        self.wake();
        let turned = self
            .peek
            .as_mut()
            .is_some_and(|peek| peek.turn_to(hwnd, frame, screen));
        if !turned {
            self.peek = Peek::show(&self.gfx, hwnd, frame, screen, self.visual);
        }
        Ok(())
    }

    /// Lets go of the window shown elsewhere.
    pub(super) fn end_peek(&mut self) {
        if self.peek.is_some() {
            self.wake();
        }
        if let Some(peek) = &mut self.peek {
            peek.leave();
        }
    }

    /// Something is about to move: if nothing did, the animation loop has been
    /// asleep, and its first step must not count that time.
    fn wake(&mut self) {
        if !self.is_animating() {
            self.last_frame = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Context;
    use muelle_core::{
        frame::DockEdge,
        layout::{ItemKind, Rect},
    };
    use muelle_shell::tracker::TrackedWindow;

    use super::super::{
        displays::tests::placed,
        visibility::tests::{Fixture, queue},
        weather::input_tests::mount_with,
    };
    use super::*;

    fn drawer() -> Drawer {
        Drawer::new(vec!["web".into()], (100.0, 20.0), true)
    }

    #[test]
    fn a_drawer_should_slide_out_and_back_in() {
        let mut drawer = drawer();
        assert!(drawer.is_open() && drawer.is_moving() && drawer.out() == 0.0);
        (0..60).for_each(|_| drawer.motion.step(1.0 / 60.0));
        assert!(!drawer.is_moving() && drawer.out() == 1.0);
        drawer.motion.target = 0.0;
        drawer.motion.step(1.0 / 60.0);
        assert!(!drawer.is_open() && !drawer.is_shut());
        (0..60).for_each(|_| drawer.motion.step(1.0 / 60.0));
        assert!(drawer.is_shut());
    }

    #[test]
    fn only_the_drawer_coming_or_going_should_leave_the_docks_icons_alone() {
        let dock = |own: &[&str], away: &[&str]| -> Vec<Entry> {
            let icon = |id: &&str, role| Entry {
                kind: ItemKind::Icon,
                id: Some((*id).to_owned()),
                role,
                running: true,
                away: role == Role::Away,
                members: Vec::new(),
            };
            let own = own.iter().map(|id| icon(id, Role::App));
            own.chain(away.iter().map(|id| icon(id, Role::Away)))
                .collect()
        };
        let shut = dock(&["a", "b"], &[]);
        let open = dock(&["a", "b"], &["x", "y"]);
        assert!(toggles_drawer(&shut, &open) && toggles_drawer(&open, &shut));
        // Another app in the dock, or in the open drawer, moves the others.
        assert!(!toggles_drawer(&open, &dock(&["a", "b", "c"], &[])));
        assert!(!toggles_drawer(&open, &dock(&["b", "a"], &[])));
        assert!(!toggles_drawer(&open, &dock(&["a", "b"], &["y"])));
        assert!(!toggles_drawer(&shut, &shut));
    }

    #[test]
    fn without_animations_a_drawer_should_be_out_at_once() {
        let drawer = Drawer::new(vec!["web".into()], (0.0, 0.0), false);
        assert!(!drawer.is_moving() && drawer.out() == 1.0);
    }

    #[test]
    fn the_icon_that_comes_out_under_the_pointer_should_wait_for_it_to_move() {
        let mut drawer = drawer();
        assert!(drawer.untouched((100.0, 20.0), 6.0));
        assert!(drawer.untouched((103.0, 18.0), 6.0));
        assert!(!drawer.untouched((108.0, 20.0), 6.0));
        // Back where it opened, it is pointing.
        assert!(!drawer.untouched((100.0, 20.0), 6.0));
    }

    #[test]
    fn a_drawer_should_wait_a_little_after_the_pointer_leaves_it() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut drawer = drawer();
        assert!(!drawer.left_for_good(true, at(0)));
        assert!(!drawer.left_for_good(false, at(100)));
        assert!(!drawer.left_for_good(false, at(550)));
        assert!(drawer.left_for_good(false, at(600)));
    }

    #[test]
    fn coming_back_to_the_drawer_in_time_should_start_the_wait_over() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut drawer = drawer();
        assert!(!drawer.left_for_good(false, at(0)));
        assert!(!drawer.left_for_good(true, at(450)));
        assert!(!drawer.left_for_good(false, at(500)));
        assert!(!drawer.left_for_good(false, at(950)));
        assert!(drawer.left_for_good(false, at(1000)));
    }

    #[test]
    #[ignore = "Offscreen pointer replay only; no live Dock, focus or mouse changes"]
    fn native_drawer_slides_out_points_at_its_apps_and_brings_their_window() -> Result<()> {
        let _queue = queue()?;
        let mut fixture = Fixture::new()?;
        let app = &mut fixture.app;
        for edge in [DockEdge::Bottom, DockEdge::Left, DockEdge::Right] {
            let (_, first) = mount_with(app, edge, false, 24.0, 2)?;
            let entry = |id: &str, role| Entry {
                kind: ItemKind::Icon,
                id: Some(id.to_owned()),
                role,
                running: true,
                away: role == Role::Away,
                members: Vec::new(),
            };
            app.entries = vec![
                entry("here", Role::App),
                entry("both", Role::App),
                entry("muelle:away:both", Role::Away),
                entry("muelle:away:far", Role::Away),
            ];
            app.windows = [(1, "here"), (2, "both"), (3, "both"), (4, "far")]
                .map(|(hwnd, app)| TrackedWindow {
                    hwnd,
                    app_id: app.into(),
                    minimized: false,
                })
                .into();
            let Some(stage) = &app.stage else {
                anyhow::bail!("no stage");
            };
            let (here, frame) = (stage.key.screen, stage.frame);
            let there = RECT {
                left: here.right,
                right: here.right + 3000,
                ..here
            };
            app.displays = placed([(1, here), (2, here), (3, there), (4, there)]);
            assert_eq!(app.shown_windows("both"), [2]);
            assert_eq!(app.shown_windows("muelle:away:both"), [3]);
            assert_eq!(app.shown_windows("far"), [4]);
            app.hovering = false;
            app.amount = Spring::at(0.0, 24.0);

            // Shut, there is only the button past the icons.
            app.drawer = Some(Drawer::new(
                vec!["both".into(), "far".into()],
                (0.0, 0.0),
                true,
            ));
            app.render()?;
            let slot = |app: &App, index: usize| {
                app.stage
                    .as_ref()
                    .map(|stage| magnify(&stage.layout, 0.0, 0.0, &stage.magnifier).rects[index])
            };
            let middle = |rect: Option<Rect>| {
                rect.map(|rect| rect.x + rect.width / 2.0)
                    .context("no stage")
            };
            let screen_point = |along: f32| {
                let (x, y) = frame.point(along, 30.0);
                POINT {
                    x: x.round() as i32,
                    y: y.round() as i32,
                }
            };
            let main = [slot(app, 0), slot(app, 1)];
            // Past half an icon, the gap and into the button.
            app.move_pointer(screen_point(middle(main[1])? + 48.0))?;
            assert!(app.on_button && app.hovered.is_none(), "{edge:?}");

            // It slides out, and the icons that were there stay put.
            assert!(app.is_animating());
            for _ in 0..60 {
                app.step_drawer(1.0 / 60.0)?;
            }
            app.render()?;
            assert!(
                app.drawer
                    .as_ref()
                    .is_some_and(|drawer| !drawer.is_moving())
            );
            assert_eq!([slot(app, 0), slot(app, 1)], main);

            // Each of its apps can be pointed at, and stands for its windows.
            for (index, id) in [(2, "muelle:away:both"), (3, "muelle:away:far")] {
                app.on_mouse_leave()?;
                app.amount = Spring::at(0.0, 24.0);
                app.move_pointer(screen_point(middle(slot(app, index))?))?;
                assert_eq!(app.hovered, Some(index), "{edge:?}");
                assert!(!app.on_button && app.points_at_drawer());
                assert_eq!(
                    app.preview_target().map(|(id, _)| id.to_owned()),
                    Some(id.to_owned())
                );
            }

            // The dock's own icons are not it, and neither is away from it.
            app.move_pointer(first)?;
            assert!(app.hovering && !app.points_at_drawer(), "{edge:?}");
            app.on_mouse_leave()?;
            assert!(!app.points_at_drawer());
            app.watch_drawer()?;
            assert!(app.drawer.as_ref().is_some_and(Drawer::is_open));
            if let Some(drawer) = &mut app.drawer {
                drawer.left_at = Instant::now().checked_sub(FOLD_DELAY);
            }
            app.watch_drawer()?;
            assert!(app.drawer.as_ref().is_some_and(|drawer| !drawer.is_open()));
            if let Some(drawer) = &mut app.drawer {
                drawer.motion.target = 1.0;
            }

            // Picking one asks for its window here and starts folding.
            assert!(matches!(
                app.bring_here(4)?,
                Some(Outside::MoveToScreen { hwnd: 4, .. })
            ));
            assert!(app.drawer.as_ref().is_some_and(|drawer| !drawer.is_open()));
            app.step_drawer(1.0 / 60.0)?;
            app.render()?;
            assert!(app.is_animating());

            app.move_pointer(first)?;
            assert_eq!(app.hovered, Some(0));
            app.on_mouse_leave()?;
            app.drawer = None;
        }
        Ok(())
    }
}
