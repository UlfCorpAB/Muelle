//! The start menu's life: it opens above the dock, or in the middle of its
//! display, with the Windows key or a click on the Start icon, and closes when
//! an app is opened or anything else is clicked. Closed, only the keyboard hook
//! and the counts are left of it.
//!
//! The list of apps takes Windows most of a second, so it is read on a thread
//! of its own: a moment after the dock starts, and again each time the menu
//! opens. What changed is then drawn in place.
mod items;
mod search;

use super::{
    App, HIDE_DELAY_MS, HIDE_TIMER, MenuRequest, MenuTarget, Outside,
    desktop::{post, set_timer, stop_timer},
    lifecycle::main_window,
    with_app_then,
};
use crate::{
    appearance::{self, Look},
    control_center::{
        field::{Field, Move},
        view::{BELOW, SIDE},
        window::{Event, Key, Window},
    },
    gfx::menu::Sign,
    menu::{MenuItem, MenuOwner, MenuStyle, Placement},
    start_panel::{
        book::{self, Book},
        catalog::{self, Catalog, Shelf},
        layout::{self, FIELD, Home, Page, Toward, What, Words, columns, power, step},
        pictures::Pictures,
        results::{Kind, Results},
        view::{self, CLOSE_MS, Sheet, View},
    },
    strings,
};
use anyhow::{Context, Result};
use muelle_config::StartMenuPlace;
use muelle_core::{apps::Group, frame::DockEdge};
use muelle_shell::{
    app_counts::{self, Count},
    app_list::{self, Installed},
    clipboard, custom_icons,
    file_search::{Answer, FileSearch},
    log, power_off,
    system::{self, Monitor},
    win_key::WinKey,
};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, VIRTUAL_KEY, VK_A, VK_APPS, VK_BACK, VK_C, VK_DELETE, VK_DOWN, VK_END,
            VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB,
            VK_UP, VK_V, VK_X,
        },
        WindowsAndMessaging::{KillTimer, SetTimer, WM_APP},
    },
};

/// The Windows key was pressed alone; the apps have been read; some icons.
pub(super) const KEY: u32 = WM_APP + 127;
pub(super) const READ: u32 = WM_APP + 128;
pub(super) const PICTURES: u32 = WM_APP + 129;
/// Files and folders have been found.
pub(super) const FILES: u32 = WM_APP + 130;
/// The panel is gone; the dock has started and is at rest.
pub(super) const TIMER: usize = 45;
pub(super) const FIRST_TIMER: usize = 46;

const FIRST_MS: u32 = 3000;
/// A list read so recently is not read again.
const FRESH: Duration = Duration::from_secs(10);
/// From the panel to the dock, and to the display's edges.
const ABOVE: f32 = 12.0;
const MARGIN: f32 = 14.0;
/// How far a notch of the wheel goes.
const NOTCH: f32 = 99.0;
/// How long an app may take to come to the front: only who has the keyboard
/// can hand it over.
const COMING: Duration = Duration::from_millis(1300);
/// The press that closed the panel is the one that is over within this.
const SAME_PRESS: Duration = Duration::from_millis(400);
/// Longer than any name.
const TYPED: usize = 80;

pub(super) const SLEEP: u32 = 1;
pub(super) const RESTART: u32 = 2;
pub(super) const SHUT_DOWN: u32 = 3;

static LIST: Mutex<Option<(Vec<Installed>, Vec<Count>)>> = Mutex::new(None);

pub(super) struct State {
    /// The Windows key is ours for as long as this lives.
    key: Option<WinKey>,
    book: Book,
    catalog: Catalog,
    pictures: Pictures,
    reading: bool,
    read: Option<Instant>,
    /// It opens once the apps have been read.
    wanted: bool,
    /// The apps that had a window when last looked at; nothing before that.
    running: Option<HashSet<String>>,
    open: Option<Open>,
    leaving: Option<Leaving>,
    /// When a click somewhere else closed it.
    closed: Option<Instant>,
    /// It was open when the button went down on the dock.
    at_press: bool,
    /// Off in tests: they never ask for the owner's files.
    search_files: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            key: None,
            book: Book::default(),
            catalog: Catalog::default(),
            pictures: Pictures::new(|| post(PICTURES, 0, 0)),
            reading: false,
            read: None,
            wanted: false,
            running: None,
            open: None,
            leaving: None,
            closed: None,
            at_press: false,
            search_files: true,
        }
    }
}

struct Leaving {
    open: Open,
    /// Has the keyboard until the app that was opened takes it. An ordinary
    /// window: Windows can leave a program always on top that it opens while
    /// a window that is so has the keyboard.
    hand: Option<MenuOwner>,
    gone: Instant,
    until: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Spot(usize),
    Tab(usize),
    Power,
    Field,
}

struct Open {
    /// The view goes first: it is drawn in the window.
    view: View,
    window: Window,
    field: Field,
    page: Page,
    look: Look,
    scale: f32,
    /// In logical pixels.
    size: (f32, f32),
    /// The panel's corner on the screen.
    corner: (i32, i32),
    pressed: Option<Part>,
    selecting: bool,
    /// Where the pointer was last, on the panel.
    pointer: Option<(f32, f32)>,
    /// Looks for files while the panel is open.
    files: Option<FileSearch>,
    /// What it found, or what of that still holds.
    answer: Option<Answer>,
    results: Results,
    /// What is lit was chosen, and is not only the first thing found.
    steered: bool,
}

pub(super) fn event(event: Event) {
    with_app_then("menú de inicio", |app| app.start_event(event));
}

fn read_apps() -> bool {
    let started = thread::Builder::new()
        .name("muelle-start-apps".into())
        .spawn(|| {
            muelle_shell::power::set_thread_efficiency(false);
            // SAFETY: COM for this thread; what is read holds none of it.
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let read = (app_list::read(), app_counts::read());
            if com.is_ok() {
                // SAFETY: Pairs with the call above.
                unsafe { CoUninitialize() };
            }
            *LIST.lock().unwrap_or_else(|error| error.into_inner()) = Some(read);
            post(READ, 0, 0);
        });
    if let Err(error) = &started {
        log::line(&format!("menú de inicio: {error}"));
    }
    started.is_ok()
}

fn shift_down() -> bool {
    // SAFETY: Reads the state of a key.
    unsafe { GetKeyState(i32::from(VK_SHIFT.0)) < 0 }
}

fn words() -> Words {
    let t = strings::text();
    Words {
        most_used: t.start_most_used,
        all_apps: t.start_all_apps,
        recent: t.start_recent,
        a_to_z: t.start_a_to_z,
        empty: t.start_empty,
    }
}

fn shelf_name(shelf: Shelf) -> &'static str {
    let t = strings::text();
    match shelf {
        Shelf::Group(Group::Music) => t.start_music,
        Shelf::Group(Group::Creativity) => t.start_creativity,
        Shelf::Group(Group::Games) => t.start_games,
        Shelf::Group(Group::Internet) => t.start_internet,
        Shelf::Group(Group::Work) => t.start_work,
        Shelf::Group(Group::Tools) => t.start_tools,
        Shelf::Recent => t.start_recent,
        Shelf::All => t.start_a_to_z,
    }
}

fn tabs() -> [&'static str; 7] {
    let mut words = [strings::text().start_all; 7];
    for (word, group) in words[1..].iter_mut().zip(Group::ALL) {
        *word = shelf_name(Shelf::Group(group));
    }
    words
}

fn kinds() -> [&'static str; 5] {
    let t = strings::text();
    [
        t.start_all,
        t.start_apps,
        t.start_files,
        t.start_folders,
        t.start_settings,
    ]
}

/// The picture chosen for an app in the dock, by whichever id it has there.
fn chosen(icons: &BTreeMap<String, String>, app: &catalog::App) -> Option<PathBuf> {
    let file = icons.get(&app.about.id).or_else(|| {
        icons
            .iter()
            .find(|(id, _)| app.is(id))
            .map(|(_, file)| file)
    })?;
    Some(custom_icons::folder().join(file))
}

/// What a page has on it.
fn sheet(
    (catalog, book): (&Catalog, &Book),
    icons: &BTreeMap<String, String>,
    (page, results): (Page, &Results),
    width: f32,
) -> Sheet {
    let (now, words) = (book::now(), words());
    let on = |shelf| catalog.on(shelf, book, now);
    let spots = match page {
        Page::Home => {
            let used = catalog.most_used(book, now, columns(width));
            let tiles: Vec<_> = Shelf::TILES
                .into_iter()
                .map(|shelf| (shelf, on(shelf)))
                .filter(|(_, apps)| !apps.is_empty())
                .collect();
            let home = Home {
                used: &used,
                tiles: &tiles,
            };
            layout::home(width, &home, &words)
        }
        Page::Shelf(shelf) => layout::shelf(width, shelf, &on(shelf), &words),
        Page::Found(kind) => {
            let parts = results.parts(kind, columns(width));
            layout::found(width, &parts, results.nothing())
        }
    };
    let lines = search::lines(results, catalog, icons);
    Sheet::of(spots, catalog, |app| chosen(icons, app), shelf_name).with(lines)
}

/// Where the panel goes on a display: its corner and its size, in pixels,
/// beside the resting dock (`dock`) or in the middle of the display, but
/// always clear of the dock, of the menu bar and of the display's edges.
fn place(
    at: StartMenuPlace,
    screen: RECT,
    work_top: i32,
    dock: Option<(DockEdge, RECT)>,
    scale: f32,
) -> ((i32, i32), (f32, f32)) {
    let px = |v: f32| (v * scale).round() as i32;
    let margin = px(MARGIN);
    let mut free = RECT {
        left: screen.left + margin,
        top: work_top.max(screen.top) + margin,
        right: screen.right - margin,
        bottom: screen.bottom - margin,
    };
    match dock {
        Some((DockEdge::Bottom, dock)) => free.bottom = dock.top - px(ABOVE),
        Some((DockEdge::Left, dock)) => free.left = dock.right + px(ABOVE),
        Some((DockEdge::Right, dock)) => free.right = dock.left - px(ABOVE),
        None => {}
    }
    let size = layout::size((
        (free.right - free.left) as f32 / scale,
        (free.bottom - free.top) as f32 / scale,
    ));
    let (width, height) = (px(size.0), px(size.1));
    // In the middle of something, as far as there is room.
    let across = |of: RECT| {
        let left = of.left + (of.right - of.left - width) / 2;
        left.min(free.right - width).max(free.left)
    };
    let along = |of: RECT| {
        let top = of.top + (of.bottom - of.top - height) / 2;
        top.min(free.bottom - height).max(free.top)
    };
    let corner = match (at, dock) {
        (StartMenuPlace::Center, _) => (across(screen), along(screen)),
        (_, Some((DockEdge::Left, dock))) => (free.left, along(dock)),
        (_, Some((DockEdge::Right, dock))) => (free.right - width, along(dock)),
        (_, dock) => {
            let under = dock.map_or(screen, |(_, dock)| dock);
            (across(under), free.bottom - height)
        }
    };
    (corner, size)
}

/// What the panel opens beside.
struct Beside {
    monitor: Monitor,
    /// The resting dock, without one on screen nothing.
    dock: Option<(DockEdge, RECT)>,
}

/// Where a panel so large opens from: the middle of its edge at the dock, or
/// its own in the middle of the display.
fn opens_from(
    at: StartMenuPlace,
    edge: Option<DockEdge>,
    (width, height): (i32, i32),
) -> (f32, f32) {
    let (width, height) = (width as f32, height as f32);
    match (at, edge) {
        (StartMenuPlace::Center, _) => (width / 2.0, height / 2.0),
        (_, Some(DockEdge::Left)) => (0.0, height / 2.0),
        (_, Some(DockEdge::Right)) => (width, height / 2.0),
        _ => (width / 2.0, height),
    }
}

impl Open {
    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    /// A point of the window on the panel, in logical pixels.
    fn on_panel(&self, x: f32, y: f32) -> (f32, f32) {
        let from = |v: f32| (v - self.px(SIDE) as f32) / self.scale;
        (from(x), from(y))
    }

    fn is_inside(&self, (x, y): (f32, f32)) -> bool {
        (0.0..self.size.0).contains(&x) && (0.0..self.size.1).contains(&y)
    }

    fn part(&self, at: (f32, f32)) -> Option<Part> {
        let view = &self.view;
        if view.is_on_power(at) {
            Some(Part::Power)
        } else if view.is_on_field(at) {
            Some(Part::Field)
        } else {
            let tab = view.tab_at(at).map(Part::Tab);
            tab.or_else(|| view.hit(at).map(Part::Spot))
        }
    }

    /// The pointer has moved, or the page under it.
    fn hover(&mut self) -> Result<()> {
        let part = self.pointer.and_then(|at| self.part(at));
        if self.page.is_found() && !matches!(part, Some(Part::Spot(_))) {
            // What Enter opens stays lit until something else is.
            return self.view.light_power(part == Some(Part::Power));
        }
        self.steered = true;
        self.point()
    }

    /// Lights what the pointer is on.
    fn point(&mut self) -> Result<()> {
        let part = self.pointer.and_then(|at| self.part(at));
        self.view.light_power(part == Some(Part::Power))?;
        self.view.light(match part {
            Some(Part::Spot(at)) => Some(at),
            _ => None,
        })
    }

    fn write(&mut self, gfx: &crate::gfx::Gfx) -> Result<()> {
        let hint = strings::text().start_search;
        self.view.write(gfx, &self.field, hint)
    }
}

impl App {
    /// Settings, or the dock starting: what is switched on.
    pub(super) fn apply_start_setting(&mut self) {
        let start = &mut self.start;
        if !self.config.start_menu {
            self.drop_start_panel();
            self.start.key = None;
            stop_timer(FIRST_TIMER);
            return;
        }
        if start.read.is_none() && !start.reading {
            start.book = Book::open_usual();
            set_timer(FIRST_TIMER, FIRST_MS);
        }
        if !self.config.start_menu_key {
            start.key = None;
        } else if start.key.is_none() {
            // Without it, the key opens Windows' own.
            start.key = WinKey::start(main_window().0 as isize, KEY)
                .inspect_err(|error| log::line(&format!("tecla de Windows: {error}")))
                .ok();
        }
    }

    pub(super) fn first_start_reading(&mut self) {
        stop_timer(FIRST_TIMER);
        self.read_start_apps();
    }

    fn read_start_apps(&mut self) {
        let start = &mut self.start;
        let is_fresh = start.read.is_some_and(|read| read.elapsed() < FRESH);
        if !start.reading && !is_fresh {
            start.reading = read_apps();
        }
    }

    /// The Windows key, or a click on the Start icon. Windows' own Start
    /// opens if ours is switched off or cannot.
    pub(super) fn toggle_start(&mut self) -> Result<Option<Outside>> {
        if !self.config.start_menu {
            return Ok(Some(Outside::OpenStart));
        }
        // What the press itself closed counts: the click must not reopen it.
        let was_open = std::mem::take(&mut self.start.at_press);
        if was_open || self.start.open.is_some() || self.start.wanted {
            self.close_start_panel();
            return Ok(None);
        }
        if self.menu_open || self.drag.is_some() {
            return Ok(None);
        }
        if self.start.catalog.is_empty() {
            self.start.wanted = true;
            stop_timer(FIRST_TIMER);
            self.start.read = None;
            self.read_start_apps();
            if self.start.reading {
                return Ok(None);
            }
            self.start.wanted = false;
            return Ok(Some(Outside::OpenStart));
        }
        self.show_start_panel()
    }

    pub(super) fn start_key(&mut self) -> Result<Option<Outside>> {
        self.start.at_press = false;
        self.toggle_start()
    }

    pub(super) fn note_start_press(&mut self) {
        let closed = self.start.closed.take();
        self.start.at_press =
            self.start.open.is_some() || closed.is_some_and(|at| at.elapsed() < SAME_PRESS);
    }

    fn show_start_panel(&mut self) -> Result<Option<Outside>> {
        self.close_preview();
        self.close_group_view();
        self.close_panels();
        if let Err(error) = self.open_start_panel() {
            self.start.open = None;
            log::line(&format!("menú de inicio: {error:#}"));
            return Ok(Some(Outside::OpenStart));
        }
        self.show_dock_for_start()?;
        if let Some(open) = &mut self.start.open {
            open.window.show();
        }
        self.read_start_apps();
        Ok(None)
    }

    /// In the middle of the display the menu has nothing to do with the dock,
    /// which then hides and comes out as if there were none.
    fn start_is_apart(&self) -> bool {
        self.config.start_menu_place == StartMenuPlace::Center
    }

    /// Whether the dock stays out for the menu it is under.
    pub(super) fn start_holds_dock(&self) -> bool {
        self.start_is_open() && !self.start_is_apart()
    }

    /// Whether the window in front is only the menu in the middle of the
    /// display: a full-screen app under it still keeps the dock away.
    pub(super) fn start_is_over_app(&self, front: isize) -> bool {
        let hand = self
            .start
            .leaving
            .as_ref()
            .and_then(|one| one.hand.as_ref());
        self.start_is_apart()
            && (self.is_start_panel(front) || hand.is_some_and(MenuOwner::is_in_front))
    }

    /// The dock comes out if it is hidden, and stays while the menu is open.
    fn show_dock_for_start(&mut self) -> Result<()> {
        if self.start_is_apart() {
            return Ok(());
        }
        // SAFETY: Our own window's timer.
        unsafe {
            let _ = KillTimer(Some(self.input), HIDE_TIMER);
        }
        if self.slide.target == 0.0 || self.fullscreen {
            return Ok(());
        }
        self.slide.target = 0.0;
        self.last_frame = Instant::now();
        self.place_windows()?;
        self.render()
    }

    /// Everything but showing the window.
    fn open_start_panel(&mut self) -> Result<()> {
        self.start.leaving = None;
        let Beside { monitor, dock } = self.beside_dock().context("no display")?;
        let (scale, look) = (monitor.scale, appearance::current());
        let at = self.config.start_menu_place;
        let (corner, size) = place(at, monitor.screen, monitor.work_top, dock, scale);
        let px = |v: f32| (v * scale).round() as i32;
        let edge = dock.map(|(edge, _)| edge);
        let place = view::Place {
            corner: (px(SIDE) as f32, px(SIDE) as f32),
            from: opens_from(at, edge, (px(size.0), px(size.1))),
        };
        let mut view = View::new(&self.gfx, look, scale, size, place, [&tabs(), &kinds()])?;
        let sheet = self.start_sheet(Page::Home, &Results::default(), size.0);
        view.turn(&self.gfx, sheet, false)?;
        let bounds = RECT {
            left: corner.0 - px(SIDE),
            top: corner.1 - px(SIDE),
            right: corner.0 + px(size.0) + px(SIDE),
            bottom: corner.1 + px(size.1) + px(BELOW),
        };
        let window = Window::new(&self.gfx, bounds, view.root(), event)?;
        view.open()?;
        let mut open = Open {
            view,
            window,
            field: Field::new(TYPED),
            page: Page::Home,
            look,
            scale,
            size,
            corner,
            pressed: None,
            selecting: false,
            pointer: None,
            files: None,
            answer: None,
            results: Results::default(),
            steered: false,
        };
        open.write(&self.gfx)?;
        if self.start.search_files {
            open.files = FileSearch::start(|| post(FILES, 0, 0))
                .inspect_err(|error| log::line(&format!("búsqueda de archivos: {error}")))
                .ok();
        }
        self.start.open = Some(open);
        self.fill_start_panel()
    }

    fn beside_dock(&self) -> Option<Beside> {
        let Some(stage) = &self.stage else {
            return Some(Beside {
                monitor: system::primary_monitor()?,
                dock: None,
            });
        };
        let screen = stage.key.screen;
        let middle = POINT {
            x: (screen.left + screen.right) / 2,
            y: (screen.top + screen.bottom) / 2,
        };
        let monitor = system::monitor_at(middle)?;
        let glass = stage.screen_rect(muelle_core::layout::Rect {
            x: 0.0,
            y: 0.0,
            width: stage.layout.width,
            height: stage.layout.height,
        });
        Some(Beside {
            monitor,
            dock: Some((self.position(), glass)),
        })
    }

    fn start_sheet(&self, page: Page, results: &Results, width: f32) -> Sheet {
        let State { catalog, book, .. } = &self.start;
        let icons = &self.config.custom_icons;
        sheet((catalog, book), icons, (page, results), width)
    }

    /// Puts in the icons there are, and has the others read.
    fn fill_start_panel(&mut self) -> Result<()> {
        let State { open, pictures, .. } = &mut self.start;
        if let Some(open) = open {
            let missing = open.view.fill(&self.gfx, pictures)?;
            pictures.ask(missing);
        }
        Ok(())
    }

    pub(super) fn start_pictures(&mut self) -> Result<()> {
        if self.start.pictures.collect() {
            self.fill_start_panel()?;
        }
        Ok(())
    }

    /// The apps have been read.
    pub(super) fn start_read(&mut self) -> Result<Option<Outside>> {
        let read = LIST
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        let Some((apps, counts)) = read else {
            return Ok(None);
        };
        let start = &mut self.start;
        start.reading = false;
        if !self.config.start_menu {
            return Ok(None);
        }
        if apps.is_empty() {
            log::line("menú de inicio: Windows no da ninguna aplicación");
        } else {
            start.read = Some(Instant::now());
            let is_new = start.book.is_new();
            let noted = start.book.note(&apps, &counts, book::now());
            let mut catalog = Catalog::of(apps);
            catalog.arrange(&start.book);
            if is_new {
                let is_open = |app: &catalog::App| {
                    let mut windows = self.windows.iter();
                    windows.any(|window| app.is(&window.app_id))
                };
                let (pins, recent) = (self.roster.pinned_apps(), self.roster.recent());
                let favourites = catalog.favourites(&pins, recent, is_open);
                start.book.favour(&favourites, book::now());
            }
            if noted {
                start.book.save();
            }
            if !catalog.is_same(&start.catalog) {
                start.catalog = catalog;
                self.renew_start_panel()?;
            }
        }
        self.count_started_apps();
        if std::mem::take(&mut self.start.wanted) {
            if self.start.catalog.is_empty() {
                return Ok(Some(Outside::OpenStart));
            }
            return self.show_start_panel();
        }
        if self.start.open.is_none() {
            self.preload_start_panel();
        }
        Ok(None)
    }

    /// The first page's icons, so that they are there when it opens.
    fn preload_start_panel(&mut self) {
        let Some(Beside { monitor, dock }) = self.beside_dock() else {
            return;
        };
        let at = self.config.start_menu_place;
        let (_, size) = place(at, monitor.screen, monitor.work_top, dock, monitor.scale);
        let sheet = self.start_sheet(Page::Home, &Results::default(), size.0);
        self.start.pictures.ask(sheet.wanted(monitor.scale));
    }

    /// Draws the page again where it is: its apps or their icons changed.
    pub(super) fn renew_start_panel(&mut self) -> Result<()> {
        let Some(open) = &self.start.open else {
            return Ok(());
        };
        if open.look != appearance::current() {
            self.close_start_panel();
            return Ok(());
        }
        if open.page.is_found() {
            return self.renew_results();
        }
        let sheet = self.start_sheet(open.page, &open.results, open.size.0);
        if let Some(open) = &mut self.start.open {
            open.pressed = None;
            open.view.renew(&self.gfx, sheet)?;
        }
        self.fill_start_panel()
    }

    fn turn_start_page(&mut self, page: Page) -> Result<()> {
        let Some(open) = &self.start.open else {
            return Ok(());
        };
        let sheet = self.start_sheet(page, &open.results, open.size.0);
        let gfx = &self.gfx;
        if let Some(open) = &mut self.start.open {
            // Each letter changes what was found: that has to be calm.
            let slowly = !page.is_found() || open.page.is_found() && open.page != page;
            open.page = page;
            open.pressed = None;
            open.view.turn(gfx, sheet, slowly)?;
            open.view.choose_tab(page)?;
            if page.is_found() {
                open.steered = false;
                open.light_result(None)?;
            }
        }
        self.fill_start_panel()
    }

    /// The text has changed, or only the cursor in it.
    fn start_typed(&mut self, before: &str) -> Result<()> {
        let Some(open) = &mut self.start.open else {
            return Ok(());
        };
        open.write(&self.gfx)?;
        let now = open.field.text().trim();
        if now == before.trim() {
            return Ok(());
        }
        if now.is_empty() {
            (open.answer, open.results) = (None, Results::default());
            return self.turn_start_page(Page::Home);
        }
        self.look_for_typed()
    }

    pub(super) fn start_is_open(&self) -> bool {
        self.start.open.is_some()
    }

    pub(super) fn is_start_panel(&self, hwnd: isize) -> bool {
        let is = |open: &Open| open.window.hwnd() == HWND(hwnd as *mut _);
        let State { open, leaving, .. } = &self.start;
        open.as_ref().is_some_and(is) || leaving.as_ref().is_some_and(|one| is(&one.open))
    }

    pub(super) fn close_start_panel(&mut self) {
        self.start.wanted = false;
        self.shut_start_panel(false);
    }

    /// `coming`: an app is on its way to the front.
    fn shut_start_panel(&mut self, coming: bool) {
        let Some(open) = self.start.open.take() else {
            return;
        };
        let gone = Instant::now() + Duration::from_millis(CLOSE_MS);
        let hand = coming
            .then(|| {
                let at = POINT {
                    x: open.corner.0,
                    y: open.corner.1,
                };
                let hand = MenuOwner::new(at).ok()?;
                hand.take();
                Some(hand)
            })
            .flatten();
        let until = if coming {
            gone + COMING
        } else {
            open.window.leave();
            gone
        };
        match open.view.close() {
            Ok(()) => {
                self.start.leaving = Some(Leaving {
                    open,
                    hand,
                    gone,
                    until,
                });
            }
            Err(error) => crate::recovery::graphics_error(&error),
        }
        set_timer(TIMER, CLOSE_MS as u32 + 1);
        if self.config.hides_automatically() && !self.hovering {
            // SAFETY: Timer on our own window.
            unsafe { SetTimer(Some(self.input), HIDE_TIMER, HIDE_DELAY_MS, None) };
        }
    }

    pub(super) fn start_timer(&mut self) {
        stop_timer(TIMER);
        let now = Instant::now();
        match &self.start.leaving {
            Some(one) if one.until <= now => {
                // Nothing came: whoever had the keyboard gets it back.
                if one.hand.as_ref().is_some_and(MenuOwner::is_in_front) {
                    one.open.window.take();
                }
                self.start.leaving = None;
            }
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

    /// At once, with nothing to see: the display it is on may be gone.
    pub(super) fn drop_start_panel(&mut self) {
        let start = &mut self.start;
        (start.open, start.leaving, start.wanted) = (None, None, false);
        stop_timer(TIMER);
    }

    /// Counts the apps that have opened their first window.
    pub(super) fn count_started_apps(&mut self) {
        let start = &mut self.start;
        if !self.config.start_menu || start.catalog.is_empty() {
            return;
        }
        let mut ids: Vec<&str> = self.windows.iter().map(|one| one.app_id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        let running: HashSet<String> = ids
            .into_iter()
            .filter_map(|id| start.catalog.get(start.catalog.of_dock(id)?))
            .map(|app| app.about.id.clone())
            .collect();
        // What was open before the dock says nothing.
        let Some(before) = start.running.replace(running) else {
            return;
        };
        let now = book::now();
        let mut counted = false;
        for id in start.running.iter().flatten() {
            if !before.contains(id) {
                counted |= start.book.opened(id, now);
            }
        }
        if counted {
            start.book.save();
        }
    }

    fn start_event(&mut self, event: Event) -> Result<Option<Outside>> {
        let menu_open = self.menu_open;
        let Some(open) = &mut self.start.open else {
            return Ok(None);
        };
        match event {
            // Its own menu has the keyboard for now.
            Event::Away if menu_open || open.window.is_in_front() => {}
            Event::Away => {
                self.start.closed = Some(Instant::now());
                self.close_start_panel();
            }
            Event::Leave => {
                open.pointer = None;
                if !menu_open {
                    open.hover()?;
                }
            }
            Event::Move(x, y, down) => {
                let at = open.on_panel(x, y);
                // Said again when something moved under it: it did not.
                if open.pointer.replace(at) == Some(at) {
                    return Ok(None);
                }
                if open.selecting && down {
                    if let Some(to) = open.view.text_at(at.0) {
                        open.field.put(to, true);
                        open.write(&self.gfx)?;
                    }
                    return Ok(None);
                }
                open.hover()?;
                let on = open.part(at) == open.pressed;
                let pressed = match open.pressed {
                    Some(Part::Spot(spot)) if down && on => Some(spot),
                    _ => None,
                };
                open.view.press(pressed)?;
            }
            Event::Press(x, y) | Event::DoublePress(x, y) => {
                let at = open.on_panel(x, y);
                if !open.is_inside(at) {
                    self.close_start_panel();
                    return Ok(None);
                }
                open.pressed = open.part(at);
                match open.pressed {
                    Some(Part::Spot(spot)) => open.view.press(Some(spot))?,
                    // A tab turns the page as soon as it is touched.
                    Some(Part::Tab(tab)) => return self.choose_start_tab(tab).map(|()| None),
                    Some(Part::Field) => {
                        if matches!(event, Event::DoublePress(..)) {
                            open.field.select_all();
                        } else if let Some(to) = open.view.text_at(at.0) {
                            open.field.put(to, shift_down());
                            open.selecting = true;
                        }
                        open.write(&self.gfx)?;
                    }
                    Some(Part::Power) | None => {}
                }
            }
            Event::Release(x, y) => {
                open.selecting = false;
                open.view.press(None)?;
                let at = open.on_panel(x, y);
                let pressed = open.pressed.take();
                if pressed.is_some() && pressed == open.part(at) {
                    match pressed {
                        Some(Part::Spot(spot)) => return self.choose_on_start(spot, shift_down()),
                        Some(Part::Power) => return Ok(self.start_power_menu()),
                        _ => {}
                    }
                }
            }
            Event::Wheel(notches) => {
                open.view.scroll(&self.gfx, -notches * NOTCH)?;
                if open.pointer.is_some() {
                    open.hover()?;
                }
                self.fill_start_panel()?;
            }
            Event::Text(text) => {
                let before = open.field.text().to_owned();
                open.field.insert(&text);
                self.start_typed(&before)?;
            }
            Event::Key(key) => return self.start_panel_key(key),
            Event::Context(x, y) => {
                let at = open.on_panel(x, y);
                open.pointer = Some(at);
                open.hover()?;
                if let Some(Part::Spot(spot)) = open.part(at) {
                    return Ok(self.start_spot_menu(spot, Some(at)));
                }
            }
        }
        Ok(None)
    }

    /// Lights a tab and shows its page. Another group's is no search.
    fn choose_start_tab(&mut self, tab: usize) -> Result<()> {
        let Some(open) = &mut self.start.open else {
            return Ok(());
        };
        let page = open.page.beside(tab);
        if open.page == page {
            return Ok(());
        }
        if !page.is_found() {
            open.field.clear();
            open.write(&self.gfx)?;
        }
        self.turn_start_page(page)
    }

    /// Does what a click on a place on the page does.
    fn choose_on_start(&mut self, spot: usize, another: bool) -> Result<Option<Outside>> {
        let what = (self.start.open.as_ref())
            .and_then(|open| open.view.spots().get(spot))
            .map(|spot| spot.what.clone());
        match what {
            Some(What::Few(shelf, _) | What::Name(shelf)) => {
                self.turn_start_page(Page::Shelf(shelf))?;
                Ok(None)
            }
            Some(What::Row(row)) => self.choose_result(row),
            Some(what) => match what.app() {
                Some(app) => self.launch_from_start(app, another),
                None => Ok(None),
            },
            None => Ok(None),
        }
    }

    /// Brings an app to the front, or opens it; `another`: a window more.
    fn launch_from_start(&mut self, index: usize, another: bool) -> Result<Option<Outside>> {
        let Some(app) = self.start.catalog.get(index).cloned() else {
            return Ok(None);
        };
        let windows: Vec<isize> = self
            .windows
            .iter()
            .filter(|window| app.is(&window.app_id))
            .map(|window| window.hwnd)
            .collect();
        let windows = match &self.stage {
            Some(stage) => self.displays.shown(windows, stage.key.screen),
            None => windows,
        };
        self.shut_start_panel(true);
        if self.start.book.opened(&app.about.id, book::now()) {
            self.start.book.save();
        }
        if !another && !windows.is_empty() {
            return Ok(self.activating(windows));
        }
        // Its icon in the dock hops, if it has one.
        let shown = self.entries.iter().filter_map(|entry| entry.id.as_ref());
        if let Some(id) = shown.into_iter().find(|id| app.is(id)).cloned() {
            self.start_bounce(id, None);
            self.render()?;
        }
        // If it is gone, whoever opens it says so; the list hears of it.
        self.start.read = None;
        Ok(Some(Outside::Open(app.about.id)))
    }

    fn start_power_menu(&mut self) -> Option<Outside> {
        let open = self.start.open.as_mut()?;
        let t = strings::text();
        let button = power(open.size.0);
        let anchor = POINT {
            x: open.corner.0 + open.px(button.x + FIELD / 2.0),
            y: open.corner.1 + open.px(button.y + FIELD + 6.0),
        };
        Some(Outside::Menu(MenuRequest {
            gfx: self.gfx.clone(),
            target: MenuTarget::StartPower,
            items: vec![
                MenuItem::signed(SLEEP, t.start_sleep, Sign::Moon),
                MenuItem::signed(RESTART, t.start_restart, Sign::Undo),
                MenuItem::signed(SHUT_DOWN, t.start_shut_down, Sign::Power),
            ],
            anchor,
            style: MenuStyle::Mac,
            placement: Placement::Below,
            look: open.look,
        }))
    }

    pub(super) fn start_power_command(&mut self, command: u32) {
        self.close_start_panel();
        let done = match command {
            SLEEP => power_off::sleep(),
            RESTART => power_off::restart(),
            SHUT_DOWN => power_off::shut_down(),
            _ => return,
        };
        if let Err(error) = done {
            log::line(&format!("apagar desde el menú de inicio: {error}"));
            crate::shell_work::notify_not_started();
        }
    }

    /// A menu has closed: if that was by a click somewhere else, the panel
    /// has not heard of it.
    pub(super) fn start_after_menu(&mut self) {
        let in_front = |open: &Open| open.window.is_in_front();
        if self.start.open.as_ref().is_some_and(|open| !in_front(open)) {
            self.close_start_panel();
        }
    }

    fn start_panel_key(&mut self, key: Key) -> Result<Option<Outside>> {
        let Some(open) = &mut self.start.open else {
            return Ok(None);
        };
        let owner = open.window.hwnd().0 as isize;
        let code = VIRTUAL_KEY(key.code);
        let before = open.field.text().to_owned();
        let by_word = |plain, word| if key.ctrl { word } else { plain };
        // In the text, or on the page while nothing is typed.
        let writes = !open.field.is_empty();
        match code {
            VK_ESCAPE if writes => open.field.clear(),
            VK_ESCAPE => {
                self.close_start_panel();
                return Ok(None);
            }
            VK_RETURN => {
                let lit = open.view.lit();
                return lit.map_or(Ok(None), |at| self.choose_on_start(at, key.shift));
            }
            VK_TAB if !key.ctrl => {
                let count = open.page.tabs();
                let by = if key.shift { count - 1 } else { 1 };
                let tab = (open.page.tab() + by) % count;
                return self.choose_start_tab(tab).map(|()| None);
            }
            VK_UP | VK_DOWN => {
                let toward = if code == VK_UP {
                    Toward::Up
                } else {
                    Toward::Down
                };
                return self.step_on_start(toward).map(|()| None);
            }
            VK_LEFT | VK_RIGHT if !writes || open.goes_along(code == VK_LEFT, key) => {
                let toward = if code == VK_LEFT {
                    Toward::Left
                } else {
                    Toward::Right
                };
                return self.step_on_start(toward).map(|()| None);
            }
            VK_APPS => {
                let lit = open.view.lit();
                return Ok(lit.and_then(|spot| self.start_spot_menu(spot, None)));
            }
            VK_PRIOR | VK_NEXT => {
                let far = (open.size.1 - layout::PAGE) * 0.8;
                let by = if code == VK_PRIOR { -far } else { far };
                open.view.scroll(&self.gfx, by)?;
                return self.fill_start_panel().map(|()| None);
            }
            // Back from a page, as from a folder.
            VK_BACK if !writes => {
                if open.page != Page::Home {
                    self.turn_start_page(Page::Home)?;
                }
                return Ok(None);
            }
            VK_LEFT => open
                .field
                .go(by_word(Move::Left, Move::WordLeft), key.shift),
            VK_RIGHT => open
                .field
                .go(by_word(Move::Right, Move::WordRight), key.shift),
            VK_HOME => open.field.go(Move::Start, key.shift),
            VK_END => open.field.go(Move::End, key.shift),
            VK_BACK => {
                open.field.erase(by_word(Move::Left, Move::WordLeft));
            }
            VK_DELETE => {
                open.field.erase(by_word(Move::Right, Move::WordRight));
            }
            VK_A if key.ctrl => open.field.select_all(),
            VK_C | VK_X if key.ctrl && !open.field.selected().is_empty() => {
                if clipboard::set_text(owner, open.field.selected()) && code == VK_X {
                    open.field.insert("");
                }
            }
            VK_V if key.ctrl => {
                if let Some(text) = clipboard::text(owner) {
                    open.field.insert(&text);
                }
            }
            _ => return Ok(None),
        }
        self.start_typed(&before)?;
        Ok(None)
    }

    /// Lights the next place on the page, and brings it into view.
    fn step_on_start(&mut self, toward: Toward) -> Result<()> {
        let Some(open) = &mut self.start.open else {
            return Ok(());
        };
        let lit = open.view.lit();
        let Some(next) = step(open.view.spots(), lit, toward) else {
            return Ok(());
        };
        open.steered = true;
        open.view.light(Some(next))?;
        open.view.reveal(&self.gfx, next)?;
        self.fill_start_panel()
    }
}

#[cfg(test)]
#[path = "start_panel_tests.rs"]
mod tests;
