#![allow(clippy::unwrap_used)]
use super::*;

const WORDS: Words = Words {
    most_used: "Most used",
    all_apps: "All apps",
    recent: "Recent",
    a_to_z: "A to Z",
    nothing: "Nothing",
    empty: "Empty",
};

fn full_home(width: f32) -> Vec<Spot> {
    let used: Vec<usize> = (0..columns(width)).collect();
    let tiles = Shelf::TILES.map(|shelf| (shelf, (10..20).collect()));
    home(
        width,
        &Home {
            used: &used,
            tiles: &tiles,
        },
        &WORDS,
    )
}

fn overlap(one: Rect, two: Rect) -> bool {
    one.x < two.x + two.width
        && two.x < one.x + one.width
        && one.y < two.y + two.height
        && two.y < one.y + one.height
}

#[test]
fn the_home_page_should_fit_without_scrolling() {
    let spots = full_home(WIDTH);
    assert_eq!(columns(WIDTH), 7);
    assert!(PAGE + end(&spots) <= HEIGHT, "{}", PAGE + end(&spots));
    assert!(
        PAGE + end(&spots) > HEIGHT - 4.0,
        "{} is too short",
        PAGE + end(&spots)
    );
}

#[test]
fn nothing_should_lie_over_something_else_or_past_the_sides() {
    for width in [380.0, 460.0, 620.0, WIDTH] {
        for spots in [
            full_home(width),
            shelf(width, Shelf::All, &(0..60).collect::<Vec<_>>(), &WORDS),
            found(width, &[1, 2, 3], &WORDS),
        ] {
            for (at, one) in spots.iter().enumerate() {
                let end = one.rect.x + one.rect.width;
                assert!(
                    one.rect.x >= PAD - 0.1 && end <= width - PAD + 0.1,
                    "{one:?}"
                );
                for two in &spots[at + 1..] {
                    let tile = one.what == What::Tile;
                    assert!(
                        tile || !overlap(one.rect, two.rect),
                        "{width}: {one:?} {two:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_two_parts_should_be_as_far_apart_as_the_first_is_from_the_tabs() {
    let spots = full_home(WIDTH);
    let headings: Vec<&Spot> = (spots.iter())
        .filter(|spot| matches!(spot.what, What::Heading(_)))
        .collect();
    let last_app = spots.iter().rfind(|spot| matches!(spot.what, What::App(_)));
    let above = last_app.map_or(0.0, |spot| spot.rect.y + spot.rect.height);
    assert_eq!(headings[0].rect.y, headings[1].rect.y - above);
}

#[test]
fn a_tile_should_show_as_much_as_it_has() {
    let shows = |count: usize| {
        let tiles = [(Shelf::All, (0..count).collect::<Vec<_>>())];
        let spots = home(
            WIDTH,
            &Home {
                used: &[],
                tiles: &tiles,
            },
            &WORDS,
        );
        let big = spots
            .iter()
            .filter(|spot| matches!(spot.what, What::Big(_)));
        let few = spots.iter().find_map(|spot| match &spot.what {
            What::Few(_, few) => Some(few.len()),
            _ => None,
        });
        (big.count(), few)
    };
    assert_eq!(shows(0), (0, None));
    assert_eq!(shows(3), (3, None));
    assert_eq!(shows(4), (4, None));
    assert_eq!(shows(5), (3, Some(2)));
    assert_eq!(shows(50), (3, Some(4)));
}

#[test]
fn arrows_should_go_from_one_to_the_next() {
    let spots = shelf(WIDTH, Shelf::All, &(0..17).collect::<Vec<_>>(), &WORDS);
    let first = step(&spots, None, Toward::Down);
    let app = |at: Option<usize>| at.and_then(|at| spots[at].what.app());
    assert_eq!(app(first), Some(0), "not the heading");
    assert_eq!(app(step(&spots, first, Toward::Right)), Some(1));
    assert_eq!(app(step(&spots, first, Toward::Down)), Some(7));
    assert_eq!(step(&spots, first, Toward::Left), None);
    assert_eq!(step(&spots, first, Toward::Up), None);
    let of = |app| spots.iter().position(|spot| spot.what == What::App(app));
    assert_eq!(step(&spots, of(6), Toward::Right), None, "a row ends");
    assert_eq!(
        app(step(&spots, of(13), Toward::Down)),
        Some(16),
        "the nearest below"
    );
    // From an app to the tiles, and among what is in them.
    let spots = full_home(WIDTH);
    let used = spots.iter().position(|spot| spot.what == What::App(0));
    let below = step(&spots, used, Toward::Down);
    assert!(matches!(
        below.map(|at| &spots[at].what),
        Some(What::Big(_))
    ));
    let next = step(&spots, below, Toward::Right);
    assert!(matches!(next.map(|at| &spots[at].what), Some(What::Big(_))));
}

#[test]
fn a_click_should_reach_what_is_on_a_tile_and_not_the_tile() {
    let spots = full_home(WIDTH);
    let tile = spots
        .iter()
        .find(|spot| spot.what == What::Tile)
        .map(|spot| spot.rect);
    let tile = tile.unwrap();
    assert_eq!(hit(&spots, (tile.x + 2.0, tile.y + 2.0)), None);
    let middle = |quarter: (f32, f32)| {
        (
            tile.x + tile.width * quarter.0,
            tile.y + tile.height * quarter.1,
        )
    };
    let what = |at| hit(&spots, at).map(|at| spots[at].what.clone());
    assert_eq!(what(middle((0.3, 0.3))), Some(What::Big(10)));
    assert!(matches!(what(middle((0.7, 0.7))), Some(What::Few(..))));
}

#[test]
fn tabs_should_fit_whatever_the_width() {
    let words = [16.0, 36.0, 60.0, 44.0, 50.0, 34.0, 34.0];
    for width in [380.0, 460.0, WIDTH] {
        let tabs = tabs(width, &words);
        let last = tabs.last().map_or(0.0, |tab| tab.x + tab.width);
        assert!(last <= width - PAD + 0.1, "{width}: {last}");
        assert!(
            tabs.windows(2)
                .all(|two| two[0].x + two[0].width < two[1].x)
        );
    }
    assert_eq!(tabs(WIDTH, &words)[0].width, 16.0 + 28.0);
}

#[test]
fn pages_and_tabs_should_agree() {
    for tab in 0..7 {
        assert_eq!(Page::of_tab(tab).tab(), tab);
    }
    assert_eq!(Page::Shelf(Shelf::Recent).tab(), 0);
    assert_eq!(size((2000.0, 1300.0)), (WIDTH, HEIGHT));
    assert_eq!(size((900.0, 500.0)), (WIDTH, 500.0));
}
