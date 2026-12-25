//! What stands where on the work timer's strip, and how the strip fits in
//! the bar. Everything is counted from its right end, which stays put as it
//! grows to the left. No Windows here.

/// Logical pixels. The icon's box and what lies right of it.
pub(super) const ICON: f32 = 18.0;
pub(super) const ICON_MARGIN: f32 = 2.0;
/// The round buttons, and the left end past the last one.
pub(super) const BUTTON: f32 = 16.0;
const END: f32 = 3.0;
/// The left end past words.
const WORDS_END: f32 = 10.0;
/// What stands left of the strip keeps this far away.
pub(super) const GAP: f32 = 8.0;

/// What the timer shows in the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Face {
    /// Only its icon.
    Closed,
    /// Open, to choose the time and start.
    Setting,
    /// The time left, so many characters long.
    Counting { digits: u8, paused: bool },
    /// The same, open to pause or cancel.
    Controls { digits: u8, paused: bool },
    /// Time's up.
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Key {
    Start,
    More,
    Unit,
    Number,
    Less,
    Time,
    Pause,
    Cancel,
    Words,
}

/// One thing on the strip: how far its right end is from the strip's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Piece {
    pub key: Key,
    pub right: f32,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Strip {
    pub width: f32,
    pub pieces: Vec<Piece>,
}

/// How wide the texts are, in window pixels. `number` is room for three
/// digits, so nothing moves from 95 to 100 minutes.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Sizes {
    pub number: f32,
    pub unit: f32,
    pub start: f32,
    pub time: f32,
    pub words: f32,
}

/// `short`: without the unit, and with a round Start button. `unit_first`:
/// for a language read from right to left.
pub(super) fn strip(face: Face, short: bool, unit_first: bool, sizes: &Sizes, scale: f32) -> Strip {
    let px = |logical: f32| (logical * scale).round();
    let button = px(BUTTON);
    // Each piece, with the gap between it and the one to its right.
    let (pieces, end): (Vec<(Key, f32, f32)>, f32) = match face {
        Face::Closed => (Vec::new(), ICON_MARGIN),
        Face::Setting if short => (
            vec![
                (Key::Start, 5.0, button),
                (Key::More, 5.0, button),
                (Key::Number, 4.0, sizes.number),
                (Key::Less, 4.0, button),
            ],
            END,
        ),
        Face::Setting => {
            let start = (sizes.start + 2.0 * px(8.0)).max(px(40.0));
            let mut time = [(Key::Unit, sizes.unit), (Key::Number, sizes.number)];
            if unit_first {
                time.reverse();
            }
            let [(first, first_width), (second, second_width)] = time;
            (
                vec![
                    (Key::Start, 6.0, start),
                    (Key::More, 7.0, button),
                    (first, 6.0, first_width),
                    (second, 3.0, second_width),
                    (Key::Less, 3.0, button),
                ],
                END,
            )
        }
        Face::Counting { .. } => (vec![(Key::Time, 6.0, sizes.time)], WORDS_END),
        Face::Controls { .. } => (
            vec![
                (Key::Time, 6.0, sizes.time),
                (Key::Pause, 7.0, button),
                (Key::Cancel, 5.0, button),
            ],
            END,
        ),
        Face::Over => (vec![(Key::Words, 6.0, sizes.words)], WORDS_END),
    };
    let mut taken = px(ICON_MARGIN) + px(ICON);
    let pieces = pieces
        .into_iter()
        .map(|(key, gap, width)| {
            let right = taken + px(gap);
            taken = right + width;
            Piece { key, right, width }
        })
        .collect();
    Strip {
        width: taken + px(end),
        pieces,
    }
}

/// Where the strip ends up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    pub short: bool,
    pub left: f32,
    /// It needs the place of the app's name too.
    pub over_name: bool,
}

/// Chooses between the `full` and the `short` width for a strip that ends at
/// `right`. Down to `free_from` nothing has to move for it; `name_end` is
/// where the app's name ends.
pub(super) fn fit(right: f32, free_from: f32, name_end: f32, full: f32, short: f32) -> Fit {
    let is_short = right - full < free_from;
    let width = if is_short { short } else { full };
    let left = (right - width).max(0.0);
    Fit {
        short: is_short,
        left,
        over_name: left < name_end + GAP,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACES: [Face; 7] = [
        Face::Closed,
        Face::Setting,
        Face::Counting {
            digits: 5,
            paused: false,
        },
        Face::Counting {
            digits: 6,
            paused: true,
        },
        Face::Controls {
            digits: 4,
            paused: false,
        },
        Face::Controls {
            digits: 6,
            paused: true,
        },
        Face::Over,
    ];

    /// English, and words as long as they get.
    fn sizes(scale: f32) -> [Sizes; 2] {
        [
            Sizes {
                number: 23.0 * scale,
                unit: 23.0 * scale,
                start: 27.0 * scale,
                time: 35.0 * scale,
                words: 57.0 * scale,
            },
            Sizes {
                number: 23.0 * scale,
                unit: 41.0 * scale,
                start: 58.0 * scale,
                time: 43.0 * scale,
                words: 82.0 * scale,
            },
        ]
    }

    fn every_strip(check: impl Fn(Face, &Strip, f32)) {
        for scale in [1.0, 1.25, 1.5, 2.0, 2.5] {
            for sizes in sizes(scale) {
                for face in FACES {
                    for (short, unit_first) in
                        [(false, false), (true, false), (false, true), (true, true)]
                    {
                        check(face, &strip(face, short, unit_first, &sizes, scale), scale);
                    }
                }
            }
        }
    }

    #[test]
    fn pieces_should_stay_on_the_strip_and_apart() {
        every_strip(|face, strip, scale| {
            // The icon is first, at the right end.
            let mut taken = (ICON + ICON_MARGIN) * scale;
            for piece in &strip.pieces {
                assert!(piece.right > taken, "{face:?} {strip:?}");
                taken = piece.right + piece.width;
            }
            assert!(taken < strip.width, "{face:?} {strip:?}");
        });
    }

    #[test]
    fn each_face_should_have_its_own_pieces() {
        let sizes = sizes(1.0)[0];
        let keys = |face, short| -> Vec<Key> {
            strip(face, short, false, &sizes, 1.0)
                .pieces
                .iter()
                .map(|piece| piece.key)
                .collect()
        };
        // From the right: minus, the number, "min", plus, Start, the icon.
        assert_eq!(
            keys(Face::Setting, false),
            [Key::Start, Key::More, Key::Unit, Key::Number, Key::Less]
        );
        assert_eq!(
            keys(Face::Setting, true),
            [Key::Start, Key::More, Key::Number, Key::Less]
        );
        assert_eq!(keys(FACES[2], false), [Key::Time]);
        assert_eq!(keys(FACES[4], false), [Key::Time, Key::Pause, Key::Cancel]);
        assert_eq!(keys(Face::Over, false), [Key::Words]);
        assert!(keys(Face::Closed, false).is_empty());
    }

    #[test]
    fn the_short_form_should_save_a_third() {
        let sizes = sizes(1.0)[0];
        let width = |short| strip(Face::Setting, short, false, &sizes, 1.0).width;
        assert!(
            width(true) < width(false) * 0.7,
            "{} {}",
            width(true),
            width(false)
        );
        assert!(width(false) < 175.0);
    }

    #[test]
    fn it_should_open_in_full_where_there_is_room() {
        // A 1920 pixel display: the notch ends at 1143.
        let fit = fit(1540.0, 1159.0, 100.0, 170.0, 116.0);
        assert_eq!((fit.short, fit.left, fit.over_name), (false, 1370.0, false));
    }

    #[test]
    fn it_should_be_short_before_anything_moves_for_it() {
        // A 1366 pixel laptop: the notch ends at 866.
        let laptop = fit(1006.0, 882.0, 100.0, 170.0, 116.0);
        assert_eq!((laptop.short, laptop.left), (true, 890.0));
        // Exactly enough room is enough.
        assert!(!fit(1052.0, 882.0, 100.0, 170.0, 116.0).short);
    }

    #[test]
    fn it_should_never_leave_the_bar() {
        for right in (30..4000).step_by(7) {
            for free_from in [0, 90, 400, 1200, 3000] {
                let (right, free_from) = (right as f32, free_from as f32);
                let fit = fit(right, free_from, 90.0, 170.0, 116.0);
                assert!(fit.left >= 0.0 && fit.left < right, "{right} {fit:?}");
                assert_eq!(fit.over_name, fit.left < 90.0 + GAP, "{right} {fit:?}");
            }
        }
    }
}
