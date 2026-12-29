//! The panel in a real window past the edge of the displays.
use super::*;
use crate::{
    appearance::{Look, Material},
    control_center::{
        controls::Timer,
        controls_layout::HEIGHT,
        face,
        tile::{Tab, Tile},
        window::Window,
    },
    gfx::lock_clock::private_gfx,
    lock_clock::tests::{picture_of, pump},
};
use anyhow::Context;
use muelle_desk::{Desk, News, Note};
use muelle_shell::{app_volumes::AppSound, audio_outputs::Output};
use serde_json::json;
use std::{path::PathBuf, time::Instant};
use windows::Win32::Foundation::RECT;

struct Panel {
    gfx: Gfx,
    view: View,
    window: Window,
    tile: Tile,
    controls: Controls,
    left: Option<String>,
    size: (i32, i32),
    folder: Option<PathBuf>,
    /// Last: everything above needs it.
    _queue: windows::System::DispatcherQueueController,
}

fn desk() -> Result<Desk> {
    let now = crate::control_center::tile::milliseconds();
    let hour = 3_600_000;
    Ok(serde_json::from_value(json!({
        "songs": [
            { "id": "a", "name": "Paper Boats", "files": ["Paper Boats 4.flp"], "columns": [{ "name": "In the way", "kind": "way", "cards": [
                { "id": "1", "title": "Bass drops out in the second verse, find out which clip it is and why it does that only when the reverb is on", "size": 45 },
                { "id": "2", "title": "Try the drums an octave down" },
            ] }] },
            { "id": "b", "name": "Night Ferry", "columns": [{ "name": "To do", "cards": [
                { "id": "3", "title": "Bounce stems" },
                { "id": "4", "title": "Louder clap", "done": true, "doneAt": now },
            ] }] },
        ],
        "others": (0..7).map(|at| json!({ "id": format!("o{at}"), "name": format!("Static Garden {at}") })).collect::<Vec<_>>(),
        "recent": (1..8).map(|at| json!({ "song": "b", "name": "Night Ferry", "start": now - at * 25 * hour, "end": now - at * 24 * hour })).collect::<Vec<_>>(),
    }))?)
}

impl Panel {
    fn new(scale: f32, light: bool) -> Result<Self> {
        let (queue, gfx) = private_gfx()?;
        let look = Look {
            material: Material::Frosted,
            light,
            glass: false,
            transparency: 100,
        };
        let view = View::new(&gfx, look, scale, 234.0, Counts::default(), 900.0)?;
        let px = |v: f32| (v * scale).round() as i32;
        let size = (px(WIDTH + 2.0 * SIDE), px(UNFOLDED + GAP + BELOW));
        let bounds = RECT {
            left: 20_000,
            top: 100,
            right: 20_000 + size.0,
            bottom: 100 + size.1,
        };
        let window = Window::new(&gfx, bounds, view.root(), |_| {})?;
        window.show_quietly();
        let mut tile = Tile::default();
        tile.open(Some("Paper Boats 4.flp".into()), None);
        let folder = std::env::var_os("MUELLE_PANEL_FRAMES").map(PathBuf::from);
        Ok(Self {
            gfx,
            view,
            window,
            tile,
            controls: Controls {
                dark: !light,
                lyrics: true,
                volume: Some((62, false)),
                brightness: Some(81),
                ..Controls::default()
            },
            left: None,
            size,
            folder,
            _queue: queue,
        })
    }

    fn show(&mut self) -> Result<()> {
        let t = crate::strings::ENGLISH;
        let now = chrono::Local::now();
        let face = face::face(&self.tile, self.left.as_deref(), true, now, t);
        let words = Words::of(t);
        let counts = self.tile.counts();
        self.view
            .show(&self.gfx, &face, &self.controls, &words, counts)
    }

    fn press(&mut self, hit: Hit) -> Result<()> {
        self.tile.press(hit, Instant::now(), &mut |_| Some(1));
        self.show()
    }

    fn take(&mut self, news: News) -> Result<()> {
        self.tile.take(news, Instant::now());
        self.show()
    }

    /// What it looks like now; kept in the folder, if there is one.
    fn picture(&self, name: &str) -> Result<Vec<u8>> {
        let (width, height) = self.size;
        let pixels = picture_of(self.window.hwnd(), width, height)?;
        if let Some(folder) = &self.folder {
            let file = std::fs::File::create(folder.join(format!("{name}.png")))?;
            let mut encoder = png::Encoder::new(file, width as u32, height as u32);
            encoder.set_color(png::ColorType::Rgb);
            let rgb: Vec<u8> = pixels.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
            encoder.write_header()?.write_image_data(&rgb)?;
        }
        Ok(pixels)
    }

    /// Where a part for `hit` is, in the middle.
    fn middle(&self, hit: Hit) -> Result<(f32, f32)> {
        let part = self.view.built.iter().find(|one| one.part.hit == Some(hit));
        let rect = part.with_context(|| format!("no {hit:?}"))?.part.rect;
        Ok((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0))
    }
}

/// The tallest of the pictures below.
const UNFOLDED: f32 = HEIGHT + 196.0;

fn wait(ms: u64) {
    pump(Duration::from_millis(ms));
}

fn every_state(scale: f32, light: bool, name: &str) -> Result<()> {
    let mut panel = Panel::new(scale, light)?;
    let see = |panel: &Panel, what: &str| panel.picture(&format!("{name}-{what}"));
    panel.show()?;
    panel.view.open()?;
    wait(90);
    let opening = see(&panel, "0-opening")?;
    panel.take(News::Desk(desk()?))?;
    wait(600);
    let card = see(&panel, "1-card")?;
    assert_ne!(opening, card);
    let hit = panel.middle(Hit::NotNow)?;
    assert_eq!(panel.view.hit(hit), Some(Hit::NotNow));
    panel.view.hover(Some(Hit::NotNow))?;
    wait(250);
    assert_ne!(card, see(&panel, "2-hovered")?, "a button should light up");
    panel.view.hover(None)?;

    panel.press(Hit::Timer)?;
    panel.left = Some("44:59".into());
    panel.show()?;
    wait(60);
    see(&panel, "3-timed")?;
    panel.press(Hit::Done)?;
    wait(60);
    see(&panel, "4-done")?;
    panel.tile.on_time(Instant::now() + Duration::from_secs(2));
    panel
        .tile
        .field_mut()
        .context("a field")?
        .insert("Louder clap in the bridge, and longer than the field is wide");
    panel.show()?;
    wait(500);
    see(&panel, "5-next-and-writing")?;
    panel.tile.field_mut().context("a field")?.select_all();
    panel.show()?;
    wait(60);
    see(&panel, "6-selected")?;

    panel.press(Hit::Add)?;
    wait(170);
    see(&panel, "6-added")?;

    panel.press(Hit::Pick)?;
    wait(300);
    see(&panel, "7-songs")?;
    panel.tile.field_mut().context("a field")?.insert("zz");
    panel.show()?;
    wait(60);
    see(&panel, "8-no-song")?;
    panel.press(Hit::Tab(Tab::Recent))?;
    wait(500);
    let recent = see(&panel, "9-recent")?;
    panel.view.hover(Some(Hit::Happened(0)))?;
    assert!(panel.view.scroll(40.0)?);
    wait(300);
    assert_ne!(recent, see(&panel, "10-recent-scrolled")?);
    let list = panel.view.list_rect.context("a list")?;
    let first = (list.x + 90.0, list.y + 6.0);
    assert_eq!(
        panel.view.hit(first),
        Some(Hit::Happened(1)),
        "scrolled by a row and a bit"
    );
    assert!(panel.view.scroll(9_000.0)? && !panel.view.scroll(10.0)?);

    panel.press(Hit::Tab(Tab::Notes))?;
    let text =
        "Bounce at 96 kHz.\n\nThe second verse needs room: fewer hats, and the pad an octave up. "
            .repeat(6);
    let note = |id: &str, name: &str| Note {
        id: id.into(),
        name: name.into(),
        text: text.clone(),
    };
    panel.take(News::Notes(vec![
        note("a", "Paper Boats"),
        note("b", "Night Ferry"),
    ]))?;
    wait(500);
    see(&panel, "11-notes")?;
    panel.press(Hit::Note(1))?;
    wait(500);
    see(&panel, "12-note")?;
    assert!(panel.view.scroll(60.0)?, "a long note should scroll");

    panel.press(Hit::Tab(Tab::Next))?;
    panel.take(News::Gone)?;
    wait(500);
    see(&panel, "13-closed")?;
    panel.view.close()?;
    wait(CLOSE_MS + 60);
    let gone = see(&panel, "14-gone")?;
    let faint = |p: &[u8]| p[..3].iter().all(|v| *v < 12);
    assert!(
        gone.chunks(4).all(faint),
        "closed, there should be nothing left"
    );
    Ok(())
}

fn app(program: &str, percent: u8) -> AppSound {
    AppSound {
        program: program.into(),
        name: program.into(),
        percent,
        muted: false,
        playing: true,
    }
}

/// How many pixels two pictures differ in, below Session Desk's part.
fn differ(a: &[u8], b: &[u8]) -> usize {
    let pairs = a.chunks(4).zip(b.chunks(4));
    pairs
        .skip(a.len() / 4 * 36 / 100)
        .filter(|(a, b)| a != b)
        .count()
}

fn every_control(scale: f32, light: bool, name: &str) -> Result<()> {
    let mut panel = Panel::new(scale, light)?;
    let see = |panel: &Panel, what: &str| panel.picture(&format!("{name}-c{what}"));
    panel.take(News::Desk(desk()?))?;
    wait(300);
    let folded = see(&panel, "0-folded")?;
    assert_eq!(panel.view.tall(), HEIGHT);
    for control in [Control::Dark, Control::Volume, Control::Ring, Control::Apps] {
        let hit = Hit::Control(control);
        assert_eq!(panel.view.hit(panel.middle(hit)?), Some(hit));
    }

    // Switches, the timer and a slider: each where it is.
    panel.controls.clock = true;
    panel.controls.night = true;
    panel.controls.timer = Timer::Under {
        left: "16:40".into(),
        part: 2.0 / 3.0,
        paused: false,
        about: Some("Bass drops out in the second verse".into()),
    };
    panel.show()?;
    wait(60);
    let turning = see(&panel, "1-turning")?;
    wait(600);
    let on = see(&panel, "2-on")?;
    assert!(differ(&folded, &on) > 500 && differ(&turning, &on) > 50);
    panel.view.drag(Control::Volume, 20)?;
    panel.controls.slide(Control::Volume, 20);
    panel.view.press(Some(Hit::Control(Control::Volume)))?;
    wait(200);
    let low = see(&panel, "3-low")?;
    assert!(differ(&on, &low) > 500);
    panel.view.press(None)?;
    panel.controls.volume = Some((20, true));
    panel.controls.timer = Timer::Over;
    panel.show()?;
    wait(600);
    assert!(differ(&low, &see(&panel, "4-muted-and-over")?) > 500);

    // The lists, one after the other, and back.
    let output = |name: &str, default| Output {
        id: name.into(),
        name: name.into(),
        default,
        headphones: name.starts_with("Head"),
    };
    panel.controls.outputs = Some(vec![
        output("Speakers (High Definition Audio, with a long name)", false),
        output("Headphones", true),
    ]);
    panel.controls.headphones = true;
    panel.show()?;
    wait(90);
    see(&panel, "5-unfolding")?;
    wait(600);
    let outputs = see(&panel, "6-outputs")?;
    panel.controls.apps = Some(Vec::new());
    let mut quiet = app("Discord", 45);
    quiet.muted = true;
    panel
        .controls
        .take_apps(vec![app("FL Studio", 90), app("Firefox", 70), quiet]);
    let icon = muelle_shell::icons::load_icon(r"C:\Windows\explorer.exe", (20.0 * scale) as u32)?;
    panel.controls.take_icon("Firefox", icon);
    panel.controls.timer = Timer::Set(25);
    panel.show()?;
    wait(700);
    let apps = see(&panel, "7-apps")?;
    assert!(differ(&outputs, &apps) > 2000);
    assert_eq!(panel.view.tall(), UNFOLDED);
    let first = panel.middle(Hit::Control(Control::AppVolume(0)))?;
    let percent = panel.view.percent_at(Control::AppVolume(0), first.0);
    assert_eq!(percent, Some(50));

    // Folded, it is as it was before.
    (panel.controls.outputs, panel.controls.apps) = (None, None);
    panel.controls.headphones = false;
    panel.show()?;
    wait(120);
    see(&panel, "8-folding")?;
    panel.controls.volume = Some((62, false));
    (panel.controls.clock, panel.controls.night) = (false, false);
    panel.show()?;
    wait(700);
    let again = see(&panel, "9-again")?;
    assert_eq!(panel.view.tall(), HEIGHT);
    let changed = differ(&folded, &again);
    assert!(changed < 60, "{changed} pixels are not as before");
    Ok(())
}

#[test]
fn a_symbol_should_lie_in_the_middle_of_its_button() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0_f32] {
        for (side, room) in [(15.0, 28.0), (14.0, 28.0), (17.0, 28.0), (20.0, 46.0)] {
            let [side, room] = [side, room].map(|v: f32| (v * scale).round());
            let drawn = middling(side, room);
            assert!((room - drawn) % 2.0 == 0.0 && (0.0..=1.0).contains(&(drawn - side)));
        }
    }
}

#[test]
#[ignore = "shows a window past the edge of the displays"]
fn native_panel_shows_every_state_dark() -> Result<()> {
    every_state(1.0, false, "dark")
}

#[test]
#[ignore = "shows a window past the edge of the displays"]
fn native_panel_shows_every_state_light_and_large() -> Result<()> {
    every_state(2.0, true, "light")
}

#[test]
#[ignore = "shows a window past the edge of the displays"]
fn native_panel_shows_every_control_dark() -> Result<()> {
    every_control(1.0, false, "dark")
}

#[test]
#[ignore = "shows a window past the edge of the displays"]
fn native_panel_shows_every_control_light_and_large() -> Result<()> {
    every_control(2.0, true, "light")
}

/// Every word on a button, in full, in all eight languages.
#[test]
fn native_buttons_should_have_room_for_their_words() -> Result<()> {
    let (_queue, gfx) = private_gfx()?;
    for t in crate::strings::ALL {
        let words = Words::of(t);
        let time = format!("120 {}", t.timer_unit);
        let widths = [
            (words.tabs[0], 0.0, 93.0),
            (words.tabs[1], 0.0, 93.0),
            (words.tabs[2], 0.0, 93.0),
            (words.done, 18.0, 89.0),
            (words.not_now, 0.0, 89.0),
            (&time, 18.0, 89.0),
            // Beside its two round buttons.
            (words.start, 0.0, 70.0),
        ];
        for (word, beside, room) in widths {
            let width = gfx.text_width(word, 12.5, true)? + beside + 8.0;
            assert!(width <= room, "{word}: {width}");
        }
        let quiet = [
            (words.minutes, 11.0, 60.0),
            (words.working, 12.0, 124.0),
            (words.play_on, 12.0, 282.0),
            (words.no_apps, 12.5, 282.0),
        ];
        for (word, size, room) in quiet {
            let width = gfx.text_width(word, size, false)?;
            assert!(width <= room, "{word}: {width}");
        }
        let over = gfx.text_width(words.over, 12.0, true)?;
        assert!(over <= 124.0, "{}: {over}", words.over);
        // Between a cover and the dot.
        for why in [t.desk_closed, t.desk_missing] {
            let width = gfx.text_width(why, 12.5, false)?;
            assert!(width <= 194.0, "{why}: {width}");
        }
    }
    Ok(())
}

/// The longest titles, and scripts that wrap, join or read the other way.
#[test]
fn native_text_should_stay_in_its_place() -> Result<()> {
    let (_queue, gfx) = private_gfx()?;
    let texts = [
        "word ".repeat(100),
        "W".repeat(500),
        "🎹".repeat(250),
        "لم يبق شيء ".repeat(45),
        "ก็".repeat(150),
        "a\nb\nc\nd\ne".into(),
        " ".into(),
        "…".into(),
    ];
    for text in &texts {
        for (scale, lines, width) in [(1.0, 3, 282.0), (1.25, 1, 204.0), (2.0, 1, 20.0)] {
            let block = Block {
                text,
                size: 14.5,
                bold: true,
                struck: true,
                width,
                lines,
            };
            let drawn = gfx.text_block(block, scale)?;
            let what: String = text.chars().take(12).collect();
            let most = lines as f32 * 14.5 * scale * 1.75;
            assert!(drawn.width <= width * scale, "{what}: {}", drawn.width);
            assert!(drawn.height <= most, "{what}: {} of {most}", drawn.height);
        }
        let at = stops(text);
        let places = gfx.caret_places(text, FIELD_SIZE, 1.0, &at)?;
        assert_eq!(places.len(), at.len());
        gfx.line_through(text, FIELD_SIZE, 1.0, (188.0, 28.0), 3000.0)?;
    }
    Ok(())
}
