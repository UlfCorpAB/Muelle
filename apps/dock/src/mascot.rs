//! The mascot: Claude's crab, a capybara or Olga the pug, in pixel art. All share the same event acts and optional quiet
//! companion choreography (see `companion`).
//!
//! Cost: nothing while it is away. An act creates a small click-through
//! window, hands the whole choreography to the compositor as keyframe
//! animations (the body slides smoothly, the legs step at 8 fps, as pixel
//! art does) and is destroyed when it ends. The dock only checks, every
//! 50 ms of those few seconds, whether the pointer is on the crab, so it can
//! react.

#[path = "mascot/companion.rs"]
pub mod companion;
#[path = "mascot/placement.rs"]
mod placement;

use std::time::{Duration, Instant};

use anyhow::Result;
pub use muelle_config::MascotCharacter as Character;
use muelle_core::frame::DockEdge;
use muelle_shell::icons::IconImage;
use windows::{
    Foundation::TimeSpan,
    UI::Composition::{
        CompositionEasingFunction, CompositionStretch, ContainerVisual,
        Desktop::DesktopWindowTarget, SpriteVisual, Visual,
    },
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SW_SHOWNOACTIVATE,
            ShowWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{HSTRING, Interface, h, w},
};
use windows_numerics::{Matrix4x4, Vector2, Vector3};

use crate::gfx::Gfx;

/* --------------------------------------------------------------- Sprites */

/// Sprite cells. `.` is transparent.
fn color(cell: u8) -> Option<[u8; 3]> {
    Some(match cell {
        b'k' | b'e' => [43, 20, 18],
        b'o' => [232, 116, 64],
        b'h' => [255, 214, 160],
        b'd' => [204, 84, 44],
        b'p' => [244, 140, 140],
        b'm' => [226, 70, 60],
        b'b' => [70, 160, 235],
        b'B' => [170, 215, 250],
        b'r' => [236, 72, 72],
        b'R' => [255, 150, 150],
        b'z' => [235, 238, 245],
        b'w' => [255, 255, 255],
        // The capybara: tan fur, its shade, its muzzle, the inside of its
        // ears and its legs.
        b'A' => [226, 150, 86],
        b'a' => [208, 128, 70],
        b'M' => [160, 94, 58],
        b'u' => [204, 120, 86],
        b'U' => [140, 82, 54],
        // Olga: her soft dark brown lines, fawn coat, and the brown of
        // her muzzle and ear.
        b'q' => [66, 26, 8],
        b'G' => [250, 216, 172],
        b'N' => [114, 72, 48],
        _ => return None,
    })
}

const WIDTH: usize = 22;

/// The body, 22 cells wide, without a face.
const BODY: [&str; 12] = [
    "....kkkkkkkkkkkkkk....",
    "...khhooooooooooook...",
    "...khoooooooooooook...",
    "...kooooooooooooook...",
    "...kooooooooooooook...",
    "kkkkooooooooooooookkkk",
    "kooooooooooooooooooook",
    "kooooooooooooooooooook",
    "kkkkooooooooooooookkkk",
    "...kooooooooooooook...",
    "...kooooooooooooook...",
    "...kddddddddddddddk...",
];

/// The legs standing, and mid-step (the first and third lifted).
const LEGS: [[&str; 3]; 2] = [
    [
        "...kddkkddkkddkkddk...",
        "...kddkkddkkddkkddk...",
        "...kkkkkkkkkkkkkkkk...",
    ],
    [
        "...kddkkddkkddkkddk...",
        "...kkkkkddkkkkkkddk...",
        ".......kkkk....kkkk...",
    ],
];

/// A cell drawn over a sprite: row, column and color.
type Mark = (usize, usize, u8);
/// Rows drawn over a sprite from (row, column): `.` leaves a cell as it
/// is, a space clears it.
type Patch = (usize, usize, &'static [&'static str]);

/// Symmetric pets are 26 cells wide and drawn as the left half of each row
/// (columns 0 to 11), mirrored onto the right; what is not symmetric is
/// patched on top. Pets that are not symmetric give whole rows, at least
/// this wide (Olga's are wider).
const PET_WIDTH: usize = 26;
/// Column `c` of a left half mirrors to column `PET_MIRROR - c`.
const PET_MIRROR: usize = 23;

struct Pet {
    /// Each row's left half, mirrored onto the right; or, for a mascot that
    /// is not symmetric, the whole row (`PET_WIDTH` or longer), drawn as it is.
    half: &'static [&'static str],
    patches: &'static [Patch],
    /// Mid-step: a front paw lifted.
    step: &'static [Patch],
    /// For each face: cells mirrored onto both sides (eyes, cheeks), then
    /// cells drawn as they are (mouth, tear).
    face: fn(Face) -> (&'static [Mark], &'static [Mark]),
    /// Patches that change with the face and the step; drawn after
    /// `patches` and `step`.
    pose: fn(Face, bool) -> &'static [Patch],
    /// A pet drawn as whole frames instead (Olga): the rows for each face
    /// and gait, all as big as `half`. Its faces then have no marks.
    frames: Option<fn(Face, Gait) -> &'static [&'static str]>,
    /// Which way it looks as drawn, so it can turn to the way it walks.
    facing: Facing,
}

/// Which way a mascot looks as drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Facing {
    Left,
    Right,
    /// Symmetric: never mirrored.
    Both,
}

/// Whether `character`, walking right (or left), is drawn mirrored so it
/// looks the way it goes.
pub fn mirrored(character: Character, moving_right: bool) -> bool {
    match pet(character).map_or(Facing::Both, |pet| pet.facing) {
        Facing::Left => moving_right,
        Facing::Right => !moving_right,
        Facing::Both => false,
    }
}

/// No pose of its own: the same body for every face.
fn still(_: Face, _: bool) -> &'static [Patch] {
    &[]
}

impl Pet {
    /// Without a face, standing still or in either step of a walk.
    fn body(&self, face: Face, gait: Gait) -> Vec<Vec<u8>> {
        if let Some(frames) = self.frames {
            return frames(face, gait)
                .iter()
                .map(|row| row.as_bytes().to_vec())
                .collect();
        }
        let step = gait.stepping();
        let mut grid: Vec<Vec<u8>> = self
            .half
            .iter()
            .map(|half| {
                if half.len() >= PET_WIDTH {
                    return half.as_bytes().to_vec();
                }
                let mut row = vec![b'.'; PET_WIDTH];
                for (column, &cell) in half.as_bytes().iter().enumerate() {
                    row[column] = cell;
                    row[PET_MIRROR - column] = cell;
                }
                row
            })
            .collect();
        let pose = (self.pose)(face, step);
        let step: &[Patch] = if step { self.step } else { &[] };
        for &(top, left, rows) in self.patches.iter().chain(step).chain(pose) {
            for (y, row) in rows.iter().enumerate() {
                for (x, &cell) in row.as_bytes().iter().enumerate() {
                    match cell {
                        b'.' => {}
                        b' ' => grid[top + y][left + x] = b'.',
                        cell => grid[top + y][left + x] = cell,
                    }
                }
            }
        }
        grid
    }

    /// The face's cells, the mirrored ones on both sides.
    fn marks(&self, face: Face) -> Vec<Mark> {
        let (both, as_is) = (self.face)(face);
        both.iter()
            .flat_map(|&(row, column, cell)| {
                [(row, column, cell), (row, PET_MIRROR - column, cell)]
            })
            .chain(as_is.iter().copied())
            .collect()
    }

    fn grid(&self, face: Face, gait: Gait) -> Vec<Vec<u8>> {
        let mut grid = self.body(face, gait);
        for (row, column, cell) in self.marks(face) {
            grid[row][column] = cell;
        }
        grid
    }
}

/// A capybara, a round loaf seen three-quarters: its muzzle and far eye
/// to the right, so its faces are not mirrored.
const CAPYBARA: Pet = Pet {
    half: &[
        "......kk....",
        ".....kuuk...",
        "....kkuAkkkk",
        "...kAAAAAAAA",
        "..kAAAAAAAAA",
        "..kAAAAAAAAA",
        ".kAAAAAAAAAA",
        ".kAAAAAAAAAA",
        ".kAAAAAAAAAA",
        ".kAAAAAAAAAA",
        ".kAAAAAAAAAA",
        ".kAAAAAAAAAA",
        ".kAaaaaaaaaa",
        ".kAAAAAAAAAA",
        "kAAAAAAAAAAA",
        "kAAAAAAAAAAA",
        "kAAAAAAAAAAA",
        "kAAAAAUUAAAA",
        "kAAAAUUUUAAA",
        ".kAAAUUUUAAA",
        "..kkkkkkkkkk",
    ],
    patches: &[
        (4, 5, &["hh"]),
        // The muzzle.
        (
            5,
            13,
            &[
                "..MMMM..", ".MMMMMM.", "MMMMMMMM", "MMMMMMMM", "MMMMMMMM", ".MMMMMM.", "..MMMM..",
            ],
        ),
    ],
    // The near front leg lifted, inside the round body.
    step: &[(16, 5, &[".UU.", "UUUU", "UUUU", "AAAA"])],
    face: capybara_face,
    pose: still,
    frames: None,
    facing: Facing::Right,
};

/// The capybara's nostrils, on its muzzle.
const CAPYBARA_NOSE: [Mark; 2] = [(7, 15, b'e'), (7, 18, b'e')];
/// Its far eye, a dot at the edge of its head.
const CAPYBARA_FAR_EYE: Mark = (7, 21, b'e');
/// Its open mouth under the nostrils.
const CAPYBARA_OPEN: [Mark; 10] = [
    (9, 15, b'e'),
    (9, 16, b'e'),
    (9, 17, b'e'),
    (9, 18, b'e'),
    (10, 15, b'e'),
    (10, 16, b'm'),
    (10, 17, b'm'),
    (10, 18, b'e'),
    (11, 16, b'e'),
    (11, 17, b'e'),
];

fn capybara_face(face: Face) -> (&'static [Mark], &'static [Mark]) {
    // Nothing mirrored: the near eye is on the left, the muzzle on the right.
    const NEUTRAL: [Mark; 12] = [
        CAPYBARA_NOSE[0],
        CAPYBARA_NOSE[1],
        CAPYBARA_FAR_EYE,
        (7, 6, b'e'),
        (8, 6, b'e'),
        (9, 6, b'e'),
        (10, 3, b'p'),
        (10, 4, b'p'),
        (9, 15, b'e'),
        (10, 16, b'e'),
        (10, 17, b'e'),
        (9, 18, b'e'),
    ];
    const HAPPY: [Mark; 17] = [
        CAPYBARA_NOSE[0],
        CAPYBARA_NOSE[1],
        CAPYBARA_FAR_EYE,
        (8, 4, b'e'),
        (7, 5, b'e'),
        (7, 6, b'e'),
        (8, 7, b'e'),
        CAPYBARA_OPEN[0],
        CAPYBARA_OPEN[1],
        CAPYBARA_OPEN[2],
        CAPYBARA_OPEN[3],
        CAPYBARA_OPEN[4],
        CAPYBARA_OPEN[5],
        CAPYBARA_OPEN[6],
        CAPYBARA_OPEN[7],
        CAPYBARA_OPEN[8],
        CAPYBARA_OPEN[9],
    ];
    const LOVE: [Mark; 19] = [
        CAPYBARA_NOSE[0],
        CAPYBARA_NOSE[1],
        CAPYBARA_FAR_EYE,
        (8, 4, b'e'),
        (7, 5, b'e'),
        (7, 6, b'e'),
        (8, 7, b'e'),
        (10, 3, b'p'),
        (10, 4, b'p'),
        CAPYBARA_OPEN[0],
        CAPYBARA_OPEN[1],
        CAPYBARA_OPEN[2],
        CAPYBARA_OPEN[3],
        CAPYBARA_OPEN[4],
        CAPYBARA_OPEN[5],
        CAPYBARA_OPEN[6],
        CAPYBARA_OPEN[7],
        CAPYBARA_OPEN[8],
        CAPYBARA_OPEN[9],
    ];
    const SAD: [Mark; 13] = [
        CAPYBARA_NOSE[0],
        CAPYBARA_NOSE[1],
        CAPYBARA_FAR_EYE,
        (8, 4, b'e'),
        (9, 5, b'e'),
        (9, 6, b'e'),
        (8, 7, b'e'),
        (10, 6, b'b'),
        (11, 6, b'b'),
        (10, 15, b'e'),
        (9, 16, b'e'),
        (9, 17, b'e'),
        (10, 18, b'e'),
    ];
    const SLEEP: [Mark; 10] = [
        CAPYBARA_NOSE[0],
        CAPYBARA_NOSE[1],
        (8, 20, b'e'),
        (8, 21, b'e'),
        (8, 4, b'e'),
        (8, 5, b'e'),
        (8, 6, b'e'),
        (8, 7, b'e'),
        (9, 16, b'm'),
        (9, 17, b'm'),
    ];
    let marks: &'static [Mark] = match face {
        Face::Neutral => &NEUTRAL,
        Face::Happy => &HAPPY,
        Face::Love => &LOVE,
        Face::Sad => &SAD,
        Face::Sleep => &SLEEP,
    };
    (&[], marks)
}

/// Olga, a pug, from the owner's own sprite sheet: she sits facing out,
/// beams with "!!" when happy, winks with a heart in love, turns her back
/// when sad, shuts her eyes to blink and sleep, and walks side on (a
/// trot, a run when happy). Whole frames, all on one canvas with her feet
/// on its bottom row; drawn looking left.
const OLGA: Pet = Pet {
    half: OLGA_SIT,
    patches: &[],
    step: &[],
    face: no_marks,
    pose: still,
    frames: Some(olga_frame),
    facing: Facing::Left,
};

fn olga_frame(face: Face, gait: Gait) -> &'static [&'static str] {
    match (gait, face) {
        (Gait::Still, Face::Neutral) => OLGA_SIT,
        (Gait::Still, Face::Happy) => OLGA_EXCITED,
        (Gait::Still, Face::Love) => OLGA_WINK,
        (Gait::Still, Face::Sad) => OLGA_BACK,
        (Gait::Still, Face::Sleep) => OLGA_SLEEP,
        (Gait::Stride, Face::Happy) => OLGA_WALK[2],
        (Gait::Step, Face::Happy) => OLGA_WALK[3],
        (Gait::Stride, _) => OLGA_WALK[0],
        (Gait::Step, _) => OLGA_WALK[1],
    }
}

/// No face drawn over the body: it is in the frame.
fn no_marks(_: Face) -> (&'static [Mark], &'static [Mark]) {
    (&[], &[])
}

const OLGA_SIT: &[&str] = &[
    "..............................",
    "..............................",
    "..............................",
    "..........qqqqqq..............",
    ".......qqqGGGGGGqqq...........",
    ".....qqqGGGGGGGGGGqqq.........",
    ".....qqGGGGGGGGGGqqqq.........",
    "....qNqGGGGGGGGGqqNNNq........",
    "...qNNqGGGGqqGGGqqNNNNq.......",
    "..qNNqqGGGGwwwGGqqNNNNNq......",
    "..qNNqwwGGwwwwwGGqqNNNNq......",
    "..qqqwqqwGwqqqwwGGqNNNNq......",
    "...qqwqqwGwqqqwwGGGqqqq.......",
    "...qqwqqwGwqqqwwGGGGqq........",
    "...qNNwqqqNwwwwGGGGGGq........",
    "...qNNNNqNNNwqGGGGGGGq........",
    "...qNNNNqNNNNqGGGGGGGGq.......",
    "....qNNqrqNNNNqGGGGGGGq.......",
    "....qqqqrqNNNqGGGqGGGGqqqq....",
    "...qGGGqqqqqqGGGGGGGGGGqGGq...",
    "..qGGGGGGGGGqqqGGGGGGGGqqGq...",
    "..qGGGGGGGGqGGGGGGqGGGGqqqq...",
    "..qGGGqGGGGGGqGGGGqGGGGqqq....",
    "..qqGGqqGGGGGqGGGqqGGGGq......",
    "...qqGqqGGGqqqGGqqGGGqq.......",
    "....qqqqqqqqqqqqqqqqqq........",
];
const OLGA_EXCITED: &[&str] = &[
    "...N..........................",
    "...NN.........................",
    "NN..N..........qqqq...........",
    ".NN........qqqqGGGqqq.........",
    "..N.....qqqqGGGGGGGqq.........",
    ".......qqNqGGGGGGGGGGqqq......",
    "......qNNqqGGGGGGGGGGGGq......",
    ".....qqNNqGGGGqqGGGGqqqGq.....",
    ".....qNNqqwwGGGGGGGqNNNNqq....",
    "......qqwwqwwwwwwGGqNNNNNq....",
    ".......qwqqqwqqqwwGqqNNNNq....",
    "......qqwqqqwqqqqwGGqNNNNq....",
    "......qNNwqqwwqqwwGGqqNNqq....",
    "......qNNNqNNwwwwGGGGqqqq.....",
    "......qNNqqNNNNwGGGGGGGGq.....",
    ".......qNqrqNNNqGGGGGGGGq.....",
    ".......qqqrqNNNqGGGGGGGGqq....",
    "........GqqqqqqGGGGqGGGGGq....",
    ".......qGGGGqqGGGGqGGGGGGqqq..",
    "......qqGGGGGqqqGGGGGGGGGGqGq.",
    "......qGGGGGGGGGGGGGGGGGGGqGGq",
    "......qGGGGGGGGGGGGGGGqGGGGqGq",
    "......qGGGqGGGqGqGGGGqGGGGGqGq",
    "......qqGGqGGGqGqGGGqqGGGGqqq.",
    ".......qGGqqGGqqqGGGqqGGqqq...",
    ".......qqqqqqqqqqqqqqqqqqq....",
];
const OLGA_WINK: &[&str] = &[
    "..............................",
    "..............................",
    "........................qqqq..",
    "........................qqqq..",
    "..........qqqqqqq.......qqqq..",
    ".......qqqGGGGGGGqq......qq...",
    ".....qqqGGGGGGGGGGGqq.........",
    "....qNqGGGGGGGGGGqqqNq........",
    "...qNNqGGGGGGGGGqqNNNqq.......",
    "..qqNqGGGGGGqGGGqqNNNNq.......",
    "..qNNqGGGGGGGGGGqqNNNNNq......",
    "..qNqGqqGGGwwwwGGqNNNNNq......",
    "...qqGGGGGwqqqwwGqqNNNNq......",
    "....qwwqqqwqqqqwGGqqNNq.......",
    "...qwwNNqNwwwwwwGGGqqq........",
    "...qNNNNqNNNwwwGGGGGGq........",
    "...qNNNqrqNNNqGGGGGGGGq.......",
    "...qqNNqrqNNNqGGGGGGGGq.......",
    ".....qqqrqqqqGGGqGGGGGqqqqq...",
    "....qGGqqqqqqGGqGGGGGGGqGGq...",
    "...qqGGGGGGqqGGGGGGGGGGqqGq...",
    "...qGGGGGGGGGGGGGGGqqGGGqGq...",
    "...qGGGqGGGGqGGGGGGqGGGGqqq...",
    "...qqGGqGGGGqGqGGGqqGGGqq.....",
    "....qqGqqGGGqGqGGGqqGGqq......",
    ".....qqqqqqqqqqqqqqqqqq.......",
];
const OLGA_BACK: &[&str] = &[
    "..............................",
    "..............................",
    "..............................",
    "..............................",
    "..............................",
    "..............................",
    "...........qqqqqqqq...........",
    ".........qqGGGGGGGGqq.........",
    "........qqGGGGGGGGqNNq........",
    ".......qNqGGGGGGGGqNNqq.......",
    "......qNNqGGGGGGGGqNNNq.......",
    "......qNqGGGGGGGGGGqNNq.......",
    ".......qqGGGGGGGGGGqqq........",
    "........qqGGGqqqGGGGGq........",
    "........qGGGGGGGGGGGqq........",
    "........qGGGGGGGGGGGqq........",
    ".......qGGGGGGGGGGGGGqq.......",
    ".......qGGGGGGGGGGGGGGq.......",
    "......qGGGGGGGGGGGGGGGq.......",
    "......qGGGGGGqqqGGGGGGq.......",
    "......qGGGGGqqGGqGGGGGGq......",
    "......qqGGGGqGqGqGGGGGqq......",
    ".......qGGGGqGGqqGGGGGqq......",
    ".......qqGGGGqGGGGqGGqq.......",
    "........qGqqqqqqqqqGq.........",
    ".........qq.......qqq.........",
];
const OLGA_SLEEP: &[&str] = &[
    "..............................",
    "..............................",
    "..............................",
    "..........qqqqqq..............",
    ".......qqqGGGGGGqqq...........",
    ".....qqqGGGGGGGGGGqqq.........",
    ".....qqGGGGGGGGGGqqqq.........",
    "....qNqGGGGGGGGGqqNNNq........",
    "...qNNqGGGGqqGGGqqNNNNq.......",
    "..qNNqqGGGGGGGGGqqNNNNNq......",
    "..qNNNNNGGGGGGGGGqqNNNNq......",
    "..qqqNNNNGGGGGGGGGqNNNNq......",
    "...qqNqqNGqGGGqGGGGqqqq.......",
    "...qqNNNNGGqqqGGGGGGqq........",
    "...qNNNNNqNGGGGGGGGGGq........",
    "...qNNNNqNNNwqGGGGGGGq........",
    "...qNNNNqNNNNqGGGGGGGGq.......",
    "....qNNqrqNNNNqGGGGGGGq.......",
    "....qqqqrqNNNqGGGqGGGGqqqq....",
    "...qGGGqqqqqqGGGGGGGGGGqGGq...",
    "..qGGGGGGGGGqqqGGGGGGGGqqGq...",
    "..qGGGGGGGGqGGGGGGqGGGGqqqq...",
    "..qGGGqGGGGGGqGGGGqGGGGqqq....",
    "..qqGGqqGGGGGqGGGqqGGGGq......",
    "...qqGqqGGGqqqGGqqGGGqq.......",
    "....qqqqqqqqqqqqqqqqqq........",
];
/// Trotting (the first two) and running (the last two).
const OLGA_WALK: [&[&str]; 4] = [
    &[
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        ".........qqqq.................",
        ".......qqGGGGqqq..............",
        ".....qqGGGGGGGGqq.............",
        "....qNGGGGGGqqqNq.............",
        "...qNqGGqGGGqNNNNq....qqq.....",
        "...qqGGwwwGGqNNNNNq..qGqGq....",
        "....qwwwqqwGGqNNNNqqqqGqGq....",
        "....qqwqqqwGGqqNNqGGGGqGGq....",
        "...qqqqwqwwGGGqqqGGGGGGqqq....",
        "...qNqNNwwGGGGGGGGGGGGGGq.....",
        "...qNqNNNNGGGGGGGGGGGGGGq.....",
        "...qqrqNNqGGGGGGGGGGGGGGGq....",
        "....qrqNNNGGGGqGGGGGGGGGGq....",
        ".....qqqqqqGGGGGGGGGGGGGGq....",
        "......qqGGGGGGGGGGGGGGGGGq....",
        "......qqGGGGqGGGGGGGqGGGq.....",
        ".......qGqGqqGqGGGGqqqGqq.....",
        "........qGqqGGqqqqqqqqGq......",
        ".........qqqGGq....qqqqq......",
        "...........qqq................",
    ],
    &[
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        ".........qqq..................",
        "......qqqqGGqqq...............",
        "....qqGGGGGGGGqqq.............",
        "...qqGGGGGGGqqNNq.....qq......",
        "..qNqGGqGGGqqNNNNq...qqGqq....",
        "..qNqGwwwGGqNNNNNqqqqqGqGqq...",
        "...qwGwqqwGGqNNNNqGGGqGGqqq...",
        "...qqGwqqwGGGqNNqGGGGGqqGqq...",
        "..qqqqwqqwGGGqqqGGGGGGGqqq....",
        "..qNqNNwwwGGGGGGGGGGGGGGq.....",
        "..qNrqNNNGGGGGGGGGGGGGGGq.....",
        "..qqrqNNNqGGGGGGGGGGGGGGGq....",
        "....qqqqGGGGGGGGGGGGGGGGGq....",
        "......qqqqGGGGGGGGGGGGGGGq....",
        ".......qqGGGGGGGGGGqGGGGq.....",
        ".......qGqGGGqGGGGGqGGGGq.....",
        ".......qqqqGGqqqGGqqqqGGq.....",
        "..........qGqq..qqqq..qGq.....",
        "..........qGq....qqq..qqq.....",
        "..........qqq.................",
    ],
    &[
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        ".........qqqq.................",
        ".......qqqGGGqq...............",
        "......qGGGGGGGGqq.............",
        "....qNqGGGGGGqqqqq............",
        "...qNqGGqGGGGqNNNqq....qqq....",
        "...qNqGGwwGGGqNNNNq...qGGGq...",
        "....qGGwqqwGGqNNNNqqqqqGqGq...",
        "....qqGwqqwGGGqNNqGGGGqqGGq...",
        "...qqqqwqqwGGGqqqqGGGGGqGGq...",
        "...qNqNNwwwGGGGGGGGGGGGGqq....",
        "...qNqNNNNGGGGGGGGGGGGGGGq....",
        "...qqrqNNqGGGGGGGGGGGGGGGq....",
        "....qrqNNGGGGGqGGGGGGGGGGGq...",
        ".....qqqqqGGGGGGGGGGGGGGGGq...",
        "........qqGGGGGGGGGGGqGGGGq...",
        "........qGGGGGGGGGGGGqGGGGq...",
        "........qGGqqqqGGGGGGqqGGq....",
        ".........qqqGqqqqqqqqqqGqq....",
        "...........qGq.......qqqq.....",
        "...........qqq.........qq.....",
    ],
    &[
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        "..............................",
        ".........qqqq.................",
        ".......qqGGGqqq...............",
        "....qqqGGGGGGGGq..............",
        "...qNqGGGGGqqqNGq.....qqq.....",
        "..qNNGGqGGGqNNNNGq...qGGGq....",
        "..qNGGwwwGGqNNNNqGqqqqGqqGq...",
        "...qGwqqqwGGqNNNqGGGGqqGGGq...",
        "...qqwqqqwGGqNNNqGGGGGGqGq....",
        "..qNqNwqwwGGGqqqGGGGGGGGqq....",
        "..qNqNwwwGGGGGGGGGGGGGGGq.....",
        "..qqrNNNqGGGGGGGGGGGGGGGGq....",
        "...qrqNNqGGGGGGGGGGGGGGGGq....",
        "....qqqNGGGGGqGGGGGGGGGGGq....",
        "......qqqGGGGGGGGGGGGGGGGq....",
        "........qGGGGGGGGGGGGqGGqq....",
        ".......qGGGGqGGGGGGGqqqGGq....",
        "......qGGGqq.qqqGGGqGq.qGq....",
        ".......qGqq....qqqqqGq..qq....",
        "........q..........qqq........",
    ],
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Neutral,
    Happy,
    Love,
    Sad,
    Sleep,
}

impl Face {
    #[cfg(test)]
    const ALL: [Self; 5] = [
        Self::Neutral,
        Self::Happy,
        Self::Love,
        Self::Sad,
        Self::Sleep,
    ];

    /// (row, column, cell) drawn over the body.
    fn marks(self) -> &'static [(usize, usize, u8)] {
        match self {
            Self::Neutral => &[
                (5, 7, b'e'),
                (6, 7, b'e'),
                (7, 7, b'e'),
                (5, 14, b'e'),
                (6, 14, b'e'),
                (7, 14, b'e'),
            ],
            Self::Happy => &[
                (6, 6, b'e'),
                (5, 7, b'e'),
                (6, 8, b'e'),
                (6, 13, b'e'),
                (5, 14, b'e'),
                (6, 15, b'e'),
                (7, 10, b'e'),
                (7, 11, b'e'),
                (8, 10, b'm'),
                (8, 11, b'm'),
            ],
            Self::Love => &[
                (5, 6, b'e'),
                (6, 7, b'e'),
                (7, 6, b'e'),
                (5, 15, b'e'),
                (6, 14, b'e'),
                (7, 15, b'e'),
                (7, 4, b'p'),
                (7, 5, b'p'),
                (7, 16, b'p'),
                (7, 17, b'p'),
            ],
            Self::Sad => &[
                (6, 6, b'e'),
                (7, 7, b'e'),
                (6, 8, b'e'),
                (6, 13, b'e'),
                (7, 14, b'e'),
                (6, 15, b'e'),
                (8, 15, b'b'),
                (9, 15, b'b'),
            ],
            Self::Sleep => &[
                (6, 6, b'e'),
                (6, 7, b'e'),
                (6, 8, b'e'),
                (6, 13, b'e'),
                (6, 14, b'e'),
                (6, 15, b'e'),
                (8, 10, b'm'),
                (8, 11, b'm'),
            ],
        }
    }
}

/// What the legs do: still, or the two alternating frames of a walk. Most
/// pets stand in their first walking frame; Olga sits instead.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gait {
    Still,
    Stride,
    Step,
}

impl Gait {
    /// The second frame of a walk, where the legs are lifted.
    fn stepping(self) -> bool {
        self == Gait::Step
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Emote {
    Heart,
    Drop,
    Sleep,
}

impl Emote {
    fn rows(self) -> &'static [&'static str] {
        match self {
            Self::Heart => &[
                ".kk.kk.", "krRkrrk", "krrrrrk", ".krrrk.", "..krk..", "...k...",
            ],
            Self::Drop => &["..k..", ".kbk.", "kbBbk", "kbbbk", ".kkk."],
            // Light, outlined in `emote_image`: readable on any wallpaper.
            Self::Sleep => &[
                "....zzzz", "......z.", "zzz..z..", "..z.zzzz", ".z......", "zzz.....",
            ],
        }
    }
}

/// The pet drawing of `character`; `None` for the crab, drawn on its own.
fn pet(character: Character) -> Option<&'static Pet> {
    match character {
        Character::Crab => None,
        Character::Capybara => Some(&CAPYBARA),
        Character::Olga => Some(&OLGA),
    }
}

/// The mascot's size, in cells: columns and rows.
fn cells(character: Character) -> (usize, usize) {
    pet(character).map_or((WIDTH, BODY.len() + LEGS[0].len()), |pet| {
        let widest = pet.half.iter().map(|row| row.len()).max().unwrap_or(0);
        (widest.max(PET_WIDTH), pet.half.len())
    })
}

/// `character` with `face` and `gait`, `cell` pixels a cell.
fn pose_image(character: Character, face: Face, gait: Gait, cell: u32) -> IconImage {
    match pet(character) {
        Some(pet) => paint(&pet.grid(face, gait), cell),
        None => crab_image(face, gait.stepping(), cell),
    }
}

/// The crab with `face`, legs standing or mid-step, `cell` pixels a cell.
fn crab_image(face: Face, step: bool, cell: u32) -> IconImage {
    let mut grid: Vec<Vec<u8>> = BODY
        .iter()
        .chain(LEGS[usize::from(step)].iter())
        .map(|row| {
            let mut row = row.as_bytes().to_vec();
            row.resize(WIDTH, b'.');
            row
        })
        .collect();
    for &(row, column, cell) in face.marks() {
        grid[row][column] = cell;
    }
    paint(&grid, cell)
}

fn emote_image(emote: Emote, cell: u32) -> IconImage {
    let rows: Vec<Vec<u8>> = emote
        .rows()
        .iter()
        .map(|row| row.as_bytes().to_vec())
        .collect();
    if emote == Emote::Sleep {
        return paint(&outlined(&rows), cell);
    }
    paint(&rows, cell)
}

/// `grid` with a one-cell dark outline around everything drawn, the grid
/// growing a cell on each side to hold it.
fn outlined(grid: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let height = grid.len() + 2;
    let width = grid.iter().map(Vec::len).max().unwrap_or(0) + 2;
    let drawn = |y: usize, x: usize| {
        y >= 1
            && x >= 1
            && grid
                .get(y - 1)
                .and_then(|row| row.get(x - 1))
                .is_some_and(|&cell| cell != b'.')
    };
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| {
                    if drawn(y, x) {
                        grid[y - 1][x - 1]
                    } else if (y.saturating_sub(1)..=y + 1)
                        .any(|ny| (x.saturating_sub(1)..=x + 1).any(|nx| drawn(ny, nx)))
                    {
                        b'k'
                    } else {
                        b'.'
                    }
                })
                .collect()
        })
        .collect()
}

/// Paints a grid, each cell a `cell` x `cell` square: whole pixels, so the
/// compositor shows it crisp.
fn paint(grid: &[Vec<u8>], cell: u32) -> IconImage {
    let columns = grid.iter().map(Vec::len).max().unwrap_or(0) as u32;
    let (width, height) = (columns * cell, grid.len() as u32 * cell);
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    for (y, row) in grid.iter().enumerate() {
        for (x, &value) in row.iter().enumerate() {
            let Some([r, g, b]) = color(value) else {
                continue;
            };
            for dy in 0..cell {
                let line = (y as u32 * cell + dy) * width;
                for dx in 0..cell {
                    let at = ((line + x as u32 * cell + dx) * 4) as usize;
                    bgra[at..at + 4].copy_from_slice(&[b, g, r, 255]);
                }
            }
        }
    }
    IconImage {
        width,
        height,
        bgra,
    }
}

/// `image` reduced to `width` x `height`, each pixel the average of the area
/// it covers: pixel art at any size without uneven cells. The poses are
/// opaque or fully transparent, so averaging their premultiplied colors is
/// exact.
fn shrink(image: &IconImage, width: u32, height: u32) -> IconImage {
    let (width, height) = (width.max(1), height.max(1));
    let fx = image.width as f32 / width as f32;
    let fy = image.height as f32 / height as f32;
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    for ty in 0..height {
        let (y0, y1) = (ty as f32 * fy, (ty + 1) as f32 * fy);
        for tx in 0..width {
            let (x0, x1) = (tx as f32 * fx, (tx + 1) as f32 * fx);
            let mut sum = [0.0f32; 4];
            let mut area = 0.0f32;
            let mut sy = y0.floor() as u32;
            while (sy as f32) < y1 && sy < image.height {
                let wy = (y1.min(sy as f32 + 1.0) - y0.max(sy as f32)).max(0.0);
                let mut sx = x0.floor() as u32;
                while (sx as f32) < x1 && sx < image.width {
                    let wx = (x1.min(sx as f32 + 1.0) - x0.max(sx as f32)).max(0.0);
                    let at = ((sy * image.width + sx) * 4) as usize;
                    for (total, &value) in sum.iter_mut().zip(&image.bgra[at..at + 4]) {
                        *total += f32::from(value) * wx * wy;
                    }
                    area += wx * wy;
                    sx += 1;
                }
                sy += 1;
            }
            let at = ((ty * width + tx) * 4) as usize;
            for (out, total) in bgra[at..at + 4].iter_mut().zip(sum) {
                *out = if area > 0.0 {
                    (total / area).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                };
            }
        }
    }
    IconImage {
        width,
        height,
        bgra,
    }
}

/// `character`'s pose drawn at exactly `width` x `height` (the menu bar).
fn pose_image_sized(character: Character, face: Face, gait: Gait, size: (u32, u32)) -> IconImage {
    // Large enough that the reduction has detail to average.
    shrink(&pose_image(character, face, gait, 8), size.0, size.1)
}

/* ------------------------------------------------------------------ Acts */

/// Why the crab comes out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// An AI plan's limit reset: back to 0 %.
    Fresh,
    /// It passed 90 %.
    Nervous,
    /// It reached 100 %.
    Exhausted,
    /// The charger was plugged in.
    Charging,
    /// The charger was unplugged: back on battery.
    Unplugged,
    /// Energy saver started.
    Sleepy,
    /// The battery fell to 20 % or 10 % on battery power.
    BatteryLow,
    /// The battery is full while charging: it can be unplugged.
    BatteryFull,
    /// The network has been lost for a few seconds.
    Offline,
    /// The network is back after being lost.
    Online,
    /// The first time Muelle is seen today: it crosses the dock and waves.
    Greeting,
    /// The recycle bin was emptied.
    Tidy,
    /// Muelle was updated: the first start of a new version.
    Updated,
    /// A long stretch of work without a pause: time for a break.
    Rest,
}

impl Act {
    #[cfg(test)]
    pub const ALL: [Self; 14] = [
        Self::Fresh,
        Self::Nervous,
        Self::Exhausted,
        Self::Charging,
        Self::Unplugged,
        Self::Sleepy,
        Self::BatteryLow,
        Self::BatteryFull,
        Self::Offline,
        Self::Online,
        Self::Greeting,
        Self::Tidy,
        Self::Updated,
        Self::Rest,
    ];
}

/// Where the act happens, in screen pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    /// Below a point of the menu bar's island: `x` is the centre, `top` the
    /// bar's bottom edge.
    Under { x: i32, top: i32 },
    /// Walking on the dock's inner rim. `left..right` is the span along the
    /// dock and `top` the rim (screen y on a bottom dock; the screen x of its
    /// inner side on a left or right one, where the crab walks up the wall).
    Along {
        left: i32,
        right: i32,
        top: i32,
        edge: DockEdge,
    },
    /// Walking inside the menu bar, smaller: `left..right` is free room in
    /// it and `top..bottom` the bar.
    Bar {
        left: i32,
        right: i32,
        top: i32,
        bottom: i32,
    },
}

/// The act is choreographed upright, in a "scene" `width` long and `height`
/// tall with the rim at the bottom; on a side dock the window holds it
/// turned a quarter (a pure rotation, so the sprites are never mirrored).
#[derive(Clone, Copy)]
struct Turn {
    edge: DockEdge,
    width: f32,
    height: f32,
}

impl Turn {
    /// Scene point of a point in the window.
    fn to_scene(self, x: f32, y: f32) -> (f32, f32) {
        match self.edge {
            DockEdge::Bottom => (x, y),
            // Head toward the screen's inside: right on a left dock...
            DockEdge::Left => (y, self.height - x),
            // ...left on a right dock, walking from the bottom up.
            DockEdge::Right => (self.width - y, x),
        }
    }

    /// The scene's transform into the window (row vectors, as Composition).
    fn matrix(self) -> Option<Matrix4x4> {
        let (m11, m12, m21, m22, m41, m42) = match self.edge {
            DockEdge::Bottom => return None,
            DockEdge::Left => (0.0, 1.0, -1.0, 0.0, self.height, 0.0),
            DockEdge::Right => (0.0, -1.0, 1.0, 0.0, 0.0, self.width),
        };
        Some(Matrix4x4 {
            M11: m11,
            M12: m12,
            M21: m21,
            M22: m22,
            M33: 1.0,
            M41: m41,
            M42: m42,
            M44: 1.0,
            ..Matrix4x4::default()
        })
    }
}

/// One act, in seconds and cells, independent of the screen.
struct Script {
    seconds: f32,
    /// (time, x) of the crab's left edge, in pixels from the window's left.
    path: Vec<(f32, f32)>,
    /// (start, height in cells) of each hop, 0.45 s long.
    hops: Vec<(f32, f32)>,
    /// Trembling, from..to.
    shake: Option<(f32, f32)>,
    /// From each time on, this face.
    faces: Vec<(f32, Face)>,
    /// Intervals in which the legs step.
    walking: Vec<(f32, f32)>,
    /// The emote and when it shows.
    emote: Option<(Emote, f32, f32)>,
}

const POP: f32 = 0.28;
const STEP_FPS: f32 = 8.0;
const HOP: f32 = 0.45;

impl Script {
    fn new(act: Act, width: f32, crab: f32) -> Self {
        // Under the island the crab stands still, centred.
        let centre = (width - crab) / 2.0;
        match act {
            Act::Fresh => Self {
                seconds: 3.0,
                path: vec![(0.0, centre)],
                hops: vec![(0.35, 5.0), (0.85, 4.0), (1.55, 6.0)],
                shake: None,
                faces: vec![(0.0, Face::Happy), (1.5, Face::Love)],
                walking: Vec::new(),
                emote: Some((Emote::Heart, 1.5, 2.65)),
            },
            Act::Nervous => Self {
                seconds: 2.8,
                path: vec![(0.0, centre)],
                hops: Vec::new(),
                shake: Some((0.35, 2.2)),
                faces: vec![(0.0, Face::Neutral), (0.35, Face::Sad)],
                walking: Vec::new(),
                emote: Some((Emote::Drop, 0.4, 2.4)),
            },
            Act::Exhausted => Self {
                seconds: 3.6,
                path: vec![(0.0, centre)],
                hops: vec![(0.3, 2.0)],
                shake: None,
                faces: vec![(0.0, Face::Sad), (1.0, Face::Sleep)],
                walking: Vec::new(),
                emote: Some((Emote::Sleep, 1.1, 3.25)),
            },
            // Scurries in from the left, stops halfway for a happy hop, and
            // runs off to the right.
            Act::Charging => {
                let middle = width * 0.55 - crab / 2.0;
                Self {
                    seconds: 4.6,
                    path: vec![
                        (0.0, 0.0),
                        (1.9, middle),
                        (2.9, middle),
                        (4.6, width - crab),
                    ],
                    hops: vec![(2.0, 6.0), (3.0, 3.0)],
                    shake: None,
                    faces: vec![(0.0, Face::Happy), (2.0, Face::Love), (2.9, Face::Happy)],
                    walking: vec![(0.0, 1.9), (2.9, 4.6)],
                    emote: Some((Emote::Heart, 2.05, 3.0)),
                }
            }
            Act::Unplugged => Self {
                seconds: 3.2,
                path: vec![(0.0, centre)],
                hops: vec![(0.4, 2.0)],
                shake: None,
                faces: vec![(0.0, Face::Neutral), (0.8, Face::Sad), (2.0, Face::Neutral)],
                walking: Vec::new(),
                emote: Some((Emote::Drop, 0.85, 2.2)),
            },
            // Trembles under the battery, a drop of sweat.
            Act::BatteryLow => Self {
                seconds: 2.6,
                path: vec![(0.0, centre)],
                hops: Vec::new(),
                shake: Some((0.35, 2.0)),
                faces: vec![(0.0, Face::Neutral), (0.3, Face::Sad)],
                walking: Vec::new(),
                emote: Some((Emote::Drop, 0.4, 2.2)),
            },
            // Two happy hops under the battery, then a heart.
            Act::BatteryFull => Self {
                seconds: 2.6,
                path: vec![(0.0, centre)],
                hops: vec![(0.3, 4.0), (0.8, 5.0)],
                shake: None,
                faces: vec![(0.0, Face::Happy), (1.25, Face::Love)],
                walking: Vec::new(),
                emote: Some((Emote::Heart, 1.3, 2.3)),
            },
            // Under the network icon: a small start, sad, a drop.
            Act::Offline => Self {
                seconds: 3.0,
                path: vec![(0.0, centre)],
                hops: vec![(0.35, 2.0)],
                shake: None,
                faces: vec![(0.0, Face::Neutral), (0.7, Face::Sad), (2.3, Face::Neutral)],
                walking: Vec::new(),
                emote: Some((Emote::Drop, 0.75, 2.1)),
            },
            // Relief: two hops, happy.
            Act::Online => Self {
                seconds: 2.4,
                path: vec![(0.0, centre)],
                hops: vec![(0.3, 4.0), (0.8, 3.0)],
                shake: None,
                faces: vec![(0.0, Face::Happy)],
                walking: Vec::new(),
                emote: Some((Emote::Heart, 1.0, 2.0)),
            },
            // Walks in from the left, stops in the middle to wave with two
            // hops and a heart, and walks on out to the right.
            Act::Greeting => {
                let middle = width * 0.45 - crab / 2.0;
                Self {
                    seconds: 5.0,
                    path: vec![
                        (0.0, 0.0),
                        (1.8, middle),
                        (3.2, middle),
                        (5.0, width - crab),
                    ],
                    hops: vec![(1.9, 4.0), (2.45, 4.0)],
                    shake: None,
                    faces: vec![(0.0, Face::Happy), (1.9, Face::Love), (3.2, Face::Happy)],
                    walking: vec![(0.0, 1.8), (3.2, 5.0)],
                    emote: Some((Emote::Heart, 2.0, 3.1)),
                }
            }
            // On the recycle bin: one proud hop and a heart.
            Act::Tidy => Self {
                seconds: 2.4,
                path: vec![(0.0, centre)],
                hops: vec![(0.3, 5.0)],
                shake: None,
                faces: vec![(0.0, Face::Happy), (0.8, Face::Love)],
                walking: Vec::new(),
                emote: Some((Emote::Heart, 0.85, 2.0)),
            },
            // Three hops, higher each time, in the middle of the dock.
            Act::Updated => Self {
                seconds: 3.2,
                path: vec![(0.0, centre)],
                hops: vec![(0.3, 5.0), (0.75, 6.0), (1.25, 7.0)],
                shake: None,
                faces: vec![(0.0, Face::Happy), (1.8, Face::Love)],
                walking: Vec::new(),
                emote: Some((Emote::Heart, 1.8, 2.9)),
            },
            // Walks in slowly from the right, yawns and dozes off: a hint
            // to rest too.
            Act::Rest => {
                let rest = width * 0.55 - crab / 2.0;
                Self {
                    seconds: 5.0,
                    path: vec![(0.0, width - crab), (2.4, rest), (5.0, rest)],
                    hops: Vec::new(),
                    shake: None,
                    faces: vec![(0.0, Face::Neutral), (2.5, Face::Sleep)],
                    walking: vec![(0.0, 2.4)],
                    emote: Some((Emote::Sleep, 2.7, 4.7)),
                }
            }
            // Shuffles in slowly from the right, stops and falls asleep.
            Act::Sleepy => {
                let rest = width * 0.62 - crab / 2.0;
                Self {
                    seconds: 5.4,
                    path: vec![(0.0, width - crab), (2.6, rest), (5.4, rest)],
                    hops: Vec::new(),
                    shake: None,
                    faces: vec![(0.0, Face::Neutral), (2.7, Face::Sleep)],
                    walking: vec![(0.0, 2.6)],
                    emote: Some((Emote::Sleep, 2.9, 5.1)),
                }
            }
        }
    }

    /// The crab's left edge at `t`.
    fn x_at(&self, t: f32) -> f32 {
        let Some(first) = self.path.first() else {
            return 0.0;
        };
        let mut previous = *first;
        for &(time, x) in &self.path {
            if t <= time {
                let span = (time - previous.0).max(f32::EPSILON);
                let progress = ((t - previous.0) / span).clamp(0.0, 1.0);
                return previous.1 + (x - previous.1) * progress;
            }
            previous = (time, x);
        }
        previous.1
    }

    fn face_at(&self, t: f32) -> Face {
        self.faces
            .iter()
            .rev()
            .find(|(from, _)| t >= *from)
            .map_or(Face::Neutral, |(_, face)| *face)
    }

    fn gait_at(&self, t: f32) -> Gait {
        match self.walking.iter().find(|(from, to)| t >= *from && t < *to) {
            Some((from, _)) if ((t - from) * STEP_FPS) as u32 % 2 == 1 => Gait::Step,
            Some(_) => Gait::Stride,
            None => Gait::Still,
        }
    }
}

/* ---------------------------------------------------------------- Mascot */

pub struct Mascot {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    reaction: ContainerVisual,
    poke_heart: SpriteVisual,
    script: Script,
    started: Instant,
    /// The window's top-left corner on screen, and the crab's size.
    origin: POINT,
    /// How the upright scene sits in the window.
    turn: Turn,
    crab: (f32, f32),
    crab_top: f32,
    cell: f32,
    last_poke: Option<Instant>,
}

impl Mascot {
    /// `character` plays `act` at `place`. `scale` is the monitor's (1.0 at
    /// 100 %).
    pub fn play(
        gfx: &Gfx,
        character: Character,
        act: Act,
        place: Place,
        scale: f32,
    ) -> Option<Self> {
        match Self::build(gfx, character, act, place, scale) {
            Ok(mascot) => Some(mascot),
            Err(error) => {
                muelle_shell::log::line(&format!("mascota: {error:#}"));
                None
            }
        }
    }

    fn build(gfx: &Gfx, character: Character, act: Act, place: Place, scale: f32) -> Result<Self> {
        let placement::Geometry {
            rect,
            turn,
            crab,
            crab_top,
            cell,
            ..
        } = placement::Geometry::new(character, place, scale);
        let script = Script::new(act, turn.width, crab.0);

        let hwnd = create_window(rect, None)?;
        let built = || -> Result<(DesktopWindowTarget, ContainerVisual, SpriteVisual)> {
            // SAFETY: `hwnd` is the live window created above.
            let target = unsafe {
                gfx.compositor
                    .cast::<ICompositorDesktopInterop>()?
                    .CreateDesktopWindowTarget(hwnd, true)?
            };
            let (root, reaction, poke_heart) =
                choreograph(gfx, character, &script, crab, crab_top, cell)?;
            if let Some(matrix) = turn.matrix() {
                root.SetTransformMatrix(matrix)?;
            }
            target.SetRoot(&root)?;
            Ok((target, reaction, poke_heart))
        };
        let (target, reaction, poke_heart) = match built() {
            Ok(parts) => parts,
            Err(error) => {
                // SAFETY: Our own window, created above.
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(error);
            }
        };
        // SAFETY: Our own window; shown without taking the focus.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        Ok(Self {
            hwnd,
            _target: target,
            reaction,
            poke_heart,
            script,
            started: Instant::now(),
            origin: POINT {
                x: rect.left,
                y: rect.top,
            },
            turn,
            crab,
            crab_top,
            cell,
            last_poke: None,
        })
    }

    /// `true` once the act is over and the crab can go.
    pub fn finished(&self) -> bool {
        self.started.elapsed() >= Duration::from_secs_f32(self.script.seconds)
    }

    /// The pointer at `point`: if it is on the crab, a hop and a heart.
    pub fn poke(&mut self, gfx: &Gfx, point: POINT) {
        let t = self.started.elapsed().as_secs_f32();
        // Not while popping in or out.
        if t < POP || t > self.script.seconds - POP {
            return;
        }
        if self
            .last_poke
            .is_some_and(|last| last.elapsed() < Duration::from_millis(900))
        {
            return;
        }
        // Compared in the upright scene, whichever way the window holds it.
        let left = self.script.x_at(t);
        let top = self.crab_top;
        let (x, y) = self.turn.to_scene(
            (point.x - self.origin.x) as f32,
            (point.y - self.origin.y) as f32,
        );
        if x < left
            || x >= left + self.crab.0
            || y < top - 3.0 * self.cell
            || y >= top + self.crab.1
        {
            return;
        }
        self.last_poke = Some(Instant::now());
        let _ = react(
            gfx,
            &self.reaction,
            &self.poke_heart,
            self.cell,
            self.crab_top,
        );
    }
}

impl Drop for Mascot {
    fn drop(&mut self) {
        // SAFETY: Our own window, destroyed once.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// The visual tree and its animations:
///
/// root → path (slides along the act's path)
///          ├ hop (hops, trembles, pops in and out)
///          │   └ reaction (pointer squash and stretch)
///          │       └ one sprite per face and leg pose, switched on and off
///          ├ emote (rises and fades)
///          └ poke heart (only on a poke)
fn choreograph(
    gfx: &Gfx,
    character: Character,
    script: &Script,
    crab: (f32, f32),
    crab_top: f32,
    cell: f32,
) -> Result<(ContainerVisual, ContainerVisual, SpriteVisual)> {
    let c = &gfx.compositor;
    let seconds = script.seconds;
    let duration = TimeSpan {
        Duration: (seconds as f64 * 1e7) as i64,
    };
    let at = |t: f32| (t / seconds).clamp(0.0, 1.0);
    let linear: CompositionEasingFunction = c.CreateLinearEasingFunction()?.cast()?;
    let out: CompositionEasingFunction = c
        .CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.9), Vector2::new(0.3, 1.0))?
        .cast()?;
    let cell_px = cell as u32;

    let root = c.CreateContainerVisual()?;
    root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
    let path = c.CreateContainerVisual()?;
    path.SetSize(Vector2::new(crab.0, crab_top + crab.1))?;
    root.Children()?.InsertAtTop(&path)?;

    // The walk: the left edge along the path, linear between its points.
    let slide = c.CreateVector3KeyFrameAnimation()?;
    slide.SetDuration(duration)?;
    for &(time, x) in &script.path {
        slide.InsertKeyFrameWithEasingFunction(at(time), Vector3::new(x, 0.0, 0.0), &linear)?;
    }
    if script.path.len() == 1 {
        path.SetOffset(Vector3::new(script.path[0].1, 0.0, 0.0))?;
    } else {
        path.StartAnimation(h!("Offset"), &slide)?;
    }

    // Hops, trembling, and the pop in and out (scale from the feet).
    let hop = c.CreateContainerVisual()?;
    hop.SetSize(Vector2::new(crab.0, crab.1))?;
    hop.SetOffset(Vector3::new(0.0, crab_top, 0.0))?;
    hop.SetCenterPoint(Vector3::new(crab.0 / 2.0, crab.1, 0.0))?;
    path.Children()?.InsertAtTop(&hop)?;

    let lift = c.CreateVector3KeyFrameAnimation()?;
    lift.SetDuration(duration)?;
    lift.InsertKeyFrame(0.0, Vector3::new(0.0, crab_top, 0.0))?;
    for &(start, height) in &script.hops {
        let up = Vector3::new(0.0, crab_top - height * cell, 0.0);
        let down = Vector3::new(0.0, crab_top, 0.0);
        lift.InsertKeyFrameWithEasingFunction(at(start), down, &linear)?;
        lift.InsertKeyFrameWithEasingFunction(at(start + HOP * 0.45), up, &out)?;
        lift.InsertKeyFrameWithEasingFunction(at(start + HOP), down, &linear)?;
    }
    if let Some((from, to)) = script.shake {
        // A cell either way, twelve times a second.
        let mut t = from;
        let mut side = 1.0;
        lift.InsertKeyFrameWithEasingFunction(at(from), Vector3::new(0.0, crab_top, 0.0), &linear)?;
        while t < to {
            t += 1.0 / 12.0;
            lift.InsertKeyFrameWithEasingFunction(
                at(t),
                Vector3::new(side * cell * 0.5, crab_top, 0.0),
                &linear,
            )?;
            side = -side;
        }
        lift.InsertKeyFrameWithEasingFunction(
            at(t + 0.05),
            Vector3::new(0.0, crab_top, 0.0),
            &linear,
        )?;
    }
    lift.InsertKeyFrame(1.0, Vector3::new(0.0, crab_top, 0.0))?;
    hop.StartAnimation(h!("Offset"), &lift)?;

    let pop = c.CreateVector3KeyFrameAnimation()?;
    pop.SetDuration(duration)?;
    pop.InsertKeyFrame(0.0, Vector3::new(0.0, 0.0, 1.0))?;
    pop.InsertKeyFrameWithEasingFunction(at(POP * 0.7), Vector3::new(1.15, 1.15, 1.0), &out)?;
    pop.InsertKeyFrameWithEasingFunction(at(POP), Vector3::new(1.0, 1.0, 1.0), &linear)?;
    pop.InsertKeyFrameWithEasingFunction(at(seconds - POP), Vector3::new(1.0, 1.0, 1.0), &linear)?;
    pop.InsertKeyFrameWithEasingFunction(at(seconds), Vector3::new(0.0, 0.0, 1.0), &linear)?;
    hop.StartAnimation(h!("Scale"), &pop)?;

    // Faces and steps: every pose the act uses is a sprite, shown only
    // while it is current. Sampled at the step rate, cut, not faded.
    let mut poses: Vec<(Face, Gait)> = Vec::new();
    let samples = (seconds * STEP_FPS).ceil() as u32 + 1;
    let timeline: Vec<(f32, (Face, Gait))> = (0..samples)
        .map(|index| {
            let t = (index as f32 / STEP_FPS).min(seconds);
            (t, (script.face_at(t), script.gait_at(t)))
        })
        .collect();
    for (_, pose) in &timeline {
        if !poses.contains(pose) {
            poses.push(*pose);
        }
    }
    // Pointer reactions have their own transform, so they cannot replace the
    // act's entry/exit Scale animation or leave the mascot visible at the end.
    let reaction = c.CreateContainerVisual()?;
    reaction.SetSize(Vector2::new(crab.0, crab.1))?;
    reaction.SetCenterPoint(Vector3::new(crab.0 / 2.0, crab.1, 0.0))?;
    hop.Children()?.InsertAtTop(&reaction)?;
    // Turned to look the way it walks: mirrored about its middle.
    let facing = c.CreateContainerVisual()?;
    facing.SetSize(Vector2::new(crab.0, crab.1))?;
    facing.SetCenterPoint(Vector3::new(crab.0 / 2.0, 0.0, 0.0))?;
    reaction.Children()?.InsertAtTop(&facing)?;
    let turns: Vec<(f32, bool)> = script
        .path
        .windows(2)
        .filter(|leg| (leg[1].1 - leg[0].1).abs() > 0.5)
        .map(|leg| (leg[0].0, mirrored(character, leg[1].1 > leg[0].1)))
        .collect();
    if let Some(&(_, first)) = turns.first() {
        let scale = |flip: bool| Vector3::new(if flip { -1.0 } else { 1.0 }, 1.0, 1.0);
        let turn = c.CreateVector3KeyFrameAnimation()?;
        turn.SetDuration(duration)?;
        turn.InsertKeyFrame(0.0, scale(first))?;
        let mut current = first;
        for &(time, flip) in &turns {
            if flip != current {
                turn.InsertKeyFrameWithEasingFunction(
                    (at(time) - 0.0005).max(0.0),
                    scale(current),
                    &linear,
                )?;
                turn.InsertKeyFrameWithEasingFunction(at(time), scale(flip), &linear)?;
                current = flip;
            }
        }
        turn.InsertKeyFrameWithEasingFunction(1.0, scale(current), &linear)?;
        facing.StartAnimation(h!("Scale"), &turn)?;
    }
    let poses_layer = facing.Children()?;
    for pose in &poses {
        let sprite = sprite(gfx, &pose_image(character, pose.0, pose.1, cell_px))?;
        poses_layer.InsertAtTop(&sprite)?;
        let shown = c.CreateScalarKeyFrameAnimation()?;
        shown.SetDuration(duration)?;
        let mut current = timeline.first().map(|(_, first)| first == pose);
        shown.InsertKeyFrame(0.0, if current == Some(true) { 1.0 } else { 0.0 })?;
        for (t, at_pose) in &timeline {
            let visible = at_pose == pose;
            if Some(visible) != current {
                let value = if visible { 1.0 } else { 0.0 };
                shown.InsertKeyFrameWithEasingFunction(
                    (at(*t) - 0.0005).max(0.0),
                    if visible { 0.0 } else { 1.0 },
                    &linear,
                )?;
                shown.InsertKeyFrameWithEasingFunction(at(*t), value, &linear)?;
                current = Some(visible);
            }
        }
        sprite.StartAnimation(h!("Opacity"), &shown)?;
    }

    // The emote rises from above the head and fades.
    if let Some((emote, from, to)) = script.emote {
        let sprite = sprite(gfx, &emote_image(emote, cell_px))?;
        let size = sprite.Size()?;
        let x = (crab.0 - size.X) / 2.0
            + if emote == Emote::Sleep {
                4.0 * cell
            } else {
                0.0
            };
        let start = crab_top - size.Y - cell;
        sprite.SetOffset(Vector3::new(x, start, 0.0))?;
        path.Children()?.InsertAtTop(&sprite)?;
        let rise = c.CreateVector3KeyFrameAnimation()?;
        rise.SetDuration(duration)?;
        rise.InsertKeyFrame(0.0, Vector3::new(x, start, 0.0))?;
        rise.InsertKeyFrameWithEasingFunction(at(from), Vector3::new(x, start, 0.0), &linear)?;
        rise.InsertKeyFrameWithEasingFunction(
            at(to),
            Vector3::new(x, start - 5.0 * cell, 0.0),
            &out,
        )?;
        rise.InsertKeyFrame(1.0, Vector3::new(x, start - 5.0 * cell, 0.0))?;
        sprite.StartAnimation(h!("Offset"), &rise)?;
        let fade = c.CreateScalarKeyFrameAnimation()?;
        fade.SetDuration(duration)?;
        fade.InsertKeyFrame(0.0, 0.0)?;
        fade.InsertKeyFrameWithEasingFunction(at(from), 0.0, &linear)?;
        fade.InsertKeyFrameWithEasingFunction(at(from + 0.15), 1.0, &linear)?;
        fade.InsertKeyFrameWithEasingFunction(at(to - 0.3), 1.0, &linear)?;
        fade.InsertKeyFrameWithEasingFunction(at(to), 0.0, &linear)?;
        fade.InsertKeyFrame(1.0, 0.0)?;
        sprite.StartAnimation(h!("Opacity"), &fade)?;
    }

    let poke_heart = sprite(gfx, &emote_image(Emote::Heart, cell_px))?;
    poke_heart.SetOpacity(0.0)?;
    path.Children()?.InsertAtTop(&poke_heart)?;
    Ok((root, reaction, poke_heart))
}

/// A poke: a quick hop and a heart above the head.
fn react(
    gfx: &Gfx,
    reaction: &ContainerVisual,
    heart: &SpriteVisual,
    cell: f32,
    crab_top: f32,
) -> Result<()> {
    let c = &gfx.compositor;
    let duration = TimeSpan {
        Duration: 6_500_000,
    };
    // The hop container's own animation keeps running; this one adds a
    // short squash and stretch on top, through the scale.
    let squash = c.CreateVector3KeyFrameAnimation()?;
    squash.SetDuration(TimeSpan {
        Duration: 3_500_000,
    })?;
    squash.InsertKeyFrame(0.0, Vector3::new(1.0, 1.0, 1.0))?;
    squash.InsertKeyFrame(0.25, Vector3::new(1.12, 0.86, 1.0))?;
    squash.InsertKeyFrame(0.6, Vector3::new(0.92, 1.12, 1.0))?;
    squash.InsertKeyFrame(1.0, Vector3::new(1.0, 1.0, 1.0))?;
    reaction.StartAnimation(h!("Scale"), &squash)?;

    let size = heart.Size()?;
    let hop_size = reaction.Size()?;
    let x = (hop_size.X - size.X) / 2.0;
    let start = crab_top - size.Y - cell;
    let rise = c.CreateVector3KeyFrameAnimation()?;
    rise.SetDuration(duration)?;
    rise.InsertKeyFrame(0.0, Vector3::new(x, start, 0.0))?;
    rise.InsertKeyFrame(1.0, Vector3::new(x, start - 6.0 * cell, 0.0))?;
    heart.StartAnimation(h!("Offset"), &rise)?;
    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.SetDuration(duration)?;
    fade.InsertKeyFrame(0.0, 1.0)?;
    fade.InsertKeyFrame(0.65, 1.0)?;
    fade.InsertKeyFrame(1.0, 0.0)?;
    heart.StartAnimation(h!("Opacity"), &fade)?;
    Ok(())
}

/// A sprite showing `image` at its exact size, never smoothed.
fn sprite(gfx: &Gfx, image: &IconImage) -> Result<SpriteVisual> {
    let c = &gfx.compositor;
    let brush = c.CreateSurfaceBrushWithSurface(&gfx.image_surface(image)?)?;
    brush.SetStretch(CompositionStretch::None)?;
    brush.SetBitmapInterpolationMode(
        windows::UI::Composition::CompositionBitmapInterpolationMode::NearestNeighbor,
    )?;
    let sprite = c.CreateSpriteVisual()?;
    sprite.SetBrush(&brush)?;
    sprite.SetSize(Vector2::new(image.width as f32, image.height as f32))?;
    let _: &Visual = &sprite.cast()?;
    Ok(sprite)
}

/// `owner`, when given, keeps the window above it (the menu bar, which
/// raises itself whenever it redraws).
fn create_window(rect: RECT, owner: Option<HWND>) -> Result<HWND> {
    static CLASS: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    let class = w!("MuelleMascot");
    // SAFETY: The class is registered once; the window is destroyed by
    // `Mascot::drop`, or by the caller if building the act fails.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        CLASS.get_or_init(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(mascot_proc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
        });
        // Click-through: the crab never takes a click from what is under it.
        Ok(CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            class,
            &HSTRING::new(),
            WS_POPUP,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            owner,
            None,
            Some(instance.into()),
            None,
        )?)
    }
}

unsafe extern "system" fn mascot_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Default handling for our own window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_should_be_rectangular_and_faces_inside_the_body() {
        for row in BODY.iter().chain(LEGS.iter().flatten()) {
            assert!(row.len() <= WIDTH + 1, "{row}");
        }
        for face in Face::ALL {
            for &(row, column, _) in face.marks() {
                assert!(row < BODY.len() && column < WIDTH, "{face:?}");
                assert_ne!(BODY[row].as_bytes()[column], b'.', "{face:?} off the body");
            }
        }
    }

    #[test]
    fn pets_are_symmetric_and_their_faces_stay_on_their_faces() {
        for (name, pet) in [("capybara", &CAPYBARA), ("olga", &OLGA)] {
            for half in pet.half {
                // Exactly the left half (columns 0 to 11 of 0 to 23), or a
                // whole row.
                assert!(
                    half.len() == PET_MIRROR.div_ceil(2) || half.len() >= PET_WIDTH,
                    "{name}: {half}"
                );
            }
            for face in Face::ALL {
                let bare = pet.body(face, Gait::Still);
                assert!(bare.iter().all(|row| row.len() == bare[0].len()), "{name}");
                for (row, column, cell) in pet.marks(face) {
                    assert!(color(cell).is_some(), "{name} {face:?}");
                    // On fur, never on the outline or outside it.
                    assert!(
                        !matches!(bare[row][column], b'.' | b'k' | b'q'),
                        "{name} {face:?} at {row},{column}"
                    );
                }
                for gait in [Gait::Still, Gait::Stride, Gait::Step] {
                    let grid = pet.grid(face, gait);
                    assert!(
                        grid.iter()
                            .flatten()
                            .all(|&cell| cell == b'.' || color(cell).is_some()),
                        "{name}"
                    );
                }
                // Mid-step, something moves: a paw or a hand.
                let changed = bare
                    .iter()
                    .flatten()
                    .zip(pet.body(face, Gait::Step).iter().flatten())
                    .filter(|(a, b)| a != b)
                    .count();
                assert!(changed > 0, "{name} {face:?}");
            }
        }
    }

    #[test]
    fn every_act_stays_in_its_scene_and_shows_its_emote_in_time() {
        for act in Act::ALL {
            let script = Script::new(act, 1000.0, 44.0);
            assert!(script.seconds > 0.0, "{act:?}");
            for &(time, x) in &script.path {
                assert!((0.0..=script.seconds).contains(&time), "{act:?}");
                assert!((0.0..=1000.0 - 44.0).contains(&x), "{act:?}");
            }
            for &(start, _) in &script.hops {
                assert!(start + HOP <= script.seconds, "{act:?}");
            }
            if let Some((_, from, to)) = script.emote {
                assert!(from < to && to <= script.seconds, "{act:?}");
            }
        }
    }

    #[test]
    fn script_should_place_the_crab_along_its_path() {
        let script = Script::new(Act::Charging, 1000.0, 44.0);
        assert_eq!(script.x_at(0.0), 0.0);
        assert!((script.x_at(script.seconds) - (1000.0 - 44.0)).abs() < 0.01);
        assert_eq!(script.face_at(2.5), Face::Love);
        assert_eq!(
            script.gait_at(2.5),
            Gait::Still,
            "it stands still while hopping"
        );
    }

    #[test]
    #[ignore = "Requires Windows desktop composition"]
    fn compositor_accepts_every_act_and_the_independent_pointer_reaction() -> Result<()> {
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        // SAFETY: The test owns the dispatcher for this thread.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        for act in Act::ALL {
            for character in [Character::Crab, Character::Capybara, Character::Olga] {
                let script = Script::new(act, 800.0, 44.0);
                let (_root, reaction, heart) =
                    choreograph(&gfx, character, &script, (44.0, 30.0), 28.0, 2.0)?;
                react(&gfx, &reaction, &heart, 2.0, 28.0)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod turn_tests {
    use super::*;

    /// The scene's rim (bottom) lands on the dock side of the window, and
    /// `to_scene` undoes the window transform.
    #[test]
    fn a_turned_scene_stands_on_the_dock_and_maps_back() {
        for edge in [DockEdge::Left, DockEdge::Right] {
            let turn = Turn {
                edge,
                width: 600.0,
                height: 80.0,
            };
            let m = turn.matrix().unwrap_or_default();
            let to_window =
                |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M41, x * m.M12 + y * m.M22 + m.M42);
            // Feet (scene bottom) at the dock: left side of a left dock's
            // window, right side of a right dock's.
            let (feet_x, _) = to_window(300.0, 80.0);
            assert_eq!(feet_x, if edge == DockEdge::Left { 0.0 } else { 80.0 });
            for (x, y) in [(0.0, 0.0), (123.0, 40.0), (600.0, 80.0)] {
                let (wx, wy) = to_window(x, y);
                let (sx, sy) = turn.to_scene(wx, wy);
                assert!((sx - x).abs() < 1e-3 && (sy - y).abs() < 1e-3, "{edge:?}");
            }
        }
    }
}
