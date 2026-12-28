use super::*;
use crate::control_center::{face::CardFace, field::Field, tile::Id};

pub const WORDS: Words<'_> = Words {
    tabs: ["Next up", "Recent", "Notes"],
    done: "Done",
    not_now: "Not now",
    open: "Open",
    start: "Start",
    minutes: "min",
    working: "Working",
    over: "Time’s up",
    play_on: "Play sound on",
    no_apps: "No app is playing",
};

fn width(text: &str, size: f32, _bold: bool) -> f32 {
    text.chars().count() as f32 * size * 0.55
}

fn cover() -> Cover {
    Cover {
        initials: "PB".into(),
        shade: 30,
    }
}

fn card(about: &str) -> Page {
    Page::Card(Box::new(CardFace {
        id: Id {
            song: "a".into(),
            card: "1".into(),
        },
        cover: cover(),
        song: "Paper Boats".into(),
        about: about.into(),
        place: "1 of 12".into(),
        title: "Bass".into(),
        ticked: false,
        timed: false,
        time: "25 min".into(),
    }))
}

fn rows(count: usize) -> Vec<Row> {
    let row = |at: usize| Row {
        cover: cover(),
        song: "Night Ferry".into(),
        about: if at.is_multiple_of(2) {
            "Ticked: Mix".into()
        } else {
            String::new()
        },
        end: "Today".into(),
        ticked: at.is_multiple_of(2),
    };
    (0..count).map(row).collect()
}

fn face(page: Page, foot: Foot, field: bool) -> Face {
    Face {
        tab: Tab::Next,
        page,
        old: matches!(foot, Foot::Closed { .. }),
        foot,
        field: field.then(|| (Field::new(9), "Add to Paper Boats".into())),
    }
}

fn all() -> Vec<Face> {
    let closed = |start: bool| Foot::Closed {
        cover: start.then(cover),
        words: "Session Desk isn’t running".into(),
        start,
    };
    let note = Page::Note {
        song: "Paper Boats".into(),
        text: "one\ntwo".into(),
    };
    vec![
        face(card("To do"), Foot::Add(cover()), true),
        face(card(""), Foot::Add(cover()), true),
        face(card("To do"), closed(true), false),
        face(card("To do"), closed(false), false),
        face(Page::Words("Nothing left".into()), Foot::Add(cover()), true),
        face(Page::Words("No song".into()), Foot::None, true),
        face(Page::Songs(rows(9)), Foot::None, true),
        face(Page::Happened(rows(9)), Foot::Add(cover()), true),
        face(Page::Notes(rows(9)), closed(true), false),
        face(note, Foot::Add(cover()), true),
        face(Page::Words(String::new()), Foot::None, false),
    ]
}

fn overlap(a: Rect, b: Rect) -> bool {
    // Side by side may differ by a rounding.
    let before = |start: f32, end: f32| start + 0.01 < end;
    before(a.x, b.x + b.width)
        && before(b.x, a.x + a.width)
        && before(a.y, b.y + b.height)
        && before(b.y, a.y + a.height)
}

#[test]
fn everything_should_be_in_the_tile_and_apart() {
    for face in all() {
        let Layout { parts, list } = lay_out(&face, &WORDS, &width);
        for (at, one) in parts.iter().enumerate() {
            let Rect {
                x,
                y,
                width,
                height,
            } = one.rect;
            let key = one.key;
            assert!(width > 20.0 && height >= 0.0, "{key:?}: {:?}", one.rect);
            assert!(
                x >= TILE.x + 4.0 && x + width <= TILE.x + TILE.width - 3.99,
                "{key:?}"
            );
            // Nothing lies on a cut; a list goes on under the lower one.
            let shelf = match key {
                Key::Tab(_) => SHELVES[0],
                Key::AddCover | Key::Line | Key::Add | Key::Track | Key::Closed => SHELVES[2],
                Key::Back if y > SHELVES[2].y => SHELVES[2],
                _ => SHELVES[1],
            };
            assert!(
                y >= shelf.y + 4.0 && (one.listed || y + height <= shelf.y + shelf.height - 4.0),
                "{key:?}: {:?}",
                one.rect
            );
            if one.listed {
                assert!(list.is_some_and(|list| one.rect.y >= list.y), "{key:?}");
            }
            // Only what lies on a row, or in the field's place, lies on something.
            let below = |key: Key| matches!(key, Key::Track | Key::Row(_, InRow::Back));
            for other in &parts[..at] {
                let swapped = one.when != other.when && one.when != When::Always;
                if !below(other.key) && !below(key) && one.listed == other.listed && !swapped {
                    assert!(!overlap(one.rect, other.rect), "{key:?} on {:?}", other.key);
                }
                assert_ne!(key, other.key);
            }
        }
    }
}

#[test]
fn the_shelves_should_fill_the_tile_with_a_cut_between_them() {
    let end = |rect: Rect| rect.y + rect.height;
    let [top, middle, bottom] = SHELVES;
    assert_eq!((top.y, end(bottom)), (TILE.y, end(TILE)));
    assert_eq!((end(top) + CUT, end(middle) + CUT), (middle.y, bottom.y));
    for face in all() {
        if let Some(list) = lay_out(&face, &WORDS, &width).list {
            assert!(list.y >= middle.y && end(list) == end(middle));
        }
    }
}

#[test]
fn the_dot_should_say_whether_session_desk_runs() {
    let dot = |face: &Face| {
        let Layout { parts, .. } = lay_out(face, &WORDS, &width);
        let dot = parts.into_iter().find(|part| part.key == Key::Add);
        dot.map(|part| (part.piece, part.hit))
    };
    let shown = |on, hit| Some((Piece::Dot { on }, hit));
    let running = face(card("To do"), Foot::Add(cover()), true);
    assert_eq!(dot(&running), shown(true, Some(Hit::Add)));
    let [_, _, installed, missing, ..] = &all()[..] else {
        panic!("no such faces");
    };
    assert_eq!(dot(installed), shown(false, Some(Hit::Start)));
    assert_eq!(dot(missing), shown(false, None));
    let looking = face(Page::Songs(rows(2)), Foot::None, true);
    assert_eq!(
        dot(&looking),
        None,
        "nothing to add while looking for a song"
    );
}

#[test]
fn an_old_card_should_offer_nothing_but_a_start() {
    let old = &all()[2];
    let Layout { parts, .. } = lay_out(old, &WORDS, &width);
    let hits: Vec<Hit> = parts.iter().filter_map(|part| part.hit).collect();
    let tabs = TABS.map(Hit::Tab);
    assert_eq!(hits, [&tabs[..], &[Hit::Start]].concat());
    let faded = |key| parts.iter().any(|part| part.key == key && part.old);
    assert!(faded(Key::Title) && faded(Key::Done) && !faded(Key::Closed));
}

#[test]
fn only_a_ticked_row_should_be_put_back() {
    let Layout { parts, .. } = lay_out(&all()[7], &WORDS, &width);
    let restored = parts.iter().filter_map(|part| match part.hit? {
        Hit::Restore(row) => Some((row, part.when)),
        _ => None,
    });
    let even = (0..9).step_by(2).map(|row| (row, When::Over(row)));
    assert!(restored.eq(even));
    assert_eq!(row_of(Some(Hit::Restore(3))), Some(3));
    assert_eq!(row_of(Some(Hit::Done)), None);
}
