//! The panel with made-up apps, in a real window past the edge of the
//! displays.
use super::*;
use crate::{
    appearance::Material,
    control_center::{
        view::{BELOW, SIDE},
        window::Window,
    },
    gfx::lock_clock::private_gfx,
    lock_clock::tests::{picture_of, pump},
    start_panel::{
        book::Book,
        layout::{self, Home, Page, Toward, Words, columns, step},
        results::{Files, Kind, Results, Thing},
    },
};
use anyhow::Context;
use muelle_core::apps::Group;
use muelle_shell::{
    app_list::Installed,
    file_search::{Answer, Found},
    icons::IconImage,
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

const WORDS: Words = Words {
    most_used: "Most used",
    all_apps: "All apps",
    recent: "Recently added",
    a_to_z: "A to Z",
    empty: "No apps here",
};
const TABS: [&str; 7] = [
    "All",
    "Music",
    "Creativity",
    "Games",
    "Internet",
    "Work",
    "Tools",
];

const KINDS: [&str; 5] = ["All", "Apps", "Files", "Folders", "Settings"];

fn shelf_name(shelf: Shelf) -> &'static str {
    match shelf {
        Shelf::Group(group) => {
            let at = Group::ALL.iter().position(|one| *one == group);
            TABS[1 + at.unwrap_or(0)]
        }
        Shelf::Recent => "Recently added",
        Shelf::All => "A to Z",
    }
}

struct Panel {
    view: View,
    catalog: Catalog,
    book: Book,
    pictures: Pictures,
    window: Window,
    size: (i32, i32),
    gfx: Gfx,
    /// Last: everything above needs it.
    _queue: windows::System::DispatcherQueueController,
    now: u64,
    /// Made-up files.
    files: Answer,
    results: Results,
}

/// So many made-up apps, a few of each group, some with long names.
fn made_up(count: usize) -> Vec<Installed> {
    const NAMES: [&str; 12] = [
        "Paper Synth",
        "Boat Racing Game",
        "Ferry Browser",
        "Harbour Paint",
        "Word Garden",
        "Lighthouse",
        "Tide Music",
        "A Very Long Name For One App",
        "Gull Mail",
        "Anchor",
        "Rope Tool",
        "Night Radio Music",
    ];
    let mut apps: Vec<Installed> = (0..count)
        .map(|at| Installed {
            id: format!("c:\\made-up\\{at}.exe"),
            name: format!("{} {}", NAMES[at % NAMES.len()], at / NAMES.len() + 1),
            identity: String::new(),
            program: format!("c:\\made-up\\{at}.exe"),
            started: None,
            added: 1_000 + at as u64,
            aside: false,
        })
        .collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps
}

/// A rounded square in a colour of its own.
fn icon(side: u32, seed: usize) -> IconImage {
    let shade = |part: usize| (60 + (seed * (37 + 23 * part)) % 180) as u8;
    let colour = [shade(0), shade(1), shade(2), 255];
    let radius = side as f32 * 0.22;
    let far = |v: u32| {
        let v = v as f32 + 0.5;
        (radius - v).max(v - (side as f32 - radius)).max(0.0)
    };
    let pixel = |at: u32| {
        let (x, y) = (far(at % side), far(at / side));
        if x.hypot(y) <= radius { colour } else { [0; 4] }
    };
    IconImage {
        width: side,
        height: side,
        bgra: (0..side * side).flat_map(pixel).collect(),
    }
}

impl Panel {
    fn new(apps: Vec<Installed>, scale: f32, light: bool, size: (f32, f32)) -> Result<Self> {
        let (queue, gfx) = private_gfx()?;
        let look = Look {
            material: Material::Frosted,
            light,
            glass: false,
            transparency: 50,
        };
        let px = |v: f32| (v * scale).round();
        let place = Place {
            corner: (px(SIDE), px(SIDE)),
            from: (px(60.0), px(size.1 + 40.0)),
        };
        let view = View::new(&gfx, look, scale, size, place, [&TABS, &KINDS])?;
        let whole = (
            px(size.0 + 2.0 * SIDE) as i32,
            px(size.1 + SIDE + BELOW) as i32,
        );
        let bounds = RECT {
            left: 20_000,
            top: 100,
            right: 20_000 + whole.0,
            bottom: 100 + whole.1,
        };
        let window = Window::new(&gfx, bounds, view.root(), |_| {})?;
        window.show_quietly();
        let mut book = Book::default();
        book.note(&apps, &[], 5_000);
        for (at, app) in apps.iter().enumerate().filter(|(at, _)| at % 5 == 0) {
            book.opened(&app.id, 5_000 + at as u64);
        }
        Ok(Self {
            view,
            catalog: Catalog::of(apps),
            book,
            pictures: Pictures::new(|| {}),
            window,
            size: whole,
            now: 6_000,
            files: files(),
            results: Results::default(),
            gfx,
            _queue: queue,
        })
    }

    fn spots(&self, page: Page) -> Vec<Spot> {
        let (width, now) = (self.view.size.0, self.now);
        let on = |shelf| self.catalog.on(shelf, &self.book, now);
        match page {
            Page::Home => {
                let used = self.catalog.most_used(&self.book, now, columns(width));
                let tiles = Shelf::TILES.map(|shelf| (shelf, on(shelf)));
                let home = Home {
                    used: &used,
                    tiles: &tiles,
                };
                layout::home(width, &home, &WORDS)
            }
            Page::Shelf(shelf) => layout::shelf(width, shelf, &on(shelf), &WORDS),
            Page::Found(kind) => {
                let parts = self.results.parts(kind, columns(width));
                layout::found(width, &parts, self.results.nothing())
            }
        }
    }

    fn turn(&mut self, page: Page, typed: &str) -> Result<()> {
        let apps = self.catalog.find(typed, &self.book, self.now);
        let files = Files {
            answer: Some(&self.files),
            now: NOW,
            home: r"C:\Users\Me",
        };
        self.results = Results::of(typed, apps, &files, false);
        let sheet = Sheet::of(self.spots(page), &self.catalog, |_| None, shelf_name);
        let sheet = sheet.with(self.results.rows.iter().map(line).collect());
        self.view.turn(&self.gfx, sheet, false)?;
        self.view.choose_tab(page)?;
        let mut field = Field::new(80);
        field.set(typed);
        self.view.write(&self.gfx, &field, "Search")?;
        self.fill()
    }

    /// Made-up icons at once.
    fn fill(&mut self) -> Result<()> {
        let missing = self.view.fill(&self.gfx, &self.pictures)?;
        for wanted in missing {
            let seed = wanted.id.bytes().map(usize::from).sum::<usize>();
            let image = (seed % 11 != 0).then(|| icon(wanted.side, seed));
            self.pictures.put(wanted, image);
        }
        let left = self.view.fill(&self.gfx, &self.pictures)?;
        assert!(left.is_empty());
        Ok(())
    }

    /// What it looks like once still; kept in the folder, if there is one.
    fn picture(&self, name: &str) -> Result<Vec<u8>> {
        pump(Duration::from_millis(420));
        let (width, height) = self.size;
        let pixels = picture_of(self.window.hwnd(), width, height)?;
        if let Some(folder) = std::env::var_os("MUELLE_START_FRAMES").map(PathBuf::from) {
            let file = std::fs::File::create(folder.join(format!("{name}.png")))?;
            let mut encoder = png::Encoder::new(file, width as u32, height as u32);
            encoder.set_color(png::ColorType::Rgb);
            let rgb: Vec<u8> = pixels.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
            encoder.write_header()?.write_image_data(&rgb)?;
        }
        Ok(pixels)
    }
}

const NOW: u64 = 1_767_182_400;

/// Files and folders that are nowhere.
fn files() -> Answer {
    const DAY: u64 = 86_400;
    let found = |path: &str, days: u64, inside: Option<&str>| Found {
        path: path.into(),
        name: path.rsplit('\\').next().unwrap_or_default().into(),
        changed: NOW - days * DAY,
        inside: inside.map(Into::into),
        opener: Some(format!("c:\\made-up\\{}.exe", path.len() % 7)),
    };
    let mut files = vec![
        found(r"C:\Users\Me\Music\Projects\Music for a film.flp", 0, None),
        found(r"C:\Users\Me\Documents\Music lessons.docx", 1, None),
        found(
            r"C:\Users\Me\Pictures\A very long name of a picture that was made for the music and does not fit in its row at all.png",
            9,
            None,
        ),
        found(
            r"D:\Notes\To do.txt",
            20,
            Some(
                "less of the drums, and more music in the second half of it, which is far too long to fit",
            ),
        ),
        found(r"D:\Notes\Sheet.pdf", 500, Some("")),
    ];
    files[4].opener = None;
    for at in 0..30 {
        let path = format!(r"C:\Users\Me\Music\Take {at}\Music {at}.mp3");
        files.push(found(&path, 30 + at, None));
    }
    Answer {
        typed: "music".into(),
        files,
        folders: vec![
            found(r"C:\Users\Me\Music", 0, None),
            found(r"D:\Backup\2025\Music", 0, None),
            found(r"D:\Music", 0, None),
        ],
        whole: true,
    }
}

fn line(row: &crate::start_panel::results::Row) -> Line {
    let badge = match &row.thing {
        Thing::Sum(_) => Badge::Sign(Sign::Equals),
        Thing::File(_, opener) => Badge::Paper(opener.clone().map(|id| Face {
            name: String::new(),
            id,
            chosen: None,
        })),
        Thing::Folder(_) => Badge::Sign(Sign::Folder),
        Thing::Setting(_) => Badge::Sign(Sign::Sliders),
        Thing::Power(power) => Badge::Sign(power.sign()),
    };
    Line {
        badge,
        name: row.name.clone(),
        about: row.about.clone(),
        when: row.when.clone(),
    }
}

/// How much of a picture is not the same as in another.
fn changed(one: &[u8], two: &[u8]) -> usize {
    let differs = |(one, two): &(&[u8], &[u8])| {
        one.iter()
            .zip(*two)
            .any(|(one, two)| one.abs_diff(*two) > 12)
    };
    one.chunks(4).zip(two.chunks(4)).filter(differs).count()
}

fn every_page(scale: f32, light: bool, name: &str) -> Result<()> {
    let mut panel = Panel::new(made_up(160), scale, light, (layout::WIDTH, layout::HEIGHT))?;
    let named = |page: &str| format!("{name}-{page}");
    panel.turn(Page::Home, "")?;
    let home = panel.picture(&named("home"))?;

    // Light on an app, on a tile's icon and on the power button.
    let at = |panel: &Panel, is: fn(&What) -> bool| {
        panel.view.spots().iter().position(|spot| is(&spot.what))
    };
    let app = at(&panel, |what| matches!(what, What::App(_)));
    panel.view.light(app)?;
    panel.view.light_power(true)?;
    let lit = panel.picture(&named("lit"))?;
    assert!(changed(&home, &lit) > 2_000, "nothing lights up");
    panel
        .view
        .light(at(&panel, |what| matches!(what, What::Few(..))))?;
    panel.view.light_power(false)?;
    panel.picture(&named("few"))?;

    panel.turn(Page::Shelf(Shelf::Group(Group::Music)), "")?;
    let music = panel.picture(&named("music"))?;
    assert!(changed(&home, &music) > 10_000);
    panel.turn(Page::Shelf(Shelf::All), "")?;
    let top = panel.picture(&named("a-to-z"))?;
    assert!(panel.view.scroll(&panel.gfx, 300.0)?);
    panel.fill()?;
    let down = panel.picture(&named("a-to-z-scrolled"))?;
    assert!(changed(&top, &down) > 10_000, "it does not scroll");
    assert!(panel.view.scroll(&panel.gfx, 100_000.0)?);
    panel.fill()?;
    panel.picture(&named("a-to-z-end"))?;
    assert!(!panel.view.scroll(&panel.gfx, 10.0)?, "past the end");

    // The first result is lit, as when typing.
    let first = |panel: &Panel| step(panel.view.spots(), None, Toward::Down);
    panel.turn(Page::Found(Kind::All), "music")?;
    panel.view.light(first(&panel))?;
    let all = panel.picture(&named("found"))?;
    let row = at(&panel, |what| matches!(what, What::Row(_)));
    panel.view.light(row)?;
    panel.view.press(row)?;
    panel.picture(&named("found-row"))?;
    panel.turn(Page::Found(Kind::Files), "music")?;
    panel.view.light(first(&panel))?;
    let files = panel.picture(&named("found-files"))?;
    assert!(changed(&all, &files) > 10_000);
    panel.files.files.clear();
    panel.files.folders.clear();
    panel.turn(Page::Found(Kind::All), "12*3")?;
    panel.view.light(first(&panel))?;
    panel.picture(&named("sum"))?;
    panel.turn(Page::Found(Kind::Settings), "sl")?;
    panel.picture(&named("settings"))?;
    panel.turn(Page::Found(Kind::All), "nothing like it")?;
    panel.picture(&named("nothing"))?;
    // Back to the groups: only their tabs are there.
    panel.turn(Page::Home, "")?;
    panel.view.light(None)?;
    let again = panel.picture(&named("home-again"))?;
    assert!(changed(&home, &again) < 60, "{}", changed(&home, &again));
    Ok(())
}

#[test]
#[ignore = "native: windows past the edge of the displays"]
fn native_start_panel_shows_every_page_dark() -> Result<()> {
    every_page(1.0, false, "dark")
}

#[test]
#[ignore = "native: windows past the edge of the displays"]
fn native_start_panel_shows_every_page_light() -> Result<()> {
    every_page(1.5, true, "light")
}

#[test]
#[ignore = "native: windows past the edge of the displays"]
fn native_start_panel_fits_a_small_display_and_an_empty_list() -> Result<()> {
    let mut panel = Panel::new(made_up(60), 1.0, false, (460.0, 480.0))?;
    panel.turn(Page::Home, "")?;
    panel.picture("small-home")?;
    // Down through the page by the keys: what is lit is always in view.
    let mut at = None;
    for _ in 0..12 {
        let Some(next) = step(panel.view.spots(), at, Toward::Down) else {
            break;
        };
        at = Some(next);
        panel.view.light(at)?;
        panel.view.reveal(&panel.gfx, next)?;
        let rect = panel.view.rect_of(next).context("no place")?;
        assert!(rect.y >= PAGE && rect.y + rect.height <= 480.0, "{rect:?}");
    }
    panel.fill()?;
    panel.picture("small-down")?;
    panel.turn(Page::Found(Kind::All), "music")?;
    panel.picture("small-found")?;
    drop(panel);
    let mut panel = Panel::new(Vec::new(), 1.0, false, (layout::WIDTH, layout::HEIGHT))?;
    panel.turn(Page::Home, "")?;
    panel.picture("empty-home")?;
    panel.turn(Page::Shelf(Shelf::Group(Group::Games)), "")?;
    panel.picture("empty-group")?;
    Ok(())
}

#[test]
#[ignore = "native: measures how long it takes"]
fn native_start_panel_is_quick() -> Result<()> {
    let mut panel = Panel::new(made_up(330), 1.0, false, (layout::WIDTH, layout::HEIGHT))?;
    panel.turn(Page::Home, "")?;
    let look = Look {
        material: Material::Frosted,
        light: false,
        glass: false,
        transparency: 50,
    };
    let place = Place {
        corner: (36.0, 36.0),
        from: (60.0, 640.0),
    };
    let size = (layout::WIDTH, layout::HEIGHT);
    let mut took = Vec::new();
    for _ in 0..5 {
        let before = Instant::now();
        panel.view = View::new(&panel.gfx, look, 1.0, size, place, [&TABS, &KINDS])?;
        let made = before.elapsed();
        panel.window.set_root(panel.view.root())?;
        panel.turn(Page::Home, "")?;
        took.push((made, before.elapsed()));
    }
    println!("opening: glass, then everything: {took:?}");
    let before = Instant::now();
    panel.turn(Page::Shelf(Shelf::All), "")?;
    println!("a page of 330: {:?}", before.elapsed());
    let before = Instant::now();
    panel.turn(Page::Found(Kind::All), "m")?;
    println!("a letter typed: {:?}", before.elapsed());
    let before = Instant::now();
    panel.turn(Page::Found(Kind::Files), "m")?;
    println!("all files: {:?}", before.elapsed());
    println!("icons: {} KB", panel.pictures.weight() / 1024);
    Ok(())
}

/// The owner's own apps, to be looked at on this PC only.
#[test]
#[ignore = "reads the apps of this PC; needs MUELLE_START_REAL=1 and a folder"]
fn native_start_panel_with_the_apps_of_this_pc() -> Result<()> {
    if std::env::var_os("MUELLE_START_REAL").is_none() {
        return Ok(());
    }
    let read = std::thread::spawn(|| {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: COM for this thread, which ends with it.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let counts = muelle_shell::app_counts::read();
        (muelle_shell::app_list::read(), counts)
    });
    let (apps, counts) = read.join().ok().context("the apps were not read")?;
    let mut panel = Panel::new(apps.clone(), 1.0, false, (layout::WIDTH, layout::HEIGHT))?;
    panel.book = Book::default();
    let now = crate::start_panel::book::now();
    panel.now = now;
    panel.book.note(&apps, &counts, now);
    let config = muelle_config::load(&muelle_config::default_path());
    let config = config.ok().flatten().unwrap_or_default();
    let groups = config.groups.iter().flat_map(|group| group.apps.clone());
    let pins: Vec<String> = config.pinned.iter().cloned().chain(groups).collect();
    let favourites = panel.catalog.favourites(&pins, &config.recent, |_| false);
    println!(
        "{} in the dock, {} of them known",
        pins.len(),
        favourites.len()
    );
    panel.book.favour(&favourites, now);
    let pages = [
        ("home", Page::Home),
        ("music", Page::Shelf(Shelf::Group(Group::Music))),
        ("recent", Page::Shelf(Shelf::Recent)),
    ];
    for (name, page) in pages {
        let spots = panel.spots(page);
        let config = muelle_config::load(&muelle_config::default_path());
        let icons = config.ok().flatten().unwrap_or_default().custom_icons;
        let chosen = |app: &crate::start_panel::catalog::App| {
            let file = icons.iter().filter(|(id, _)| app.is(id)).max();
            file.map(|(_, file)| muelle_shell::custom_icons::folder().join(file))
        };
        let sheet = Sheet::of(spots, &panel.catalog, chosen, shelf_name);
        panel.view.turn(&panel.gfx, sheet, false)?;
        panel.view.choose_tab(page)?;
        let before = Instant::now();
        while before.elapsed() < Duration::from_secs(40) {
            let missing = panel.view.fill(&panel.gfx, &panel.pictures)?;
            if missing.is_empty() {
                break;
            }
            panel.pictures.ask(missing);
            pump(Duration::from_millis(30));
            panel.pictures.collect();
        }
        println!("{name}: icons in {:?}", before.elapsed());
        panel.view.write(&panel.gfx, &Field::new(80), "Search")?;
        panel.picture(&format!("real-{name}"))?;
    }
    println!("icons: {} KB", panel.pictures.weight() / 1024);
    Ok(())
}
