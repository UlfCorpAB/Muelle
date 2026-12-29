//! Where the controls are, below Session Desk's part of the panel.
use super::{
    controls::{Control, Controls, Timer},
    layout::{
        Align, Button, Fill, Key, Label, Measure, Part, Piece, TILE, TILE_RADIUS, Words, button,
        label, part, rect,
    },
    tile::Hit,
};
use crate::gfx::control_center::PanelSymbol;
use muelle_core::layout::Rect;

const GAP: f32 = 10.0;
/// Above and below what is in a tile, and beside it.
const PAD: f32 = 9.0;
const SIDE: f32 = 12.0;
const LEFT: f32 = TILE.x + SIDE;
const INNER: f32 = TILE.width - 2.0 * SIDE;

/// The switches, in a square, and the timer in what is left of the row.
const ROW: f32 = TILE.y + TILE.height + GAP;
const SQUARE: f32 = 126.0;
const TIMER: f32 = TILE.width - SQUARE - GAP;
const SWITCH: f32 = 46.0;
/// From one switch to the next. To the tile's four sides it is alike.
const APART: f32 = 10.0;
const RING: f32 = 78.0;
/// The buttons under the ring.
const SMALL: f32 = 25.0;

/// The line of a slider.
const TALL: f32 = 28.0;
const SOUND: f32 = ROW + SQUARE + GAP;
const SLIDER: f32 = 22.0;
const SPACE: f32 = 9.0;

const OUTPUT: f32 = 34.0;
const HEADING: f32 = 20.0;
const APP: f32 = 34.0;
const NAME: f32 = 72.0;

/// With everything folded, and brightness in it.
#[cfg(test)]
pub const HEIGHT: f32 = 531.0;

/// The parts, and how tall the whole panel is for them: at most `most`.
pub fn lay_out(
    controls: &Controls,
    words: &Words<'_>,
    measure: &impl Measure,
    most: f32,
) -> (Vec<Part>, f32) {
    let mut parts = switches(controls);
    parts.extend(timer(&controls.timer, words, measure));
    let last = if controls.brightness.is_some() {
        2.0 * PAD + TALL + GAP
    } else {
        0.0
    };
    let room = most - SOUND - 2.0 * PAD - TALL - last - TILE.x;
    let (sound, folds) = sound(controls, words, room);
    parts.extend(sound);
    let mut end = SOUND + 2.0 * PAD + TALL + folds;
    if let Some(percent) = controls.brightness {
        let top = end + GAP;
        end = top + 2.0 * PAD + TALL;
        parts.push(tile(3, rect(TILE.x, top, TILE.width, 2.0 * PAD + TALL)));
        let (y, x) = (top + PAD, LEFT + TALL + SPACE);
        let sun = Piece::Button(symbol(PanelSymbol::Sun, 20.0));
        parts.push(part(Key::Sun, rect(LEFT, y, TALL, TALL), sun));
        let line = slider_at(x, y, LEFT + INNER - x);
        parts.push(slider(Control::Brightness, line, percent, false));
    }
    (parts, end + TILE.x)
}

fn tile(number: usize, rect: Rect) -> Part {
    part(Key::Tile(number), rect, Piece::Tile(TILE_RADIUS))
}

/// A sign with nothing behind it.
fn symbol(symbol: PanelSymbol, side: f32) -> Button {
    Button {
        symbol: Some((symbol, side)),
        ..button(Fill::Clear, "")
    }
}

fn on(control: Control, rect: Rect, piece: Piece) -> Part {
    part(Key::On(control), rect, piece).hit(Hit::Control(control))
}

fn slider_at(x: f32, y: f32, width: f32) -> Rect {
    rect(x, y + (TALL - SLIDER) / 2.0, width, SLIDER)
}

fn slider(control: Control, rect: Rect, percent: u8, quiet: bool) -> Part {
    on(control, rect, Piece::Slider { percent, quiet })
}

fn switches(controls: &Controls) -> Vec<Part> {
    let mut parts = vec![tile(0, rect(TILE.x, ROW, SQUARE, SQUARE))];
    let side = (SQUARE - 2.0 * SWITCH - APART) / 2.0;
    let all = [
        (Control::Dark, PanelSymbol::Dark, controls.dark),
        (Control::Lyrics, PanelSymbol::Lyrics, controls.lyrics),
        (Control::Clock, PanelSymbol::Clock, controls.clock),
        (Control::Night, PanelSymbol::Night, controls.night),
    ];
    for (at, (control, sign, lit)) in all.into_iter().enumerate() {
        let (column, row) = ((at % 2) as f32, (at / 2) as f32);
        let place = rect(
            TILE.x + side + column * (SWITCH + APART),
            ROW + side + row * (SWITCH + APART),
            SWITCH,
            SWITCH,
        );
        let button = Button {
            fill: Fill::Switch(lit),
            radius: SWITCH / 2.0,
            ..symbol(sign, 22.0)
        };
        parts.push(on(control, place, Piece::Button(button)));
    }
    parts
}

fn timer(timer: &Timer, words: &Words<'_>, measure: &impl Measure) -> Vec<Part> {
    let left = TILE.x + SQUARE + GAP;
    let mut parts = vec![tile(1, rect(left, ROW, TIMER, SQUARE))];
    let ring = rect(left + (TIMER - RING) / 2.0, ROW + PAD, RING, RING);
    let row = ring.y + RING + 5.0;
    let ring_part = |part: Option<f32>, faint| {
        let ring_of = Piece::Ring { part, faint };
        on(Control::Ring, ring, ring_of)
    };
    let middle = |text: Label| Piece::Label(text.at(Align::Middle));
    let line = rect(left + SIDE, row, TIMER - 2.0 * SIDE, SMALL);
    let time = |text: &str| {
        let time = Label {
            even: true,
            ..label(text, 19.0).bold()
        };
        part(
            Key::Time,
            rect(ring.x, ring.y + 26.0, RING, 26.0),
            middle(time),
        )
    };
    match timer {
        Timer::Set(minutes) => {
            parts.push(ring_part(None, false));
            let number = label(&minutes.to_string(), 19.0).bold();
            let number_at = rect(ring.x, ring.y + 17.0, RING, 26.0);
            parts.push(part(Key::Minutes, number_at, middle(number)));
            let unit = label(words.minutes, 11.0).soft();
            let unit_at = rect(ring.x, ring.y + 41.0, RING, 15.0);
            parts.push(part(Key::Unit, unit_at, middle(unit)));
            let width = (measure(words.start, 12.5, true).ceil() + 24.0).min(70.0);
            let start = ring.x + (RING - width) / 2.0;
            let round = |sign| {
                Piece::Button(Button {
                    fill: Fill::Button,
                    radius: SMALL / 2.0,
                    ..symbol(sign, 13.0)
                })
            };
            let go = Button {
                radius: SMALL / 2.0,
                ..button(Fill::Orange, words.start)
            };
            let less = rect(start - 6.0 - SMALL, row, SMALL, SMALL);
            let more = rect(start + width + 6.0, row, SMALL, SMALL);
            parts.extend([
                on(Control::Less, less, round(PanelSymbol::Minus)),
                on(
                    Control::Start,
                    rect(start, row, width, SMALL),
                    Piece::Button(go),
                ),
                on(Control::More, more, round(PanelSymbol::Plus)),
            ]);
        }
        Timer::Under {
            left,
            part: how_much,
            paused,
            about,
        } => {
            parts.push(ring_part(Some(*how_much), *paused));
            parts.push(time(left));
            let about = about.as_deref().unwrap_or(words.working);
            let about = middle(label(about, 12.0).soft());
            parts.push(part(Key::Working, line, about));
        }
        Timer::Over => {
            parts.push(ring_part(Some(1.0), false));
            parts.push(time("0:00"));
            let over = Label {
                bold: true,
                ..label(words.over, 12.0)
            };
            parts.push(part(Key::Working, line, middle(over)));
        }
    }
    parts
}

fn speaker(muted: bool) -> Piece {
    Piece::Button(Button {
        red: muted,
        ..symbol(
            if muted {
                PanelSymbol::Muted
            } else {
                PanelSymbol::Speaker
            },
            20.0,
        )
    })
}

/// And how much the unfolded lists add, up to `room`.
fn sound(controls: &Controls, words: &Words<'_>, room: f32) -> (Vec<Part>, f32) {
    let y = SOUND + PAD;
    let (percent, muted) = controls.volume.unwrap_or((0, true));
    let mute = rect(LEFT, y, TALL, TALL);
    let apps = rect(LEFT + INNER - TALL, y, TALL, TALL);
    let outputs = rect(apps.x - 6.0 - TALL, y, TALL, TALL);
    let x = LEFT + TALL + SPACE;
    let output_sign = if controls.headphones {
        PanelSymbol::Headphones
    } else {
        PanelSymbol::Output
    };
    let line = slider_at(x, y, outputs.x - SPACE - x);
    let mut parts = vec![
        on(Control::Mute, mute, speaker(muted)),
        slider(Control::Volume, line, percent, muted),
        on(
            Control::Outputs,
            outputs,
            Piece::Button(Button {
                fill: if controls.outputs.is_some() {
                    Fill::Bright
                } else {
                    Fill::Button
                },
                ..symbol(output_sign, 17.0)
            }),
        ),
        on(
            Control::Apps,
            apps,
            Piece::Button(Button {
                turned: controls.apps.is_some(),
                fill: Fill::Button,
                ..symbol(PanelSymbol::Unfold, 17.0)
            }),
        ),
    ];

    let mut taken = 0.0;
    // How many rows fit, leaving `kept` for what comes after them.
    let fits = |taken: f32, each: f32, kept: f32, count: usize| {
        let free = ((room - taken - kept) / each).floor().max(1.0);
        count.min(free as usize)
    };
    if let Some(all) = &controls.outputs {
        taken += 6.0;
        let heading = Piece::Label(label(words.play_on, 12.0).soft());
        let place = rect(LEFT, y + TALL + taken, INNER, HEADING - 4.0);
        parts.push(part(Key::PlayOn, place, heading));
        taken += HEADING;
        let kept = if controls.apps.is_some() { APP } else { 0.0 };
        let rows = fits(taken, OUTPUT, kept, all.len());
        for (row, output) in all.iter().take(rows).enumerate() {
            let top = y + TALL + taken;
            taken += OUTPUT;
            let back = Button {
                radius: 9.0,
                ..button(Fill::Clear, "")
            };
            let whole = rect(LEFT - 8.0, top, INNER + 16.0, OUTPUT);
            parts.push(on(Control::Output(row), whole, Piece::Button(back)));
            let sign = if output.headphones {
                PanelSymbol::Headphones
            } else {
                PanelSymbol::Output
            };
            let mut within = |key, place: Rect, piece| parts.push(part(key, place, piece));
            within(
                Key::OutputSign(row),
                rect(LEFT, top, 18.0, OUTPUT),
                Piece::Button(symbol(sign, 18.0)),
            );
            within(
                Key::OutputName(row),
                rect(LEFT + 26.0, top, INNER - 26.0 - 26.0, OUTPUT),
                Piece::Label(label(&output.name, 13.0)),
            );
            if output.default {
                within(
                    Key::OutputTick(row),
                    rect(LEFT + INNER - 18.0, top, 18.0, OUTPUT),
                    Piece::Button(symbol(PanelSymbol::Tick, 18.0)),
                );
            }
        }
    }
    if let Some(all) = &controls.apps {
        if all.is_empty() {
            let place = rect(LEFT, y + TALL + taken + 6.0, INNER, TALL);
            let none = Piece::Label(label(words.no_apps, 12.5).soft().at(Align::Middle));
            parts.push(part(Key::NoApps, place, none));
            taken += APP;
        }
        let rows = fits(taken, APP, 0.0, all.len());
        for (row, app) in all.iter().take(rows).enumerate() {
            let top = y + TALL + taken + 6.0;
            taken += APP;
            let icon = rect(LEFT + 4.0, top + 4.0, 20.0, 20.0);
            let quiet = app.sound.muted;
            let mut icon = part(Key::AppIcon(row), icon, Piece::Icon(app.icon.clone()));
            icon.old = quiet;
            parts.push(icon);
            let name = rect(LEFT + TALL + SPACE, top, NAME, TALL);
            let mut name = part(
                Key::AppName(row),
                name,
                Piece::Label(label(&app.sound.name, 13.0)),
            );
            name.old = quiet;
            parts.push(name);
            let x = LEFT + TALL + SPACE + NAME + SPACE;
            let mute = rect(LEFT + INNER - TALL, top, TALL, TALL);
            let line = slider_at(x, top, mute.x - SPACE - x);
            let line = slider(Control::AppVolume(row), line, app.sound.percent, quiet);
            parts.push(line);
            parts.push(on(Control::AppMute(row), mute, speaker(quiet)));
        }
    }
    let whole = rect(TILE.x, SOUND, TILE.width, 2.0 * PAD + TALL + taken);
    for part in &mut parts {
        part.folded = part.rect.y >= y + TALL;
    }
    parts.insert(0, tile(2, whole));
    (parts, taken)
}

/// The tile whose lists unfold.
pub const FOLDS: usize = 2;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_center::{controls::App, layout::tests::WORDS};
    use muelle_shell::{app_volumes::AppSound, audio_outputs::Output};

    fn width(text: &str, size: f32, _bold: bool) -> f32 {
        text.chars().count() as f32 * size * 0.55
    }

    fn unfolded(outputs: usize, apps: usize) -> Controls {
        let output = |at: usize| Output {
            id: at.to_string(),
            name: format!("Speakers {at}"),
            default: at == 0,
            headphones: at == 1,
        };
        let app = |at: usize| App {
            sound: AppSound {
                program: at.to_string(),
                name: "An app with a long name".into(),
                percent: 50,
                muted: at == 1,
                playing: true,
            },
            icon: None,
        };
        Controls {
            outputs: Some((0..outputs).map(output).collect()),
            apps: Some((0..apps).map(app).collect()),
            volume: Some((62, false)),
            brightness: Some(81),
            ..Controls::default()
        }
    }

    fn all() -> Vec<Controls> {
        let mut all = vec![
            Controls::default(),
            unfolded(2, 3),
            unfolded(1, 0),
            Controls {
                outputs: None,
                ..unfolded(0, 8)
            },
        ];
        for timer in [
            Timer::Over,
            Timer::Under {
                left: "119:59".into(),
                part: 0.4,
                paused: false,
                about: None,
            },
        ] {
            all.push(Controls {
                timer,
                ..unfolded(3, 4)
            });
        }
        all
    }

    #[test]
    fn folded_it_should_be_as_tall_as_agreed() {
        let (_, tall) = lay_out(
            &Controls {
                brightness: Some(50),
                ..Controls::default()
            },
            &WORDS,
            &width,
            1000.0,
        );
        assert_eq!(tall, HEIGHT);
        let (_, without) = lay_out(&Controls::default(), &WORDS, &width, 1000.0);
        assert_eq!(without, HEIGHT - 56.0, "no display in HDR");
    }

    #[test]
    fn the_switches_should_be_a_square_in_a_square() {
        let parts = switches(&Controls::default());
        let tile = parts[0].rect;
        assert_eq!((tile.width, tile.height), (126.0, 126.0));
        let (first, last) = (parts[1].rect, parts[4].rect);
        let sides = [
            first.x - tile.x,
            first.y - tile.y,
            tile.x + tile.width - last.x - last.width,
            tile.y + tile.height - last.y - last.height,
        ];
        assert_eq!(sides, [12.0; 4]);
        assert_eq!(last.x - first.x, last.y - first.y);
    }

    #[test]
    fn everything_should_be_inside_its_tile() {
        for controls in all() {
            let (parts, tall) = lay_out(&controls, &WORDS, &width, 2000.0);
            let tiles: Vec<Rect> = parts
                .iter()
                .filter(|part| matches!(part.piece, Piece::Tile(_)))
                .map(|part| part.rect)
                .collect();
            let end = |rect: Rect| rect.y + rect.height;
            let last = tiles.iter().copied().map(end).fold(0.0, f32::max);
            assert_eq!(last + 12.0, tall);
            for part in &parts {
                let inside = |tile: &&Rect| {
                    part.rect.x >= tile.x
                        && part.rect.y >= tile.y
                        && part.rect.x + part.rect.width <= tile.x + tile.width
                        && end(part.rect) <= end(**tile)
                };
                assert!(tiles.iter().find(inside).is_some(), "{:?}", part.key);
            }
        }
    }

    #[test]
    fn nothing_to_click_should_cover_anything_else() {
        for controls in all() {
            let (parts, _) = lay_out(&controls, &WORDS, &width, 2000.0);
            let mut keys: Vec<_> = parts.iter().map(|part| part.key).collect();
            let count = keys.len();
            keys.dedup();
            assert_eq!(keys.len(), count);
            let hits: Vec<_> = parts.iter().filter(|part| part.hit.is_some()).collect();
            for (at, one) in hits.iter().enumerate() {
                for other in &hits[at + 1..] {
                    let (a, b) = (one.rect, other.rect);
                    let apart = a.x + a.width <= b.x
                        || b.x + b.width <= a.x
                        || a.y + a.height <= b.y
                        || b.y + b.height <= a.y;
                    assert!(apart, "{:?} and {:?}", one.key, other.key);
                }
            }
        }
    }

    #[test]
    fn a_low_display_should_list_what_fits() {
        let count = |parts: &[Part], which: fn(&Key) -> bool| {
            parts.iter().filter(|part| which(&part.key)).count()
        };
        for most in [560.0, 640.0, 700.0, 900.0, 1400.0] {
            let (parts, tall) = lay_out(&unfolded(4, 12), &WORDS, &width, most);
            let apps = count(&parts, |key| matches!(key, Key::AppName(_)));
            let outputs = count(&parts, |key| matches!(key, Key::OutputName(_)));
            assert!(apps >= 1 && outputs >= 1, "{most}");
            // Down to one of each, it stays on the display.
            assert!(tall <= most.max(HEIGHT + 94.0), "{most}: {tall}");
            if most > 1300.0 {
                assert_eq!((apps, outputs), (12, 4));
            }
        }
    }

    #[test]
    fn only_what_unfolds_should_be_in_the_fold() {
        let (parts, _) = lay_out(&unfolded(2, 2), &WORDS, &width, 2000.0);
        for part in parts {
            let folds = matches!(
                part.key,
                Key::PlayOn
                    | Key::OutputSign(_)
                    | Key::OutputName(_)
                    | Key::OutputTick(_)
                    | Key::AppIcon(_)
                    | Key::AppName(_)
                    | Key::On(Control::Output(_) | Control::AppVolume(_) | Control::AppMute(_))
            );
            assert_eq!(part.folded, folds, "{:?}", part.key);
        }
    }
}
