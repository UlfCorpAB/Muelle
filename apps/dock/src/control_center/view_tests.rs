//! The panel in a real window past the edge of the displays.
use super::*;
use crate::{
    appearance::{Look, Material},
    control_center::{
        face,
        tile::{Tab, Tile},
        window::Window,
    },
    gfx::lock_clock::private_gfx,
    lock_clock::tests::{picture_of, pump},
};
use anyhow::Context;
use muelle_desk::{Desk, News, Note};
use serde_json::json;
use std::{path::PathBuf, time::Instant};
use windows::Win32::Foundation::RECT;

struct Panel {
    gfx: Gfx,
    view: View,
    window: Window,
    tile: Tile,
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
        let view = View::new(&gfx, look, scale, 234.0, 0)?;
        let px = |v: f32| (v * scale).round() as i32;
        let size = (px(WIDTH + 2.0 * SIDE), px(HEIGHT + GAP + BELOW));
        let bounds = RECT {
            left: 20_000,
            top: 100,
            right: 20_000 + size.0,
            bottom: 100 + size.1,
        };
        let window = Window::new(&gfx, bounds, view.root())?;
        window.show_quietly();
        let mut tile = Tile::default();
        tile.open(Some("Paper Boats 4.flp".into()), None);
        let folder = std::env::var_os("MUELLE_PANEL_FRAMES").map(PathBuf::from);
        Ok(Self {
            gfx,
            view,
            window,
            tile,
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
        self.view
            .show(&self.gfx, &face, &words, self.tile.refused())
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
    let first = (list.x + 90.0, list.y + 3.0);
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

/// Every word on a button, in full, in all eight languages.
#[test]
fn native_buttons_should_have_room_for_their_words() -> Result<()> {
    let (_queue, gfx) = private_gfx()?;
    for t in crate::strings::ALL {
        let words = Words::of(t);
        let time = format!("120 {}", t.timer_unit);
        let widths = [
            (words.tabs[0], 0.0, 80.0),
            (words.tabs[1], 0.0, 80.0),
            (words.tabs[2], 0.0, 80.0),
            (words.done, 18.0, 89.0),
            (words.not_now, 0.0, 89.0),
            (&time, 18.0, 89.0),
        ];
        for (word, beside, room) in widths {
            let width = gfx.text_width(word, 12.5, true)? + beside + 8.0;
            assert!(width <= room, "{word}: {width}");
        }
        let closed = [t.desk_closed, t.desk_missing];
        let start = gfx.text_width(words.start, 12.5, true)? + 26.0 + 9.0;
        for (why, beside) in closed.into_iter().zip([start, 0.0]) {
            let width = gfx.text_width(why, 12.5, false)? + beside;
            assert!(width <= 282.0, "{why}: {width}");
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
