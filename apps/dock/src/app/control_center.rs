//! The control center's life: it opens under its icon in the menu bar, hears
//! from Session Desk while it is open, and closes when anything else is
//! clicked. Closed, nothing of it runs.
#[path = "control_center/controls.rs"]
mod controls;
pub(super) use controls::{SOUND, VOLUME_TIMER, WORKED};

use super::{
    App, Outside,
    desktop::{post, set_timer, stop_timer},
    with_app_then,
};
use crate::{
    appearance::{self, Look},
    control_center::{
        face::face,
        field::Move,
        layout::{WIDTH, Words},
        live::UNFOLD_MS,
        tile::{Do, Hit, Id, Tile},
        view::{CLOSE_MS, GAP, SIDE, View},
        window::{Event, Key, Window},
    },
    work_timer,
};
use anyhow::{Context, Result};
use controls::Hands;
use muelle_core::work_timer::State as Work;
use muelle_desk::{Link, News, Place};
use muelle_shell::{
    clipboard, log,
    system::{self, Monitor},
    tracker,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, VIRTUAL_KEY, VK_A, VK_BACK, VK_C, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
            VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
            VK_V, VK_X,
        },
        WindowsAndMessaging::WM_APP,
    },
};

/// Session Desk said something.
pub(super) const NEWS: u32 = WM_APP + 122;
/// A ticked card has been seen long enough, or the panel has closed.
pub(super) const TIMER: usize = 38;

/// From the panel's right end to its icon, and to the display's edge.
const ICON: f32 = 96.0;
const MARGIN: f32 = 14.0;
/// How far a list goes with an arrow key, and with a notch of the wheel.
const ROW: f32 = 37.0;
const NOTCH: f32 = 74.0;
const LONGEST: u32 = 600;
/// How long Session Desk's window may take to come up.
const COMING: Duration = Duration::from_millis(1300);

#[derive(Default)]
pub(super) struct State {
    /// Kept between openings: the cards seen last, and what was being
    /// written. Never on disk.
    tile: Tile,
    /// The card that the work timer was started on.
    card: Option<Id>,
    open: Option<Open>,
    leaving: Option<Leaving>,
    /// The display it was open on when the button went down on a menu bar.
    at_press: Option<RECT>,
}

/// A panel on its way out.
struct Leaving {
    open: Open,
    /// When there is nothing left to see of it.
    gone: Instant,
    /// How long its window stays after that, to hand the keyboard over.
    until: Instant,
}

struct Open {
    /// The view goes first: it is drawn in the window.
    view: View,
    window: Window,
    look: Look,
    link: Option<Link>,
    program: Option<PathBuf>,
    /// The switches, the timer and the sliders.
    hands: Hands,
    /// The display it is on.
    screen: RECT,
    scale: f32,
    /// The tallest it may be there, in logical pixels.
    most: f32,
    /// How tall its window is, in pixels, and how much less it may be from
    /// when on.
    room: i32,
    shrinks: Option<(i32, Instant)>,
    /// Its icon, in logical pixels from the panel's left end.
    icon: f32,
    /// Where the pointer is on the panel.
    pointer: Option<(f32, f32)>,
    pressed: Option<Hit>,
    /// Selecting text with the button held.
    selecting: bool,
}

fn control_center_event(event: Event) {
    with_app_then("centro de control", |app| app.control_event(event));
}

fn shift_down() -> bool {
    // SAFETY: Reads the state of a key.
    unsafe { GetKeyState(i32::from(VK_SHIFT.0)) < 0 }
}

/// The file in the title of an FL Studio window: "Paper Boats.flp - FL
/// Studio 2025".
fn project_in(title: &str) -> Option<String> {
    let lower = title.to_ascii_lowercase();
    let end = lower.find(".flp")? + ".flp".len();
    let name = title[..end].rsplit(['\\', '/']).next()?.trim();
    (name.len() > ".flp".len()).then(|| name.to_owned())
}

fn is_fl_studio(program: &str) -> bool {
    let name = Path::new(program).file_stem();
    let name = name.map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
    name == "fl" || name.starts_with("fl64")
}

/// The panel on a display, for an icon at `x`: its left end and that of the
/// icon on it, the latter in logical pixels.
fn place(screen: RECT, scale: f32, x: i32) -> (i32, f32) {
    let px = |v: f32| (v * scale).round() as i32;
    let most = screen.right - px(WIDTH + MARGIN);
    let left = (x - px(WIDTH - ICON))
        .min(most)
        .max(screen.left + px(MARGIN));
    let icon = (x - left) as f32 / scale;
    (left, icon.clamp(0.0, WIDTH))
}

impl Open {
    /// Gives the panel a window as tall as it is, before it grows and only
    /// once it has shrunk.
    fn make_room(&mut self) {
        let room = self.view.room();
        if room >= self.room {
            self.fit(room);
        } else if self.shrinks.is_none_or(|(to, _)| to != room) {
            let rests = Instant::now() + Duration::from_millis(UNFOLD_MS);
            self.shrinks = Some((room, rests));
        }
    }

    fn shrink(&mut self, now: Instant) {
        if let Some((room, _)) = self.shrinks.filter(|(_, at)| *at <= now) {
            self.fit(room);
        }
    }

    fn fit(&mut self, room: i32) {
        self.shrinks = None;
        if self.room != room {
            let px = |v: f32| (v * self.scale).round() as i32;
            self.window.resize(px(WIDTH) + 2 * px(SIDE), room);
            self.room = room;
        }
    }
}

impl App {
    /// The icon was clicked; it is under `anchor`.
    pub(super) fn toggle_control_center(&mut self, anchor: POINT) -> Result<()> {
        let monitor = system::monitor_at(anchor).context("no display under the icon")?;
        if self.icon_closes(monitor.screen) {
            return Ok(());
        }
        self.close_app_tray();
        self.close_preview();
        self.close_group_view();
        self.open_control_center(anchor, &monitor)?;
        if let Some(open) = &mut self.control.open {
            open.window.show();
        }
        Ok(())
    }

    /// The button went down on a menu bar; its click comes when it is let go.
    pub(super) fn note_bar_press(&mut self) {
        self.note_app_tray_press();
        self.control.at_press = self.control.open.as_ref().map(|open| open.screen);
    }

    /// Closes the panel; whether that is all a click on the icon does on the
    /// display `screen`.
    fn icon_closes(&mut self, screen: RECT) -> bool {
        // What the press itself closed counts: the click must not reopen it.
        let open = self.control.open.as_ref().map(|open| open.screen);
        let there = open.or(self.control.at_press);
        self.control.at_press = None;
        self.close_control_center();
        there == Some(screen)
    }

    /// Everything but showing the window.
    fn open_control_center(&mut self, anchor: POINT, monitor: &Monitor) -> Result<()> {
        self.control.leaving = None;
        let project = self.fl_project();
        let timed = self.control.card.clone();
        self.control.tile.open(project, timed);

        let (scale, look) = (monitor.scale, appearance::menu_bar());
        let (left, icon) = place(monitor.screen, scale, anchor.x);
        let counts = self.control.tile.counts();
        let under = (monitor.screen.bottom - anchor.y) as f32 / scale;
        let most = under - GAP - MARGIN;
        let view = View::new(&self.gfx, look, scale, icon, counts, most)?;
        let px = |v: f32| (v * scale).round() as i32;
        let left = left - px(SIDE);
        // As tall as it takes once it is drawn.
        let bounds = RECT {
            left,
            top: anchor.y,
            right: left + px(WIDTH) + 2 * px(SIDE),
            bottom: anchor.y + 1,
        };
        let window = Window::new(&self.gfx, bounds, view.root(), control_center_event)?;
        let place = Place::find();
        let link = match Link::open(&place.pipe, || post(NEWS, 0, 0)) {
            Ok(link) => Some(link),
            Err(error) => {
                log::line(&format!("centro de control: {error}"));
                self.control.tile.take(News::Gone, Instant::now());
                None
            }
        };
        self.control.open = Some(Open {
            view,
            window,
            look,
            link,
            program: place.program,
            hands: Hands::new(scale),
            screen: monitor.screen,
            scale,
            most,
            room: 0,
            shrinks: None,
            icon,
            pointer: None,
            pressed: None,
            selecting: false,
        });
        self.read_controls();
        self.draw_control_center()?;
        match &self.control.open {
            Some(open) => open.view.open(),
            None => Ok(()),
        }
    }

    /// The project open in FL Studio, going by its window.
    fn fl_project(&self) -> Option<String> {
        let mut open = self.windows.iter().filter(|one| is_fl_studio(&one.app_id));
        open.find_map(|window| project_in(&tracker::title(window.hwnd)))
    }

    /// Whether the control center, the app tray or the start menu is.
    pub(super) fn panel_is_open(&self) -> bool {
        self.control.open.is_some() || self.app_tray_is_open() || self.start_is_open()
    }

    /// Whether a window is that of one of them.
    pub(super) fn is_panel(&self, hwnd: isize) -> bool {
        self.is_control_center(hwnd) || self.is_app_tray(hwnd) || self.is_start_panel(hwnd)
    }

    pub(super) fn close_panels(&mut self) {
        self.close_control_center();
        self.close_app_tray();
        self.close_start_panel();
    }

    pub(super) fn drop_panels(&mut self) {
        self.drop_control_center();
        self.drop_app_tray();
        self.drop_start_panel();
    }

    fn is_control_center(&self, hwnd: isize) -> bool {
        let is = |open: &Open| open.window.hwnd() == HWND(hwnd as *mut _);
        self.control.open.as_ref().is_some_and(is)
            || self
                .control
                .leaving
                .as_ref()
                .is_some_and(|one| is(&one.open))
    }

    pub(super) fn close_control_center(&mut self) {
        self.shut_control_center(false);
    }

    /// `coming`: Session Desk's window is on its way to the front, and only
    /// who has the keyboard can hand it over.
    fn shut_control_center(&mut self, coming: bool) {
        let Some(mut open) = self.control.open.take() else {
            return;
        };
        open.hands.finish();
        let gone = Instant::now() + Duration::from_millis(CLOSE_MS);
        let until = if coming {
            gone + COMING
        } else {
            open.window.leave();
            gone
        };
        match open.view.close() {
            Ok(()) => self.control.leaving = Some(Leaving { open, gone, until }),
            Err(error) => crate::recovery::graphics_error(&error),
        }
        self.time_control_center();
    }

    /// At once, with nothing to see: the display it is on may be gone.
    fn drop_control_center(&mut self) {
        (self.control.open, self.control.leaving) = (None, None);
        stop_timer(TIMER);
    }

    /// Draws what changed, if it is open.
    pub(super) fn draw_control_center(&mut self) -> Result<()> {
        let look = appearance::menu_bar();
        Self::read_timer(&mut self.control);
        let (tile, t) = (&self.control.tile, crate::strings::text());
        let Some(open) = &mut self.control.open else {
            return Ok(());
        };
        if open.look != look {
            let view = View::new(
                &self.gfx,
                look,
                open.scale,
                open.icon,
                tile.counts(),
                open.most,
            )?;
            open.window.set_root(view.root())?;
            (open.look, open.view) = (look, view);
        }
        let left = work_timer::get().shown(Instant::now());
        let now = chrono::Local::now();
        let face = face(tile, left.as_deref(), open.program.is_some(), now, t);
        let controls = &open.hands.controls;
        open.view
            .show(&self.gfx, &face, controls, &Words::of(t), tile.counts())?;
        open.make_room();
        // Something else may be under the pointer now.
        let hit = open.pointer.and_then(|at| open.view.hit(at));
        open.view.hover(hit)?;
        self.time_control_center();
        Ok(())
    }

    /// Waits for the next thing that happens by itself.
    fn time_control_center(&self) {
        let ticked = self.control.open.as_ref().and(self.control.tile.later());
        let now = Instant::now();
        let leaving = self.control.leaving.as_ref();
        let closed = leaving.map(|one| if one.gone > now { one.gone } else { one.until });
        let open = self.control.open.as_ref();
        let shrinks = open.and_then(|open| Some(open.shrinks?.1));
        let next = ticked.into_iter().chain(closed).chain(shrinks).min();
        match next {
            Some(until) => {
                let wait = until.saturating_duration_since(now);
                set_timer(TIMER, wait.as_millis() as u32 + 1);
            }
            None => stop_timer(TIMER),
        }
    }

    pub(super) fn control_center_timer(&mut self) -> Result<()> {
        stop_timer(TIMER);
        let now = Instant::now();
        match &self.control.leaving {
            Some(one) if one.until <= now => self.control.leaving = None,
            Some(one) if one.gone <= now => one.open.window.shrink(),
            _ => {}
        }
        if let Some(open) = &mut self.control.open {
            open.shrink(now);
        }
        if self.control.open.is_some() && self.control.tile.on_time(now) {
            return self.draw_control_center();
        }
        self.time_control_center();
        Ok(())
    }

    pub(super) fn control_center_news(&mut self) -> Result<()> {
        let link = self
            .control
            .open
            .as_ref()
            .and_then(|open| open.link.as_ref());
        let news = link.map(Link::news).unwrap_or_default();
        if news.is_empty() {
            return Ok(());
        }
        for news in news {
            self.control.tile.take(news, Instant::now());
        }
        self.draw_control_center()
    }

    /// The work timer moved on, or was stopped or started somewhere else.
    pub(super) fn control_center_seconds(&mut self) -> Result<()> {
        let runs = !matches!(work_timer::get().state(), Work::Idle | Work::Over);
        if !runs && self.control.card.take().is_some() {
            self.control.tile.set_timed(None);
        }
        self.draw_control_center()
    }

    fn control_event(&mut self, event: Event) -> Result<Option<Outside>> {
        let control = &mut self.control;
        let Some(open) = &mut control.open else {
            return Ok(None);
        };
        match event {
            Event::Away => self.close_control_center(),
            Event::Leave => {
                open.pointer = None;
                open.view.hover(None)?;
            }
            Event::Context(..) => {}
            Event::Move(x, y, down) => {
                let at = open.view.on_panel(x, y);
                open.pointer = Some(at);
                if !down && (open.pressed.is_some() || open.is_dragging()) {
                    // Windows took the pointer away: no release will come.
                    open.selecting = false;
                    open.pressed = None;
                    open.view.press(None)?;
                    open.drop_slider();
                }
                if open.is_dragging() {
                    open.drag(at.0)?;
                } else if open.selecting {
                    if let (Some(to), Some(field)) =
                        (open.view.text_at(at.0), control.tile.field_mut())
                    {
                        field.put(to, true);
                    }
                    self.draw_control_center()?;
                } else {
                    let hit = open.view.hit(at);
                    open.view.hover(hit)?;
                    let held = open.pressed.filter(|pressed| Some(*pressed) == hit);
                    open.view.press(held)?;
                }
            }
            Event::Press(x, y) | Event::DoublePress(x, y) => {
                let at = open.view.on_panel(x, y);
                let inside =
                    (0.0..WIDTH).contains(&at.0) && (0.0..open.view.tall()).contains(&at.1);
                if !inside {
                    self.close_control_center();
                    return Ok(None);
                }
                let hit = open.view.hit(at);
                open.pressed = hit;
                open.view.press(hit)?;
                if let Some(Hit::Control(control)) = hit.filter(|_| !open.is_dragging())
                    && control.is_slider()
                {
                    open.hold(control, at.0)?;
                    return self.draw_control_center().map(|()| None);
                }
                if let (Some(Hit::Field), Some(to), Some(field)) =
                    (hit, open.view.text_at(at.0), control.tile.field_mut())
                {
                    if matches!(event, Event::DoublePress(..)) {
                        field.select_all();
                    } else {
                        field.put(to, shift_down());
                        open.selecting = true;
                    }
                    self.draw_control_center()?;
                }
            }
            Event::Release(x, y) => {
                open.selecting = false;
                open.view.press(None)?;
                let at = open.view.on_panel(x, y);
                let hit = open.view.hit(at);
                let pressed = open.pressed.take();
                if self.let_go(at.0)? {
                    return Ok(None);
                }
                if let Some(hit) = hit.filter(|hit| Some(*hit) == pressed) {
                    return self.press_control_center(hit);
                }
            }
            Event::Wheel(notches) => {
                let at = open.pointer.and_then(|at| open.view.hit(at));
                if let Some(Hit::Control(control)) = at {
                    if open.turn(control, notches) {
                        self.draw_control_center()?;
                    }
                    return Ok(None);
                }
                open.view.scroll(-notches * NOTCH)?;
                let hit = open.pointer.and_then(|at| open.view.hit(at));
                open.view.hover(hit)?;
            }
            Event::Text(text) => {
                if let Some(field) = control.tile.field_mut() {
                    field.insert(&text);
                    self.draw_control_center()?;
                }
            }
            Event::Key(key) => return self.control_key(key),
        }
        Ok(None)
    }

    /// Does what a click on `hit` does.
    fn press_control_center(&mut self, hit: Hit) -> Result<Option<Outside>> {
        if let Hit::Control(control) = hit {
            return self.press_control(control);
        }
        let State { tile, open, .. } = &mut self.control;
        let Some(open) = open else {
            return Ok(None);
        };
        let link = open.link.as_ref();
        let todo = tile.press(hit, Instant::now(), &mut |ask| {
            link.map(|link| link.ask(ask))
        });
        match todo {
            None => self.draw_control_center()?,
            Some(Do::Close) => self.shut_control_center(true),
            Some(Do::Start) => {
                let quiet = || vec!["--quiet".to_owned()];
                let program = open.program.as_ref();
                return Ok(program.map(|program| {
                    Outside::OpenWith(program.to_string_lossy().into_owned(), quiet())
                }));
            }
            Some(Do::Time { on, minutes }) => {
                let minutes = minutes.clamp(1, LONGEST);
                work_timer::change(|timer| timer.start_for(minutes, Instant::now()));
                self.control.card = Some(on);
                self.time_work()?;
                self.draw_control_center()?;
            }
            Some(Do::StopTime) => {
                work_timer::change(|timer| {
                    timer.cancel();
                    timer.open();
                });
                self.control.card = None;
                self.time_work()?;
                self.draw_control_center()?;
            }
        }
        Ok(None)
    }

    fn control_key(&mut self, key: Key) -> Result<Option<Outside>> {
        let State { tile, open, .. } = &mut self.control;
        let Some(open) = open else {
            return Ok(None);
        };
        let link = open.link.as_ref();
        let mut send = |ask| link.map(|link| link.ask(ask));
        let owner = open.window.hwnd().0 as isize;
        let code = VIRTUAL_KEY(key.code);
        let by_word = |plain, word| if key.ctrl { word } else { plain };
        let toward = match code {
            VK_LEFT => Some(by_word(Move::Left, Move::WordLeft)),
            VK_RIGHT => Some(by_word(Move::Right, Move::WordRight)),
            VK_HOME => Some(Move::Start),
            VK_END => Some(Move::End),
            _ => None,
        };
        match code {
            VK_ESCAPE => {
                if !tile.leave() {
                    self.close_control_center();
                    return Ok(None);
                }
            }
            VK_RETURN => tile.enter(&mut send),
            VK_TAB if !key.ctrl => {
                let tab = tile.beside(key.shift);
                tile.press(Hit::Tab(tab), Instant::now(), &mut send);
            }
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                let far = if matches!(code, VK_UP | VK_DOWN) {
                    ROW
                } else {
                    3.0 * ROW
                };
                let up = matches!(code, VK_UP | VK_PRIOR);
                open.view.scroll(if up { -far } else { far })?;
                return Ok(None);
            }
            _ => {
                let Some(field) = tile.field_mut() else {
                    return Ok(None);
                };
                match (toward, code) {
                    (Some(toward), _) => field.go(toward, key.shift),
                    (None, VK_BACK) => {
                        field.erase(by_word(Move::Left, Move::WordLeft));
                    }
                    (None, VK_DELETE) => {
                        field.erase(by_word(Move::Right, Move::WordRight));
                    }
                    (None, VK_A) if key.ctrl => field.select_all(),
                    (None, VK_C | VK_X) if key.ctrl && !field.selected().is_empty() => {
                        let copied = clipboard::set_text(owner, field.selected());
                        if copied && code == VK_X {
                            field.insert("");
                        }
                    }
                    (None, VK_V) if key.ctrl => {
                        if let Some(text) = clipboard::text(owner) {
                            field.insert(&text);
                        }
                    }
                    _ => return Ok(None),
                }
            }
        }
        self.draw_control_center()?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_should_be_read_from_the_title() {
        for (title, project) in [
            ("Paper Boats.flp - FL Studio 2025", Some("Paper Boats.flp")),
            (
                "Paper Boats 2.FLP - FL Studio 21",
                Some("Paper Boats 2.FLP"),
            ),
            (r"D:\Songs\Åska.flp – FL Studio", Some("Åska.flp")),
            ("FL Studio 2025", None),
            (".flp", None),
            ("", None),
        ] {
            assert_eq!(project_in(title).as_deref(), project, "{title}");
        }
        assert!(is_fl_studio(
            r"C:\Program Files\Image-Line\FL Studio 2025\FL64.exe"
        ));
        assert!(is_fl_studio(r"C:\FL\FL64 (scaled).exe") && is_fl_studio("fl.exe"));
        assert!(!is_fl_studio(r"C:\flux.exe") && !is_fl_studio(""));
    }

    #[test]
    fn the_panel_should_stay_on_its_display_and_under_its_icon() {
        let screen = |left, right| RECT {
            left,
            top: 0,
            right,
            bottom: 1080,
        };
        // Room on both sides: the icon is where the panel grows from.
        assert_eq!(place(screen(0, 2560), 1.0, 2300), (2066, 234.0));
        // At the right end the panel stops, and the icon is further along.
        assert_eq!(place(screen(0, 2560), 1.0, 2500), (2216, 284.0));
        for (left, right, scale) in [(2560, 4480, 1.0), (-1920, 0, 1.25), (0, 1366, 2.0)] {
            for x in (left..right).step_by(37) {
                let (at, icon) = place(screen(left, right), scale, x);
                assert!(at >= left && at + (WIDTH * scale) as i32 <= right, "{x}");
                assert!((0.0..=WIDTH).contains(&icon), "{x}");
            }
        }
    }

    /// The whole way: messages to a window past the edge of the displays, and
    /// Session Desk's test copy at the other end. Its cards end as they were.
    #[test]
    #[ignore = "needs Session Desk's test copy or a stand-in, and MUELLE_DESK_TEST"]
    fn native_panel_should_work_from_the_window_to_session_desk() -> Result<()> {
        use crate::{
            app::{APP, visibility::tests::Fixture},
            control_center::{
                controls::Control,
                tile::{Alive, Body},
            },
            gfx::lock_clock::private_gfx,
            lock_clock::tests::pump,
        };
        use windows::Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::{
                GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindow,
                PostMessageW, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
            },
        };
        anyhow::ensure!(
            std::env::var_os("MUELLE_DESK_TEST").is_some(),
            "no test copy"
        );
        let (_queue, _gfx) = private_gfx()?;
        let fixture = Fixture::new()?;
        APP.with(|cell| *cell.borrow_mut() = Some(fixture.app));
        let on = |what: &mut dyn FnMut(&mut App) -> Result<()>| {
            APP.with(|cell| {
                let mut app = cell.try_borrow_mut()?;
                what(app.as_mut().context("no app")?)
            })
        };
        // What the dock's own window would hear.
        let wait = |ms: u64| -> Result<()> {
            for _ in 0..ms / 20 {
                pump(Duration::from_millis(20));
                on(&mut |app| {
                    app.control_center_news()?;
                    app.control_center_worked()?;
                    app.control_center_timer()
                })?;
            }
            Ok(())
        };
        let monitor = Monitor {
            screen: RECT {
                left: 20_000,
                top: 0,
                right: 22_560,
                bottom: 1440,
            },
            work_left: 20_000,
            work_top: 28,
            work_right: 22_560,
            work_bottom: 1440,
            scale: 1.0,
        };
        let anchor = POINT { x: 22_300, y: 28 };
        let mut hwnd = HWND::default();
        on(&mut |app| {
            app.open_control_center(anchor, &monitor)?;
            let open = app.control.open.as_ref().context("not open")?;
            open.window.show_quietly();
            hwnd = open.window.hwnd();
            Ok(())
        })?;
        wait(800)?;
        let post = |message: u32, what: usize, at: isize| {
            // SAFETY: A message to our own window.
            unsafe { PostMessageW(Some(hwnd), message, WPARAM(what), LPARAM(at)) }
        };
        let click = |hit: Hit| -> Result<()> {
            let mut at = 0;
            on(&mut |app| {
                let open = app.control.open.as_ref().context("not open")?;
                let (x, y) = open
                    .view
                    .middle_of(hit)
                    .with_context(|| format!("{hit:?}"))?;
                at = ((y as i32) << 16 | x as i32) as isize;
                Ok(())
            })?;
            post(WM_MOUSEMOVE, 0, at)?;
            post(WM_LBUTTONDOWN, 1, at)?;
            post(WM_LBUTTONUP, 0, at)?;
            wait(100)
        };
        let shown = || -> Result<String> {
            let mut title = String::new();
            on(&mut |app| {
                assert_eq!(app.control.tile.alive(), Alive::Here, "no test copy?");
                title = match app.control.tile.body() {
                    Body::Card(shown) => format!("{} {}", shown.up.card.id, shown.ticked),
                    other => format!("{other:?}").chars().take(8).collect(),
                };
                Ok(())
            })?;
            Ok(title)
        };
        let first = shown()?;
        assert!(first.ends_with("false"), "an open card: {first}");

        click(Hit::Done)?;
        assert_eq!(shown()?, first.replace("false", "true"));
        click(Hit::Done)?;
        assert_eq!(shown()?, first, "taken back");
        click(Hit::Done)?;
        wait(1200)?;
        let second = shown()?;
        assert_ne!(second, first, "the next one");
        // Put back from Recent, where it is the newest.
        click(Hit::Tab(crate::control_center::tile::Tab::Recent))?;
        click(Hit::Restore(0))?;
        wait(300)?;
        click(Hit::Tab(crate::control_center::tile::Tab::Next))?;
        on(&mut |app| {
            assert_eq!(app.control.tile.counts().refused, 0, "everything was done");
            Ok(())
        })?;

        click(Hit::Timer)?;
        let runs = matches!(work_timer::get().state(), Work::Running { .. });
        assert!(runs, "the work timer runs");
        click(Hit::Timer)?;
        assert_eq!(work_timer::get().state(), Work::Idle);

        // Typing, as Windows sends it; then Escape out of the search.
        click(Hit::Pick)?;
        for sign in "å🎵".encode_utf16() {
            post(WM_CHAR, usize::from(sign), 0)?;
        }
        wait(60)?;
        on(&mut |app| {
            let text = app
                .control
                .tile
                .field()
                .map(|field| field.text().to_owned());
            assert_eq!(text.as_deref(), Some("å🎵"));
            Ok(())
        })?;
        post(WM_KEYDOWN, usize::from(VK_ESCAPE.0), 0)?;
        wait(60)?;
        on(&mut |app| {
            assert!(!app.control.tile.is_picking() && app.control.open.is_some());
            Ok(())
        })?;
        // A card from the "+": nothing without words, then there it is.
        on(&mut |app| {
            let field = app.control.tile.field_mut().context("no field")?;
            field.select_all();
            field.insert("");
            Ok(())
        })?;
        click(Hit::Add)?;
        on(&mut |app| {
            assert_eq!(app.control.tile.counts().refused, 1, "it asks for words");
            Ok(())
        })?;
        for sign in "From the plus".encode_utf16() {
            post(WM_CHAR, usize::from(sign), 0)?;
        }
        wait(60)?;
        click(Hit::Add)?;
        wait(300)?;
        on(&mut |app| {
            assert_eq!(app.control.tile.counts().refused, 1, "Session Desk took it");
            let Body::Card(shown) = app.control.tile.body() else {
                anyhow::bail!("no card");
            };
            assert_eq!(shown.up.card.title, "From the plus");
            Ok(())
        })?;
        click(Hit::Done)?;
        wait(1200)?;

        // The timer of the panel's own.
        click(Hit::Control(Control::More))?;
        assert_eq!(work_timer::get().minutes(), 30);
        click(Hit::Control(Control::Start))?;
        let started = work_timer::get();
        assert!(matches!(started.state(), Work::Running { .. }));
        click(Hit::Control(Control::Ring))?;
        let stopped = work_timer::get();
        assert_eq!((stopped.state(), stopped.minutes()), (Work::Idle, 25));

        // The lists: the window grows for them, and shrinks after them.
        let room = || -> Result<(i32, i32)> {
            let (mut rect, mut wanted) = (RECT::default(), 0);
            // SAFETY: Our own window.
            unsafe { GetWindowRect(hwnd, &raw mut rect)? };
            on(&mut |app| {
                let open = app.control.open.as_ref().context("not open")?;
                wanted = open.view.room();
                Ok(())
            })?;
            Ok((rect.bottom - rect.top, wanted))
        };
        let folded = room()?;
        assert_eq!(folded.0, folded.1);
        click(Hit::Control(Control::Outputs))?;
        click(Hit::Control(Control::Apps))?;
        wait(2500)?;
        on(&mut |app| {
            let open = app.control.open.as_ref().context("not open")?;
            assert!(open.hands.controls.apps.is_some(), "the apps are listed");
            Ok(())
        })?;
        let unfolded = room()?;
        assert!(unfolded.0 == unfolded.1 && unfolded.0 > folded.0);
        click(Hit::Control(Control::Outputs))?;
        click(Hit::Control(Control::Apps))?;
        let folding = room()?;
        assert!(folding.0 > folding.1, "not before it has folded");
        wait(800)?;
        assert_eq!(room()?, folded);

        // The icon: the panel may be gone by the time the click comes.
        on(&mut |app| {
            app.note_bar_press();
            app.close_control_center();
            assert!(
                app.icon_closes(monitor.screen),
                "the click must not reopen it"
            );
            assert!(!app.icon_closes(monitor.screen), "the next one may");
            app.open_control_center(anchor, &monitor)?;
            app.note_bar_press();
            assert!(!app.icon_closes(RECT::default()), "that of another display");
            assert!(app.control.open.is_none());
            app.open_control_center(anchor, &monitor)?;
            let open = app.control.open.as_ref().context("not open")?;
            open.window.show_quietly();
            hwnd = open.window.hwnd();
            Ok(())
        })?;
        wait(200)?;
        let post = |message: u32, what: usize, at: isize| {
            // SAFETY: A message to our own window.
            unsafe { PostMessageW(Some(hwnd), message, WPARAM(what), LPARAM(at)) }
        };
        post(WM_KEYDOWN, usize::from(VK_ESCAPE.0), 0)?;
        wait(400)?;
        on(&mut |app| {
            assert!(app.control.open.is_none() && app.control.leaving.is_none());
            Ok(())
        })?;
        // SAFETY: Only asks whether it is still there.
        assert!(
            !unsafe { IsWindow(Some(hwnd)) }.as_bool(),
            "its window is gone"
        );
        // Whoever is at the computer may have changed windows meanwhile.
        let mut front = 0;
        // SAFETY: Reads whose window is in front.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut front)) };
        assert_ne!(front, std::process::id(), "it took the keyboard");
        APP.with(|cell| cell.borrow_mut().take());
        Ok(())
    }
}
