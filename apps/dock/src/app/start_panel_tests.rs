use super::*;

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

const SCREEN: RECT = RECT {
    left: 0,
    top: 0,
    right: 2560,
    bottom: 1440,
};

const DOCK: StartMenuPlace = StartMenuPlace::Dock;
const CENTER: StartMenuPlace = StartMenuPlace::Center;

#[test]
fn it_should_open_in_the_middle_of_the_display_when_wanted_there() {
    let (wide, high) = (layout::WIDTH as i32, layout::HEIGHT as i32);
    let middle = ((2560 - wide) / 2, (1440 - high) / 2);
    // Wherever the dock is, and without one on screen.
    let docks = [
        Some((DockEdge::Bottom, rect(300, 1350, 1300, 1432))),
        Some((DockEdge::Left, rect(8, 300, 90, 1100))),
        Some((DockEdge::Right, rect(2470, 300, 2552, 1100))),
        None,
    ];
    for dock in docks {
        let (corner, size) = place(CENTER, SCREEN, 32, dock, 1.0);
        assert_eq!((corner, size), (middle, (layout::WIDTH, layout::HEIGHT)));
        let edge = dock.map(|(edge, _)| edge);
        assert_eq!(opens_from(CENTER, edge, (700, 608)), (350.0, 304.0));
    }
    // On another display, and one that is scaled.
    let upright = rect(2560, -302, 3640, 1618);
    let dock = Some((DockEdge::Bottom, rect(2700, 1530, 3500, 1610)));
    let (corner, size) = place(CENTER, upright, -270, dock, 1.5);
    let (wide, high) = ((size.0 * 1.5) as i32, (size.1 * 1.5) as i32);
    assert!(wide < 1080 && high < 1920);
    assert_eq!(corner, (2560 + (1080 - wide) / 2, -302 + (1920 - high) / 2));
}

#[test]
fn the_middle_of_a_small_display_should_be_clear_of_the_dock_and_the_bar() {
    let screen = rect(0, 0, 1280, 720);
    let dock = rect(40, 640, 1240, 712);
    for scale in [1.0, 1.25] {
        let px = |v: f32| (v * scale).round() as i32;
        let dock = Some((DockEdge::Bottom, dock));
        let (corner, size) = place(CENTER, screen, 32, dock, scale);
        assert!(corner.1 >= 32 + px(MARGIN), "{corner:?}");
        assert!(corner.1 + px(size.1) <= 640 - px(ABOVE), "{corner:?}");
        assert!((corner.0 * 2 + px(size.0) - 1280).abs() <= 1, "{corner:?}");
    }
}

#[test]
fn it_should_open_in_the_middle_right_above_the_dock() {
    let dock = rect(780, 1350, 1780, 1432);
    let (corner, size) = place(DOCK, SCREEN, 32, Some((DockEdge::Bottom, dock)), 1.0);
    assert_eq!(size, (layout::WIDTH, layout::HEIGHT));
    assert_eq!(corner, (930, 1350 - 12 - layout::HEIGHT as i32));
    // In pixels on a display that is scaled.
    let (corner, size) = place(DOCK, SCREEN, 48, Some((DockEdge::Bottom, dock)), 1.5);
    assert_eq!(size, (layout::WIDTH, layout::HEIGHT));
    assert_eq!(corner, (755, 1350 - 18 - (layout::HEIGHT * 1.5) as i32));
}

#[test]
fn it_should_be_beside_a_dock_on_a_side() {
    let left = rect(8, 300, 90, 1100);
    let (corner, _) = place(DOCK, SCREEN, 32, Some((DockEdge::Left, left)), 1.0);
    assert_eq!(corner, (102, 700 - layout::HEIGHT as i32 / 2));
    let right = rect(2470, 300, 2552, 1100);
    let (corner, size) = place(DOCK, SCREEN, 32, Some((DockEdge::Right, right)), 1.0);
    assert_eq!(corner.0, 2470 - 12 - size.0 as i32);
}

#[test]
fn it_should_open_straight_away_from_the_dock() {
    let from = |edge| opens_from(DOCK, edge, (700, 608));
    assert_eq!(from(Some(DockEdge::Bottom)), (350.0, 608.0));
    assert_eq!(from(None), (350.0, 608.0));
    assert_eq!(from(Some(DockEdge::Left)), (0.0, 304.0));
    assert_eq!(from(Some(DockEdge::Right)), (700.0, 304.0));
}

#[test]
fn it_should_fit_under_the_menu_bar_of_a_small_display() {
    let screen = rect(-1280, 0, 0, 720);
    let dock = rect(-1240, 640, -40, 712);
    let (corner, size) = place(DOCK, screen, 32, Some((DockEdge::Bottom, dock)), 1.25);
    let top = 32 + (MARGIN * 1.25).round() as i32;
    assert!(
        corner.1 >= top && corner.1 - top <= 1,
        "{corner:?} {size:?}"
    );
    assert!(size.1 < layout::HEIGHT && size.0 <= layout::WIDTH);
    let (corner, size) = place(DOCK, screen, 32, None, 1.0);
    assert!(corner.0 >= -1280 && corner.0 + size.0 as i32 <= 0);
}

#[test]
fn the_tabs_should_be_the_groups() {
    let tabs = tabs();
    assert_eq!(tabs[0], "All");
    assert_eq!(tabs[1], shelf_name(Shelf::Group(Group::ALL[0])));
    assert_eq!(tabs.iter().collect::<HashSet<_>>().len(), 7);
}

/* ------------------------------------------------------- The whole way */

fn made_up(names: &[&str]) -> Vec<Installed> {
    let app = |name: &&str| Installed {
        id: format!("c:\\made-up\\{}.exe", name.to_lowercase()),
        name: (*name).to_owned(),
        identity: String::new(),
        program: format!("c:\\made-up\\{}.exe", name.to_lowercase()),
        started: None,
        added: 1000,
        aside: false,
    };
    names.iter().map(app).collect()
}

fn key(code: VIRTUAL_KEY) -> Event {
    Event::Key(Key {
        code: code.0,
        shift: false,
        ctrl: false,
    })
}

/// What is lit, as the row it is or the app it stands for.
fn lit_name(app: &App) -> Option<String> {
    let open = app.start.open.as_ref()?;
    match &open.view.spots().get(open.view.lit()?)?.what {
        What::Row(row) => Some(open.results.rows.get(*row)?.name.clone()),
        what => Some(app.start.catalog.get(what.app()?)?.about.name.clone()),
    }
}

fn answer(typed: &str, names: &[&str], whole: bool) -> Answer {
    let file = |name: &&str| muelle_shell::file_search::Found {
        path: format!(r"C:\made-up\{name}"),
        name: (*name).to_owned(),
        changed: 1_700_000_000,
        inside: None,
        opener: None,
    };
    Answer {
        typed: typed.into(),
        files: names.iter().map(file).collect(),
        folders: Vec::new(),
        whole,
    }
}

fn files_should_take_their_places(app: &mut App) -> Result<()> {
    app.toggle_start()?;
    app.start_event(Event::Text("bo".into()))?;
    assert_eq!(lit_name(app).as_deref(), Some("Boat"));
    // An answer to an older question is not shown.
    app.take_files(answer("b", &["b.txt"], true))?;
    let rows = |app: &App| {
        let open = app.start.open.as_ref();
        open.map_or(0, |open| open.results.rows.len())
    };
    let before = rows(app);
    app.take_files(answer("bo", &["book.txt", "bones.txt"], false))?;
    assert_eq!(rows(app), before + 2);
    assert_eq!(
        lit_name(app).as_deref(),
        Some("Boat"),
        "the first stays lit"
    );
    // What was gone to stays lit when more comes before it.
    app.start_event(key(VK_DOWN))?;
    assert_eq!(lit_name(app).as_deref(), Some("book.txt"));
    let more = ["bolt.txt", "bond.txt", "book.txt", "bones.txt"];
    app.take_files(answer("bo", &more, true))?;
    assert_eq!(lit_name(app).as_deref(), Some("book.txt"));
    // Tab goes through the kinds, and what was typed stays.
    for kind in [Kind::Apps, Kind::Files] {
        app.start_event(key(VK_TAB))?;
        let open = app.start.open.as_ref().context("not open")?;
        assert_eq!((open.page, open.field.text()), (Page::Found(kind), "bo"));
    }
    assert_eq!(lit_name(app).as_deref(), Some("bolt.txt"));
    // Another letter goes on among the files; those that fit are still there.
    app.start.open.as_mut().context("not open")?.files = None;
    app.start_event(Event::Text("o".into()))?;
    let open = app.start.open.as_ref().context("not open")?;
    assert_eq!(open.page, Page::Found(Kind::Files));
    // Without an index nothing is waited for.
    assert!(open.answer.is_none());
    app.start_event(key(VK_ESCAPE))?;
    app.start_event(Event::Text("bo".into()))?;
    app.take_files(answer("bo", &["book.txt"], true))?;
    app.start_event(key(VK_DOWN))?;
    let outside = app.start_event(key(VK_RETURN))?;
    assert!(matches!(outside, Some(Outside::Open(path)) if path == r"C:\made-up\book.txt"));
    assert!(!app.start_is_open());
    // A setting opens too; nothing restarts by its first letters.
    app.toggle_start()?;
    app.start_event(Event::Text("reb".into()))?;
    assert_eq!(lit_name(app), None);
    assert!(app.start_event(key(VK_RETURN))?.is_none() && app.start_is_open());
    app.start_event(key(VK_ESCAPE))?;
    app.start_event(Event::Text("bluetooth".into()))?;
    let outside = app.start_event(key(VK_RETURN))?;
    assert!(matches!(outside, Some(Outside::Open(page)) if page == "ms-settings:bluetooth"));
    // A sum is there at once. It is not copied: the clipboard is the owner's.
    app.toggle_start()?;
    app.start_event(Event::Text("6*7".into()))?;
    assert_eq!(lit_name(app).as_deref(), Some("6*7 = 42"));
    app.close_start_panel();
    Ok(())
}

fn menus_should_change_what_is_shown(app: &mut App) -> Result<()> {
    use crate::menu::MenuItem;
    app.toggle_start()?;
    app.start_event(Event::Text("cab".into()))?;
    // Asked for with the keyboard, for what is lit.
    let menu = app.start_event(key(VK_APPS))?.context("no menu")?;
    let Outside::Menu(menu) = menu else {
        anyhow::bail!("something else than a menu");
    };
    assert!(matches!(&menu.target, MenuTarget::StartApp(id) if id == "c:\\made-up\\cabin.exe"));
    let submenu = |item: &MenuItem| match item {
        MenuItem::Submenu { items, .. } => Some(items.len()),
        _ => None,
    };
    assert_eq!(menu.items.iter().find_map(submenu), Some(6));
    let id = "c:\\made-up\\cabin.exe";
    let group = |app: &App| {
        let index = app.start.catalog.with_id(id)?;
        app.start
            .catalog
            .get(index)
            .map(|app| (app.group, app.hidden))
    };
    // The third group, and then away.
    app.start_app_command(id, 70 + 2)?;
    assert_eq!(group(app), Some((Group::ALL[2], false)));
    app.start_app_command(id, 60)?;
    assert_eq!(group(app), Some((Group::ALL[2], true)));
    assert_ne!(lit_name(app).as_deref(), Some("Cabin"), "it is still found");
    app.start_event(Event::Text("in".into()))?;
    assert_eq!(lit_name(app).as_deref(), Some("Cabin"), "by its whole name");
    app.start_app_command(id, 60)?;
    assert_eq!(group(app), Some((Group::ALL[2], false)));
    let outside = app.start_app_command(id, crate::app::CMD_CHANGE_ICON)?;
    assert!(matches!(outside, Some(Outside::ChangeIcon(ids)) if ids == [id]));
    assert!(app.start_is_open(), "it stays for the new icon");
    let outside = app.start_file_command(r"C:\made-up\a.txt".into(), crate::app::CMD_REVEAL);
    assert!(matches!(outside, Some(Outside::Reveal(_))) && !app.start_is_open());
    Ok(())
}

/// A dock that hides, and the menu: above it, and in the middle of the display.
fn the_dock_should_come_out_only_for_a_menu_beside_it(app: &mut App) -> Result<()> {
    use muelle_core::spring::Spring;
    let (auto_hide, slide) = (app.config.auto_hide, app.slide);
    app.config.auto_hide = true;
    for (at, out) in [(DOCK, 0.0), (CENTER, 1.0)] {
        app.config.start_menu_place = at;
        app.slide = Spring::at(1.0, 24.0);
        app.start_key()?;
        assert!(app.start_is_open());
        assert_eq!(app.slide.target, out, "{at:?}: the key");
        // One that is out, as for a click on its Start icon, goes as always.
        app.slide = Spring::at(0.0, 24.0);
        app.hide_if_unused()?;
        assert_eq!(app.slide.target, out, "{at:?}: the pointer has left it");
        // A full-screen app under it is still there.
        let open = app.start.open.as_ref().context("not open")?;
        let front = open.window.hwnd().0 as isize;
        assert_eq!(app.start_is_over_app(front), at == CENTER);
        assert!(!app.start_is_over_app(front + 1));
        app.close_start_panel();
        app.hide_if_unused()?;
        assert_eq!(app.slide.target, 1.0, "{at:?}: closed");
    }
    (app.config.auto_hide, app.slide) = (auto_hide, slide);
    app.config.start_menu_place = DOCK;
    Ok(())
}

/// Opened, typed in, clicked, closed: with made-up apps, on a desktop that is
/// not shown. Nothing is started: only what would be is looked at.
#[test]
#[ignore = "opens the menu on a desktop that is not shown"]
fn native_start_menu_should_work_from_the_key_to_the_app() -> Result<()> {
    use crate::{
        app::{app_tray::tests::run_unseen, visibility::tests::Fixture},
        gfx::{lock_clock::private_gfx, trial::pump},
    };
    if std::env::var_os("MUELLE_START_UNSEEN").is_none() {
        // SAFETY: Nothing else in this program reads or writes it.
        unsafe { std::env::set_var("MUELLE_START_UNSEEN", "1") };
        return run_unseen(
            "app::start_panel::tests::native_start_menu_should_work_from_the_key_to_the_app",
        );
    }
    let (_queue, _gfx) = private_gfx()?;
    let mut fixture = Fixture::new()?;
    let app = &mut fixture.app;
    let names = [
        "Anchor", "Boat", "Cabin", "Dinghy", "Eddy", "Ferry", "Gull", "Harbour", "Island",
    ];
    app.start.catalog = Catalog::of(made_up(&names));
    app.start.read = Some(Instant::now());
    app.start.search_files = false;
    let page = |app: &App| app.start.open.as_ref().map(|open| open.page);
    let lit = |app: &App| {
        let open = app.start.open.as_ref()?;
        let app_of = |at: usize| open.view.spots()[at].what.app();
        let index = open.view.lit().and_then(app_of)?;
        Some(app.start.catalog.get(index)?.about.name.clone())
    };

    // The key opens it and closes it. No window has the keyboard on a desktop
    // that is not shown: `win_key` tests that.
    assert!(app.start_key()?.is_none());
    assert_eq!(page(app), Some(Page::Home));
    assert!(app.panel_is_open());
    app.start_key()?;
    assert!(!app.start_is_open());
    pump(Duration::from_millis(CLOSE_MS + 30));
    app.start_timer();
    assert!(app.start.leaving.is_none(), "it stays after closing");

    // It opens where the settings have it, each time.
    let corner = |app: &App| app.start.open.as_ref().map(|open| open.corner);
    app.toggle_start()?;
    let by_the_dock = corner(app).context("not open")?;
    app.close_start_panel();
    app.config.start_menu_place = CENTER;
    app.toggle_start()?;
    let Beside { monitor, dock } = app.beside_dock().context("no display")?;
    let wanted = place(
        CENTER,
        monitor.screen,
        monitor.work_top,
        dock,
        monitor.scale,
    );
    assert_eq!(corner(app), Some(wanted.0));
    assert_eq!(
        app.start.open.as_ref().map(|open| open.size),
        Some(wanted.1)
    );
    assert_ne!(corner(app), Some(by_the_dock));
    app.close_start_panel();
    app.config.start_menu_place = DOCK;
    app.toggle_start()?;
    assert_eq!(corner(app), Some(by_the_dock));
    app.close_start_panel();

    the_dock_should_come_out_only_for_a_menu_beside_it(app)?;

    // A press on the Start icon closes it, and its release opens nothing.
    app.toggle_start()?;
    app.note_start_press();
    app.close_panels();
    assert!(app.toggle_start()?.is_none() && !app.start_is_open());
    // The same if Windows says first that something else was clicked.
    app.toggle_start()?;
    app.start.closed = Some(Instant::now());
    app.close_start_panel();
    app.note_start_press();
    app.toggle_start()?;
    assert!(!app.start_is_open());

    // Typing finds, Escape forgets it, and again closes.
    app.toggle_start()?;
    app.start_event(Event::Text("an".into()))?;
    assert_eq!(page(app), Some(Page::Found(Kind::All)));
    assert_eq!(lit(app).as_deref(), Some("Anchor"));
    app.start_event(Event::Text("xq".into()))?;
    assert_eq!(lit(app), None, "nothing is called that");
    app.start_event(key(VK_BACK))?;
    app.start_event(key(VK_BACK))?;
    app.start_event(key(VK_RIGHT))?;
    assert_eq!(lit(app).as_deref(), Some("Island"));
    app.start_event(key(VK_LEFT))?;
    assert_eq!(lit(app).as_deref(), Some("Anchor"));
    app.start_event(key(VK_ESCAPE))?;
    assert_eq!(page(app), Some(Page::Home));
    app.start_event(key(VK_ESCAPE))?;
    assert!(!app.start_is_open());

    // Tab goes through the tabs, and around.
    app.toggle_start()?;
    app.start_event(key(VK_TAB))?;
    assert_eq!(page(app), Some(Page::Home.beside(1)));
    app.start_event(key(VK_BACK))?;
    assert_eq!(page(app), Some(Page::Home));

    // The small icons of a tile open its page.
    let open = app.start.open.as_ref().context("not open")?;
    let few = |spot: &layout::Spot| matches!(spot.what, What::Few(..));
    let few = open.view.spots().iter().position(few);
    let few = few.context("no tile with more")?;
    app.choose_on_start(few, false)?;
    assert!(matches!(page(app), Some(Page::Shelf(_))));

    // Enter opens the app, and an ordinary window has the keyboard until
    // that comes: Windows would leave the app always on top otherwise.
    app.start_event(Event::Text("gul".into()))?;
    let outside = app.start_event(key(VK_RETURN))?;
    assert!(matches!(outside, Some(Outside::Open(id)) if id == "c:\\made-up\\gull.exe"));
    assert!(!app.start_is_open());
    let has_hand = |app: &App| {
        let leaving = app.start.leaving.as_ref();
        leaving.is_some_and(|leaving| leaving.hand.is_some())
    };
    assert!(has_hand(app));
    assert!(app.start.book.worth("c:\\made-up\\gull.exe", book::now()) > 0.0);
    pump(Duration::from_millis(CLOSE_MS + 30));
    app.start_timer();
    assert!(has_hand(app), "it went too early");
    pump(COMING);
    app.start_timer();
    assert!(app.start.leaving.is_none());

    files_should_take_their_places(app)?;
    menus_should_change_what_is_shown(app)?;

    // Now it is the one used most, and first in its row.
    app.toggle_start()?;
    app.start_event(key(VK_DOWN))?;
    assert_eq!(lit(app).as_deref(), Some("Gull"));

    // Switched off, everything is Windows' again.
    app.config.start_menu = false;
    app.apply_start_setting();
    assert!(!app.start_is_open());
    assert!(matches!(app.start_key()?, Some(Outside::OpenStart)));
    Ok(())
}
