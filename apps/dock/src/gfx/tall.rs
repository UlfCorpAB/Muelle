//! The numerals of the clock's tall style: more than twice as tall as they are
//! wide, and drawn with one stroke that is equally thick everywhere. Measures
//! are parts of their height.
use super::{Box, D2D1_CAP_STYLE_FLAT, D2D1_COMBINE_MODE_INTERSECT, FAR, Path, Shapes, area};
use crate::gfx::*;
use windows::Win32::Graphics::Direct2D::ID2D1Geometry;

const STROKE: f32 = 0.1235;
const WIDE: f32 = 0.3614;
const DOT: f32 = STROKE * 1.05;
pub const SPACE: f32 = 0.053;
/// Where the dots of the colon are: farther from the middle than in numerals of
/// the usual height, and as far from each other for their size.
const DOTS: [f32; 2] = [0.30, 0.70];
/// How far the round ones reach past the flat ones, up and down.
const OVER: f32 = 0.006;
/// Where the open ends of the round ones are, from the nearer end.
const END: f32 = 0.285;
/// How round the corners are, outside and inside, of an `EM`.
const SOFT: (f32, f32) = (12.0, 5.0);

/// The middle of the stroke at the left, at the right and between them, and at
/// the top and the bottom of round numerals.
const LEFT: f32 = STROKE / 2.0;
const RIGHT: f32 = WIDE - LEFT;
const MIDDLE: f32 = WIDE / 2.0;
const TOP: f32 = LEFT - OVER;
const BOTTOM: f32 = 1.0 - TOP;
/// How deep an arch is, and how square.
const ARCH: f32 = (MIDDLE - LEFT) * 1.16;
const SQUARE: f32 = 0.60;

#[must_use]
pub const fn width(sign: char) -> f32 {
    match sign {
        ':' => DOT,
        '1' => 0.241,
        '4' => 0.385,
        '7' => 0.350,
        _ => WIDE,
    }
}

impl Path {
    /// An arch that stands on both sides: from where the path is, over `top`, to
    /// as low at `to`.
    fn arch(self, from: f32, to: f32, top: f32, foot: f32) -> Self {
        let middle = (from + to) / 2.0;
        self.bend((from, top), (middle, top), SQUARE, SQUARE).bend(
            (to, top),
            (to, foot),
            SQUARE,
            SQUARE,
        )
    }
}

/// A closed ring with straight sides.
fn ring(at: &Box) -> Path {
    let (up, down) = (at.top + ARCH, at.bottom - ARCH);
    Path::from((at.left, up))
        .arch(at.left, at.right, at.top, up)
        .line((at.right, down))
        .arch(at.right, at.left, at.bottom, down)
        .line((at.left, up))
}

impl Shapes {
    fn stroked(&self, paths: &[Path]) -> Result<ID2D1Geometry> {
        self.drawn(paths, (STROKE, STROKE), D2D1_CAP_STYLE_FLAT)
    }

    pub(super) fn tall(&self, sign: char) -> Result<ID2D1Geometry> {
        let shape = match sign {
            '0' => self.stroked(&[ring(&area(LEFT, TOP, RIGHT, BOTTOM))])?,
            '1' => self.paths(&[one()])?,
            '2' => self.tall_two()?,
            '3' => self.stroked(&three())?,
            '4' => self.paths(&four())?,
            '5' => self.tall_five()?,
            '6' => self.stroked(&[six()])?,
            '9' => self.upside_down(&self.stroked(&[six()])?, WIDE)?,
            '7' => self.paths(&[seven()])?,
            '8' => {
                let waist = 0.474;
                self.stroked(&[
                    ring(&area(LEFT + 0.010, TOP, RIGHT - 0.010, waist)),
                    ring(&area(LEFT, waist, RIGHT, BOTTOM)),
                ])?
            }
            _ => return self.tall_colon(),
        };
        self.soften(&shape, SOFT.0, SOFT.1)
    }

    fn tall_two(&self) -> Result<ID2D1Geometry> {
        // The side turns into the slanted stroke around the point where both would
        // meet. Along its edges that stroke goes on past the foot.
        let (side, corner, turn) = ((RIGHT, 0.262), (RIGHT, 0.448), (0.221, 0.590));
        let lean = (corner.0 - turn.0) / (turn.1 - corner.1);
        let end = 1.0 + STROKE;
        let stroke = Path::from((LEFT, END))
            .line((LEFT, TOP + ARCH))
            .arch(LEFT, RIGHT, TOP, TOP + ARCH)
            .line(side)
            .bend(corner, turn, 0.743, 0.923)
            .line((turn.0 - (end - turn.1) * lean, end));
        let page = self.paths(&[Path::block(&area(0.0, -FAR, WIDE, 1.0))])?;
        let stroke = self.combine(
            &self.stroked(&[stroke])?,
            &page,
            D2D1_COMBINE_MODE_INTERSECT,
        )?;
        let base = Path::block(&area(0.0, 1.0 - STROKE, WIDE, 1.0));
        self.join(&stroke, &self.paths(&[base])?)
    }

    fn tall_five(&self) -> Result<ID2D1Geometry> {
        let (left, top) = (0.004, 0.402);
        let foot = top + ARCH;
        let bowl = Path::from((LEFT + left, foot))
            .arch(LEFT + left, RIGHT, top, foot)
            .line((RIGHT, BOTTOM - ARCH))
            .arch(RIGHT, LEFT, BOTTOM, BOTTOM - ARCH)
            .line((LEFT, 1.0 - END));
        let corner = Path::polygon(&[
            (left, 0.0),
            (WIDE - 0.022, 0.0),
            (WIDE - 0.022, STROKE),
            (left + STROKE, STROKE),
            (left + STROKE, foot),
            (left, foot),
        ]);
        self.join(&self.paths(&[corner])?, &self.stroked(&[bowl])?)
    }

    fn tall_colon(&self) -> Result<ID2D1Geometry> {
        let dot = |middle: f32| {
            let half = DOT / 2.0;
            // As a circle has it.
            Path::oval(
                &area(0.0, middle - half, DOT, middle + half),
                0.5523,
                0.5523,
            )
        };
        self.paths(&DOTS.map(dot))
    }
}

fn one() -> Path {
    let (wide, drop) = (width('1'), 0.150);
    let stem = wide - STROKE;
    // The flag meets the top a little right of the stem's left side.
    let (peak, thick) = (stem + STROKE * 0.24, STROKE * 1.16);
    let steep = drop / peak;
    Path::polygon(&[
        (peak, 0.0),
        (wide, 0.0),
        (wide, 1.0),
        (stem, 1.0),
        (stem, drop + thick - steep * stem),
        (0.0, drop + thick),
        (0.0, drop),
    ])
}

fn three() -> [Path; 2] {
    let (waist, turn) = (0.487, (MIDDLE + 0.012, 0.487));
    let upper = Path::from((LEFT, END))
        .line((LEFT, TOP + ARCH))
        .arch(LEFT, RIGHT, TOP, TOP + ARCH)
        .line((RIGHT, waist - ARCH))
        .bend((RIGHT, waist), turn, SQUARE, SQUARE)
        .line((0.105, waist));
    let lower = Path::from(turn)
        .bend((RIGHT, waist), (RIGHT, waist + ARCH), SQUARE, SQUARE)
        .line((RIGHT, BOTTOM - ARCH))
        .arch(RIGHT, LEFT, BOTTOM, BOTTOM - ARCH)
        .line((LEFT, 1.0 - END));
    [upper, lower]
}

/// The outline of a four, and the triangle inside of it.
fn four() -> [Path; 2] {
    let wide = width('4');
    let (right, bar) = (wide - 0.052, 0.700);
    let (left, under) = (right - STROKE, bar + STROKE);
    // The slanted side, from the top down to the left end of the bar.
    let (peak, low) = (left - 0.014, bar + 0.006);
    let lean = peak / low;
    let inside = STROKE * 1.03 * 1.0_f32.hypot(lean);
    [
        Path::polygon(&[
            (peak, 0.0),
            (right, 0.0),
            (right, bar),
            (wide, bar),
            (wide, under),
            (right, under),
            (right, 1.0),
            (left, 1.0),
            (left, under),
            (0.0, under),
            (0.0, low),
        ]),
        Path::polygon(&[
            ((low - bar) * lean + inside, bar),
            (left, low - (left - inside) / lean),
            (left, bar),
        ]),
    ]
}

fn six() -> Path {
    let bowl = 0.395;
    Path::from((RIGHT, END))
        .line((RIGHT, TOP + ARCH))
        .arch(RIGHT, LEFT, TOP, TOP + ARCH)
        .line((LEFT, BOTTOM - ARCH))
        .arch(LEFT, RIGHT, BOTTOM, BOTTOM - ARCH)
        .line((RIGHT, bowl + ARCH))
        .arch(RIGHT, LEFT, bowl, bowl + ARCH)
}

fn seven() -> Path {
    let (wide, foot, thick) = (width('7'), 0.062, STROKE * 1.05);
    Path::polygon(&[
        (0.0, 0.0),
        (wide, 0.0),
        (wide, STROKE),
        (foot + thick, 1.0),
        (foot, 1.0),
        (wide - thick, STROKE),
        (0.0, STROKE),
    ])
}
