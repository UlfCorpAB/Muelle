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

#[test]
fn it_should_open_in_the_middle_right_above_the_dock() {
    let dock = rect(780, 1350, 1780, 1432);
    let (corner, size) = place(SCREEN, 32, Some((DockEdge::Bottom, dock)), 1.0);
    assert_eq!(size, (layout::WIDTH, layout::HEIGHT));
    assert_eq!(corner, (930, 1350 - 12 - layout::HEIGHT as i32));
    // In pixels on a display that is scaled.
    let (corner, size) = place(SCREEN, 48, Some((DockEdge::Bottom, dock)), 1.5);
    assert_eq!(size, (layout::WIDTH, layout::HEIGHT));
    assert_eq!(corner, (755, 1350 - 18 - (layout::HEIGHT * 1.5) as i32));
}

#[test]
fn it_should_be_beside_a_dock_on_a_side() {
    let left = rect(8, 300, 90, 1100);
    let (corner, _) = place(SCREEN, 32, Some((DockEdge::Left, left)), 1.0);
    assert_eq!(corner, (102, 700 - layout::HEIGHT as i32 / 2));
    let right = rect(2470, 300, 2552, 1100);
    let (corner, size) = place(SCREEN, 32, Some((DockEdge::Right, right)), 1.0);
    assert_eq!(corner.0, 2470 - 12 - size.0 as i32);
}

#[test]
fn it_should_fit_under_the_menu_bar_of_a_small_display() {
    let screen = rect(-1280, 0, 0, 720);
    let dock = rect(-1240, 640, -40, 712);
    let (corner, size) = place(screen, 32, Some((DockEdge::Bottom, dock)), 1.25);
    let top = 32 + (MARGIN * 1.25).round() as i32;
    assert!(
        corner.1 >= top && corner.1 - top <= 1,
        "{corner:?} {size:?}"
    );
    assert!(size.1 < layout::HEIGHT && size.0 <= layout::WIDTH);
    let (corner, size) = place(screen, 32, None, 1.0);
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
    assert_eq!(page(app), Some(Page::Found));
    assert_eq!(lit(app).as_deref(), Some("Anchor"));
    app.start_event(Event::Text("xq".into()))?;
    assert_eq!(lit(app), None, "nothing is called that");
    app.start_event(key(VK_BACK))?;
    app.start_event(key(VK_BACK))?;
    app.start_event(key(VK_DOWN))?;
    assert_eq!(lit(app).as_deref(), Some("Island"));
    app.start_event(key(VK_ESCAPE))?;
    assert_eq!(page(app), Some(Page::Home));
    app.start_event(key(VK_ESCAPE))?;
    assert!(!app.start_is_open());

    // Tab goes through the tabs, and around.
    app.toggle_start()?;
    app.start_event(key(VK_TAB))?;
    assert_eq!(page(app), Some(Page::of_tab(1)));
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
