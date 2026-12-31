//! The app tray's life: it opens under the menu bar's arrow with the icons
//! Windows hides, passes clicks on to their apps, shows an app's menu in ours,
//! and closes when anything else is clicked. Closed, nothing of it runs.
//!
//! Explorer and the apps are asked on threads of their own: either may take
//! its time.
use super::{
    App, MenuRequest, MenuTarget, Outside,
    desktop::{post, set_timer, stop_timer},
    with_app_then,
};
use crate::{
    app_tray::{
        grid::{CELL, Grid, Step},
        tip::Tip,
        view::{CLOSE_MS, View},
    },
    appearance::{self, Look},
    control_center::{
        view::{BELOW, GAP, SIDE},
        window::{Event, Key, Window},
    },
    menu::{self, MenuItem, MenuStyle, Placement},
};
use anyhow::{Context, Result};
use muelle_shell::{
    app_menu::{self, Answer, Row},
    icons::IconImage,
    launcher, log,
    system::{self, Monitor},
    tray_icons::{self, Click, TrayIcon},
};
use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        Input::KeyboardAndMouse::{
            VIRTUAL_KEY, VK_APPS, VK_DOWN, VK_ESCAPE, VK_F10, VK_LEFT, VK_RETURN, VK_RIGHT,
            VK_SPACE, VK_UP,
        },
        WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, WM_APP},
    },
};

/// The icons have been read, and an app has answered a right click.
pub(super) const READ: u32 = WM_APP + 125;
pub(super) const ANSWERED: u32 = WM_APP + 126;
/// The panel is gone; the pointer has rested on an icon; the icons may have
/// changed.
pub(super) const TIMER: usize = 40;
pub(super) const TIP_TIMER: usize = 41;
pub(super) const READ_TIMER: usize = 42;
/// An app's own menu may be gone.
pub(super) const GUEST_TIMER: usize = 44;

const TIP_MS: u32 = 450;
const READ_MS: u32 = 1000;
const GUEST_MS: u32 = 60;
/// How long after its menu an app may still come to the front. Taking the
/// keyboard back before that would leave its window behind the others.
const COMES_WITHIN: Duration = Duration::from_millis(1500);
/// From the panel to the display's edge.
const MARGIN: f32 = 14.0;
/// How long the panel's window stays after a choice, for the app to come to
/// the front: only who has the keyboard can hand it over.
const COMING: Duration = Duration::from_millis(1300);

static ICONS: Mutex<Option<Option<Vec<TrayIcon>>>> = Mutex::new(None);
static ANSWER: Mutex<Option<Asked>> = Mutex::new(None);

/// A right click that has been passed on.
struct Asked {
    icon: TrayIcon,
    at: (i32, i32),
    answer: Answer,
}

/// A row of an app's menu: its place there, and its name at each step.
pub(super) type Way = (Vec<usize>, Vec<String>);

#[derive(Default)]
pub(super) struct State {
    open: Option<Open>,
    leaving: Option<Leaving>,
    /// Opens under this arrow once the icons are read.
    wanted: Option<POINT>,
    /// The display it was open on when the button went down on a menu bar.
    at_press: Option<RECT>,
}

struct Leaving {
    open: Open,
    gone: Instant,
    until: Instant,
}

struct Open {
    /// The view goes first: it is drawn in the window.
    view: View,
    window: Window,
    icons: Vec<TrayIcon>,
    grid: Grid,
    look: Look,
    screen: RECT,
    scale: f32,
    /// The panel's corner on the screen, and the arrow from there, in pixels.
    corner: (i32, i32),
    from: f32,
    lit: Option<usize>,
    pressed: Option<usize>,
    tip: Option<Tip>,
    /// An app has been asked for its menu, and may come to the front for it.
    asking: bool,
    guest: Option<Guest>,
}

/// The menu an app shows itself, over the panel.
struct Guest {
    window: isize,
    /// When it closed. The app still has the keyboard then, in a window
    /// nobody sees.
    gone: Option<Instant>,
}

pub(crate) fn event(event: Event) {
    with_app_then("bandeja de aplicaciones", |app| app.tray_event(event));
}

fn read_icons() {
    let started = thread::Builder::new()
        .name("muelle-tray-icons".into())
        .spawn(|| {
            let icons = tray_icons::read();
            *ICONS.lock().unwrap_or_else(|error| error.into_inner()) = Some(icons);
            post(READ, 0, 0);
        });
    if let Err(error) = started {
        log::line(&format!("bandeja de aplicaciones: {error}"));
    }
}

fn pointer() -> Option<(i32, i32)> {
    let mut at = POINT::default();
    // SAFETY: A valid output.
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some((at.x, at.y))
}

/// The left end of a panel so wide, centred under `x` but on the display.
fn left_of(screen: RECT, scale: f32, width: i32, x: i32) -> i32 {
    let margin = (MARGIN * scale).round() as i32;
    (x - width / 2)
        .min(screen.right - margin - width)
        .max(screen.left + margin)
}

/// An app's rows as ours, and the way to each command's row.
fn items(rows: Vec<Row>, before: &Way, ways: &mut Vec<Way>) -> Vec<MenuItem> {
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let way = |text: &str| {
                let (mut places, mut names) = before.clone();
                places.push(index);
                names.push(text.to_owned());
                (places, names)
            };
            match row {
                Row::Divider => MenuItem::Separator,
                Row::Choice {
                    text,
                    ticked,
                    enabled,
                } => {
                    ways.push(way(&text));
                    MenuItem::Action {
                        command: ways.len() as u32,
                        label: text,
                        checked: ticked,
                        enabled,
                        icon: None,
                    }
                }
                Row::More {
                    text,
                    enabled,
                    rows,
                } => MenuItem::Submenu {
                    items: items(rows, &way(&text), ways),
                    label: text,
                    enabled,
                },
            }
        })
        .collect()
}

impl Open {
    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    /// A point of the window on the panel, in logical pixels.
    fn on_panel(&self, x: f32, y: f32) -> (f32, f32) {
        let from = |v: f32, room: f32| (v - self.px(room) as f32) / self.scale;
        (from(x, SIDE), from(y, GAP))
    }

    fn is_inside(&self, (x, y): (f32, f32)) -> bool {
        let (width, height) = self.grid.size();
        (0.0..width).contains(&x) && (0.0..height).contains(&y)
    }

    /// An icon's button on the screen.
    fn button(&self, index: usize) -> RECT {
        let (x, y) = self.grid.cell(index);
        let (left, top) = (self.corner.0 + self.px(x), self.corner.1 + self.px(y));
        RECT {
            left,
            top,
            right: left + self.px(CELL),
            bottom: top + self.px(CELL),
        }
    }

    fn middle(&self, index: usize) -> (i32, i32) {
        let button = self.button(index);
        (
            (button.left + button.right) / 2,
            (button.top + button.bottom) / 2,
        )
    }

    fn light(&mut self, index: Option<usize>) -> Result<()> {
        if index == self.lit {
            return Ok(());
        }
        self.lit = index;
        // From one icon to the next, the words follow at once.
        let had = self.tip.take().is_some();
        match index {
            Some(_) => set_timer(TIP_TIMER, if had { 1 } else { TIP_MS }),
            None => stop_timer(TIP_TIMER),
        }
        self.view.light(index)
    }

    /// The keyboard is somebody else's for now, and so is the pointer.
    fn is_waiting(&self) -> bool {
        let shows = self
            .guest
            .as_ref()
            .is_some_and(|guest| guest.gone.is_none());
        self.asking || shows
    }

    fn hush(&mut self) {
        self.tip = None;
        stop_timer(TIP_TIMER);
    }

    fn draw(&mut self, gfx: &crate::gfx::Gfx) -> Result<()> {
        let images: Vec<&IconImage> = self.icons.iter().map(|icon| &icon.image).collect();
        self.grid = Grid::of(images.len());
        let corner = (self.px(SIDE) as f32, self.px(GAP) as f32);
        let view = View::new(gfx, self.look, self.scale, &images, corner, self.from)?;
        self.window.set_root(view.root())?;
        self.view = view;
        let (width, height) = room(self.grid, self.scale);
        self.window.resize(width, height);
        self.lit = self.lit.filter(|&index| index < self.icons.len());
        self.view.light(self.lit)
    }
}

/// The window for a panel, with room for its shadow.
fn room(grid: Grid, scale: f32) -> (i32, i32) {
    let px = |v: f32| (v * scale).round() as i32;
    let (width, height) = grid.size();
    (px(width) + 2 * px(SIDE), px(GAP) + px(height) + px(BELOW))
}

impl App {
    /// The arrow was clicked; `anchor` is the bar's lower edge under it.
    pub(super) fn toggle_app_tray(&mut self, anchor: POINT) {
        let screen = system::monitor_at(anchor).map(|monitor| monitor.screen);
        // What the press itself closed counts: the click must not reopen it.
        let open = self.app_tray.open.as_ref().map(|open| open.screen);
        let there = open.or(self.app_tray.at_press.take());
        let coming = self.app_tray.wanted.take().is_some();
        self.close_app_tray();
        if coming || there.is_some() && there == screen {
            return;
        }
        self.app_tray.wanted = Some(anchor);
        read_icons();
    }

    pub(super) fn note_app_tray_press(&mut self) {
        self.app_tray.at_press = self.app_tray.open.as_ref().map(|open| open.screen);
    }

    /// The icons have been read, to open with or to see what changed.
    pub(super) fn app_tray_read(&mut self) -> Result<()> {
        let read = ICONS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        let Some(read) = read else {
            return Ok(());
        };
        let icons = read.unwrap_or_default();
        if let Some(anchor) = self.app_tray.wanted.take() {
            if icons.is_empty() {
                // This Windows keeps them to itself, or there are none.
                launcher::toggle_hidden_icons((anchor.x, anchor.y));
                return Ok(());
            }
            let monitor = system::monitor_at(anchor).context("no display under the arrow")?;
            self.close_preview();
            self.close_group_view();
            self.open_app_tray(anchor, &monitor, icons)?;
            if let Some(open) = &mut self.app_tray.open {
                open.window.show();
            }
            return Ok(());
        }
        let look = appearance::menu_bar();
        let Some(open) = &mut self.app_tray.open else {
            return Ok(());
        };
        if open.is_waiting() || self.menu_open {
            return Ok(());
        }
        if icons.is_empty() {
            self.close_app_tray();
            return Ok(());
        }
        let same = open.look == look
            && open.icons.len() == icons.len()
            && (open.icons.iter().zip(&icons)).all(|(old, new)| old.image == new.image);
        (open.icons, open.look) = (icons, look);
        if !same {
            open.hush();
            open.draw(&self.gfx)?;
        }
        Ok(())
    }

    /// Everything but showing the window.
    fn open_app_tray(
        &mut self,
        anchor: POINT,
        monitor: &Monitor,
        icons: Vec<TrayIcon>,
    ) -> Result<()> {
        self.app_tray.leaving = None;
        let (scale, look) = (monitor.scale, appearance::menu_bar());
        let px = |v: f32| (v * scale).round() as i32;
        let grid = Grid::of(icons.len());
        let left = left_of(monitor.screen, scale, px(grid.size().0), anchor.x);
        let from = (anchor.x - left) as f32;
        let images: Vec<&IconImage> = icons.iter().map(|icon| &icon.image).collect();
        let corner = (px(SIDE) as f32, px(GAP) as f32);
        let view = View::new(&self.gfx, look, scale, &images, corner, from)?;
        let (width, height) = room(grid, scale);
        let bounds = RECT {
            left: left - px(SIDE),
            top: anchor.y,
            right: left - px(SIDE) + width,
            bottom: anchor.y + height,
        };
        let window = Window::new(&self.gfx, bounds, view.root(), event)?;
        view.open()?;
        self.app_tray.open = Some(Open {
            view,
            window,
            icons,
            grid,
            look,
            screen: monitor.screen,
            scale,
            corner: (left, anchor.y + px(GAP)),
            from,
            lit: None,
            pressed: None,
            tip: None,
            asking: false,
            guest: None,
        });
        set_timer(READ_TIMER, READ_MS);
        Ok(())
    }

    pub(super) fn app_tray_is_open(&self) -> bool {
        self.app_tray.open.is_some()
    }

    pub(super) fn is_app_tray(&self, hwnd: isize) -> bool {
        let is = |open: &Open| open.window.hwnd() == HWND(hwnd as *mut _);
        let State { open, leaving, .. } = &self.app_tray;
        open.as_ref().is_some_and(is) || leaving.as_ref().is_some_and(|one| is(&one.open))
    }

    pub(super) fn close_app_tray(&mut self) {
        self.app_tray.wanted = None;
        self.shut_app_tray(false);
    }

    /// `coming`: an app is on its way to the front.
    fn shut_app_tray(&mut self, coming: bool) {
        let Some(mut open) = self.app_tray.open.take() else {
            return;
        };
        open.hush();
        stop_timer(READ_TIMER);
        stop_timer(GUEST_TIMER);
        let gone = Instant::now() + Duration::from_millis(CLOSE_MS);
        let until = if coming {
            gone + COMING
        } else {
            open.window.leave();
            gone
        };
        match open.view.close() {
            Ok(()) => self.app_tray.leaving = Some(Leaving { open, gone, until }),
            Err(error) => crate::recovery::graphics_error(&error),
        }
        set_timer(TIMER, CLOSE_MS as u32 + 1);
    }

    /// At once, with nothing to see: the display it is on may be gone.
    pub(super) fn drop_app_tray(&mut self) {
        self.app_tray = State::default();
        for timer in [TIMER, TIP_TIMER, READ_TIMER, GUEST_TIMER] {
            stop_timer(timer);
        }
    }

    pub(super) fn app_tray_timer(&mut self) {
        stop_timer(TIMER);
        let now = Instant::now();
        match &self.app_tray.leaving {
            Some(one) if one.until <= now => self.app_tray.leaving = None,
            Some(one) => {
                if one.gone <= now {
                    one.open.window.shrink();
                }
                let wait = one.until.saturating_duration_since(now);
                set_timer(TIMER, wait.as_millis() as u32 + 1);
            }
            None => {}
        }
    }

    pub(super) fn app_tray_read_due(&mut self) {
        let busy = self.menu_open || self.app_tray.open.as_ref().is_some_and(Open::is_waiting);
        if self.app_tray.open.is_none() {
            stop_timer(READ_TIMER);
        } else if !busy {
            read_icons();
        }
    }

    pub(super) fn app_tray_tip(&mut self) -> Result<()> {
        stop_timer(TIP_TIMER);
        let Some(open) = &mut self.app_tray.open else {
            return Ok(());
        };
        let Some(index) = open.lit.filter(|_| !open.is_waiting() && !self.menu_open) else {
            return Ok(());
        };
        let text = &open.icons[index].text;
        if !text.is_empty() {
            let button = open.button(index);
            let tip = Tip::show(&self.gfx, open.look, open.scale, text, button, open.screen)?;
            open.tip = Some(tip);
        }
        Ok(())
    }

    fn tray_event(&mut self, event: Event) -> Result<Option<Outside>> {
        let menu_open = self.menu_open;
        let Some(open) = &mut self.app_tray.open else {
            return Ok(None);
        };
        match event {
            // The app that was asked, or its menu, has the keyboard for now.
            Event::Away if open.is_waiting() || menu_open || open.window.is_in_front() => {}
            Event::Away => self.close_app_tray(),
            Event::Leave => {
                if !open.is_waiting() && !menu_open {
                    open.light(None)?;
                }
            }
            Event::Move(x, y, _) => {
                if !open.is_waiting() {
                    let at = open.on_panel(x, y);
                    open.light(open.grid.at(at))?;
                }
            }
            Event::Press(x, y) | Event::DoublePress(x, y) => {
                let at = open.on_panel(x, y);
                if !open.is_inside(at) {
                    self.close_app_tray();
                    return Ok(None);
                }
                open.hush();
                open.pressed = open.grid.at(at);
                if matches!(event, Event::DoublePress(..)) {
                    // Told at once, as Windows does; its release is not one.
                    if let Some(index) = open.pressed.take() {
                        open.click(index, Click::Double, pointer());
                    }
                }
            }
            Event::Release(x, y) => {
                let hit = open.grid.at(open.on_panel(x, y));
                if let Some(index) = open.pressed.take().filter(|&index| Some(index) == hit) {
                    open.click(index, Click::Left, pointer());
                }
            }
            Event::Context(x, y) => {
                if let Some(index) = open.grid.at(open.on_panel(x, y)) {
                    open.ask(index, pointer())?;
                }
            }
            Event::Key(key) => return self.tray_key(key),
            Event::Wheel(_) | Event::Text(_) => {}
        }
        Ok(None)
    }

    fn tray_key(&mut self, key: Key) -> Result<Option<Outside>> {
        let Some(open) = self
            .app_tray
            .open
            .as_mut()
            .filter(|open| !open.is_waiting())
        else {
            return Ok(None);
        };
        let step = match VIRTUAL_KEY(key.code) {
            VK_ESCAPE => {
                self.close_app_tray();
                return Ok(None);
            }
            VK_LEFT => Step::Left,
            VK_RIGHT => Step::Right,
            VK_UP => Step::Up,
            VK_DOWN => Step::Down,
            code => {
                let Some(index) = open.lit else {
                    return Ok(None);
                };
                match code {
                    VK_RETURN | VK_SPACE => open.click(index, Click::Left, None),
                    VK_APPS => open.ask(index, None)?,
                    VK_F10 if key.shift => open.ask(index, None)?,
                    _ => {}
                }
                return Ok(None);
            }
        };
        let to = open.grid.step(open.lit, step);
        open.light(to)?;
        Ok(None)
    }

    /// An app has answered a right click.
    pub(super) fn app_tray_answered(&mut self) -> Result<Option<Outside>> {
        let asked = ANSWER
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        let (Some(asked), Some(open)) = (asked, &mut self.app_tray.open) else {
            return Ok(None);
        };
        open.asking = false;
        let rows = match asked.answer {
            Answer::Menu(rows) => rows,
            // Its own is over the panel, which waits for it. Without any, the
            // app may have taken the keyboard all the same.
            Answer::Own(window, _) => {
                open.host(window);
                return Ok(None);
            }
            Answer::Nothing => {
                open.host(0);
                return Ok(None);
            }
        };
        // The app took the keyboard to open its menu. Ours gives it back to
        // whoever has it now, and that has to be the panel.
        open.window.take();
        let mut ways = Vec::new();
        let items = items(rows, &Way::default(), &mut ways);
        Ok(Some(Outside::Menu(MenuRequest {
            gfx: self.gfx.clone(),
            target: MenuTarget::Tray {
                icon: asked.icon,
                at: asked.at,
                ways,
            },
            items,
            anchor: POINT {
                x: asked.at.0,
                y: asked.at.1,
            },
            style: MenuStyle::Mac,
            placement: Placement::Pointer,
            look: open.look,
        })))
    }

    /// An app shows its own menu, or did just now. The panel stays for it,
    /// and after it, until something else comes to the front.
    pub(super) fn app_tray_guest(&mut self) -> Result<()> {
        let open = self.app_tray.open.as_mut();
        let Some((open, mut guest)) = open.and_then(|open| {
            let guest = open.guest.take()?;
            Some((open, guest))
        }) else {
            stop_timer(GUEST_TIMER);
            return Ok(());
        };
        if app_menu::is_seen(guest.window) {
            open.guest = Some(guest);
            return Ok(());
        }
        // SAFETY: Read-only.
        let front = unsafe { GetForegroundWindow() };
        if open.window.is_in_front() || app_menu::is_seen(front.0 as isize) {
            stop_timer(GUEST_TIMER);
            return self.app_tray_after_menu();
        }
        if guest.gone.is_none() {
            guest.gone = Some(Instant::now());
            open.light(None)?;
        } else if guest.gone.is_some_and(|gone| gone.elapsed() > COMES_WITHIN) {
            open.window.take();
        }
        open.guest = Some(guest);
        Ok(())
    }

    /// A menu has closed: if that was by a click somewhere else, the panel
    /// has not heard of it.
    pub(super) fn app_tray_after_menu(&mut self) -> Result<()> {
        let Some(open) = &mut self.app_tray.open else {
            return Ok(());
        };
        if !open.window.is_in_front() {
            self.close_app_tray();
            return Ok(());
        }
        open.light(None)
    }

    /// A row of an app's menu was chosen in ours.
    pub(super) fn app_tray_command(
        &mut self,
        icon: TrayIcon,
        at: (i32, i32),
        ways: &[Way],
        command: u32,
    ) {
        let way = (command as usize)
            .checked_sub(1)
            .and_then(|index| ways.get(index));
        let Some((places, names)) = way.cloned() else {
            return;
        };
        self.shut_app_tray(true);
        let started = thread::Builder::new()
            .name("muelle-tray-choice".into())
            .spawn(move || match app_menu::choose(&icon, at, &places, &names) {
                Ok(true) => {}
                Ok(false) => log::line("bandeja de aplicaciones: la opción ya no está"),
                Err(error) => log::line(&format!("bandeja de aplicaciones: {error}")),
            });
        if let Err(error) = started {
            log::line(&format!("bandeja de aplicaciones: {error}"));
        }
    }
}

impl Open {
    /// Passes a click on. The panel stays until the app comes to the front.
    fn click(&mut self, index: usize, click: Click, at: Option<(i32, i32)>) {
        self.hush();
        let at = at.unwrap_or_else(|| self.middle(index));
        let icon = self.icons[index].clone();
        let started = thread::Builder::new()
            .name("muelle-tray-click".into())
            .spawn(move || {
                if let Err(error) = icon.click_in_place(click, at) {
                    log::line(&format!("bandeja de aplicaciones: {error}"));
                }
            });
        if let Err(error) = started {
            log::line(&format!("bandeja de aplicaciones: {error}"));
        }
    }

    /// Lets an app show its own menu.
    fn host(&mut self, window: isize) {
        self.guest = Some(Guest { window, gone: None });
        set_timer(GUEST_TIMER, GUEST_MS);
    }

    /// Asks an app for its menu, if none has been asked.
    fn ask(&mut self, index: usize, at: Option<(i32, i32)>) -> Result<()> {
        if self.asking {
            return Ok(());
        }
        self.guest = None;
        stop_timer(GUEST_TIMER);
        self.light(Some(index))?;
        self.hush();
        let at = at.unwrap_or_else(|| self.middle(index));
        let icon = self.icons[index].clone();
        self.asking = true;
        let started = thread::Builder::new()
            .name("muelle-tray-menu".into())
            .spawn(move || {
                // Known by the time ours opens.
                let _ = menu::needs_native_menu();
                let answer = app_menu::ask(&icon, at).unwrap_or_else(|error| {
                    log::line(&format!("bandeja de aplicaciones: {error}"));
                    Answer::Nothing
                });
                match &answer {
                    Answer::Menu(_) => {}
                    Answer::Own(_, what) => {
                        log::line(&format!("bandeja de aplicaciones: menú propio: {what}"));
                    }
                    Answer::Nothing => {
                        log::line("bandeja de aplicaciones: el clic derecho no abrió nada");
                    }
                }
                *ANSWER.lock().unwrap_or_else(|error| error.into_inner()) =
                    Some(Asked { icon, at, answer });
                post(ANSWERED, 0, 0);
            });
        if started.is_err() {
            self.asking = false;
        }
        started.context("no thread for a menu")?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "app_tray_tests.rs"]
pub(super) mod tests;
