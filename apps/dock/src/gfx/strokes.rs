//! Numerals of a single line, for the styles of the lock-screen clock that
//! are drawn with a pen: tubes of light, vessels, and the stars of a
//! constellation. They live in a square of side one, down from its top left
//! corner, and are stretched into the frame they are drawn in.
use super::super::*;
use windows::Win32::Graphics::Direct2D::{ID2D1Factory, ID2D1Geometry};

type Point = (f32, f32);

/// Where a numeral goes, in pixels.
#[derive(Clone, Copy)]
pub struct Frame {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Frame {
    pub fn at(&self, (x, y): Point) -> Vector2 {
        Vector2::new(self.left + x * self.width, self.top + y * self.height)
    }
}

enum Step {
    Line(Point),
    Curve(Point, Point, Point),
}
use Step::{Curve, Line};

struct Stroke {
    from: Point,
    steps: &'static [Step],
    closed: bool,
}

const fn open(from: Point, steps: &'static [Step]) -> Stroke {
    Stroke {
        from,
        steps,
        closed: false,
    }
}

const fn closed(from: Point, steps: &'static [Step]) -> Stroke {
    Stroke {
        from,
        steps,
        closed: true,
    }
}

const ZERO: &[Stroke] = &[closed(
    (0.0, 0.28),
    &[
        Curve((0.0, 0.125), (0.224, 0.0), (0.5, 0.0)),
        Curve((0.776, 0.0), (1.0, 0.125), (1.0, 0.28)),
        Line((1.0, 0.72)),
        Curve((1.0, 0.875), (0.776, 1.0), (0.5, 1.0)),
        Curve((0.224, 1.0), (0.0, 0.875), (0.0, 0.72)),
        Line((0.0, 0.28)),
    ],
)];
const ONE: &[Stroke] = &[open((0.16, 0.21), &[Line((0.60, 0.0)), Line((0.60, 1.0))])];
const TWO: &[Stroke] = &[open(
    (0.02, 0.27),
    &[
        Curve((0.02, 0.11), (0.23, 0.0), (0.5, 0.0)),
        Curve((0.78, 0.0), (0.98, 0.12), (0.98, 0.275)),
        Curve((0.98, 0.50), (0.50, 0.66), (0.0, 1.0)),
        Line((1.0, 1.0)),
    ],
)];
const THREE: &[Stroke] = &[open(
    (0.05, 0.20),
    &[
        Curve((0.10, 0.08), (0.27, 0.0), (0.5, 0.0)),
        Curve((0.75, 0.0), (0.93, 0.10), (0.93, 0.24)),
        Curve((0.93, 0.39), (0.72, 0.47), (0.42, 0.47)),
        Curve((0.76, 0.47), (1.0, 0.56), (1.0, 0.735)),
        Curve((1.0, 0.90), (0.77, 1.0), (0.5, 1.0)),
        Curve((0.24, 1.0), (0.05, 0.92), (0.0, 0.78)),
    ],
)];
const FOUR: &[Stroke] = &[open(
    (0.74, 1.0),
    &[Line((0.74, 0.0)), Line((0.0, 0.69)), Line((1.0, 0.69))],
)];
const FIVE: &[Stroke] = &[open(
    (0.90, 0.0),
    &[
        Line((0.14, 0.0)),
        Line((0.07, 0.45)),
        Curve((0.18, 0.39), (0.33, 0.36), (0.48, 0.36)),
        Curve((0.79, 0.36), (1.0, 0.48), (1.0, 0.68)),
        Curve((1.0, 0.88), (0.79, 1.0), (0.5, 1.0)),
        Curve((0.25, 1.0), (0.07, 0.93), (0.0, 0.80)),
    ],
)];
const SIX: &[Stroke] = &[open(
    (0.90, 0.16),
    &[
        Curve((0.84, 0.06), (0.70, 0.0), (0.54, 0.0)),
        Curve((0.20, 0.0), (0.0, 0.22), (0.0, 0.60)),
        Line((0.0, 0.69)),
        Curve((0.0, 0.87), (0.22, 1.0), (0.5, 1.0)),
        Curve((0.78, 1.0), (1.0, 0.87), (1.0, 0.69)),
        Curve((1.0, 0.51), (0.78, 0.385), (0.5, 0.385)),
        Curve((0.22, 0.385), (0.0, 0.51), (0.0, 0.69)),
    ],
)];
const SEVEN: &[Stroke] = &[open((0.0, 0.0), &[Line((1.0, 0.0)), Line((0.36, 1.0))])];
const EIGHT: &[Stroke] = &[
    closed(
        (0.07, 0.235),
        &[
            Curve((0.07, 0.105), (0.263, 0.0), (0.5, 0.0)),
            Curve((0.737, 0.0), (0.93, 0.105), (0.93, 0.235)),
            Curve((0.93, 0.365), (0.737, 0.47), (0.5, 0.47)),
            Curve((0.263, 0.47), (0.07, 0.365), (0.07, 0.235)),
        ],
    ),
    closed(
        (0.0, 0.735),
        &[
            Curve((0.0, 0.589), (0.224, 0.47), (0.5, 0.47)),
            Curve((0.776, 0.47), (1.0, 0.589), (1.0, 0.735)),
            Curve((1.0, 0.881), (0.776, 1.0), (0.5, 1.0)),
            Curve((0.224, 1.0), (0.0, 0.881), (0.0, 0.735)),
        ],
    ),
];

/// Where the two dots of a colon are, as parts of its height.
pub const DOTS: [f32; 2] = [0.29, 0.71];

/// The line of a digit; a colon has none.
pub fn line(factory: &ID2D1Factory, sign: char, frame: Frame) -> Result<ID2D1Geometry> {
    let strokes = match sign {
        '0' => ZERO,
        '1' => ONE,
        '2' => TWO,
        '3' => THREE,
        '4' => FOUR,
        '5' => FIVE,
        // A nine is a six on its head.
        '6' | '9' => SIX,
        '7' => SEVEN,
        '8' => EIGHT,
        _ => &[],
    };
    let at = |(x, y): Point| {
        frame.at(if sign == '9' {
            (1.0 - x, 1.0 - y)
        } else {
            (x, y)
        })
    };
    // SAFETY: The segments live through the calls, and the sink is closed
    // before the shape is used.
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        for stroke in strokes {
            sink.BeginFigure(at(stroke.from), D2D1_FIGURE_BEGIN_HOLLOW);
            for step in stroke.steps {
                match step {
                    Line(to) => sink.AddLine(at(*to)),
                    Curve(one, two, to) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: at(*one),
                        point2: at(*two),
                        point3: at(*to),
                    }),
                }
            }
            sink.EndFigure(if stroke.closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
        }
        sink.Close()?;
        Ok(path.cast()?)
    }
}

/// A numeral as a constellation: its stars, and the ones a line joins.
pub struct Constellation {
    pub stars: &'static [Point],
    pub lines: &'static [(usize, usize)],
}

/// Not quite even, as real ones are.
pub const fn constellation(sign: char) -> Constellation {
    let (stars, lines): (&[Point], &[(usize, usize)]) = match sign {
        '0' => (
            &[
                (0.44, 0.0),
                (0.93, 0.18),
                (1.0, 0.68),
                (0.58, 1.0),
                (0.06, 0.83),
                (0.0, 0.29),
            ],
            &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0)],
        ),
        '1' => (
            &[(0.16, 0.24), (0.60, 0.0), (0.56, 0.50), (0.62, 1.0)],
            &[(0, 1), (1, 2), (2, 3)],
        ),
        '2' => (
            &[
                (0.0, 0.24),
                (0.44, 0.0),
                (0.96, 0.21),
                (0.66, 0.60),
                (0.0, 0.98),
                (1.0, 1.0),
            ],
            &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5)],
        ),
        '3' => (
            &[
                (0.03, 0.09),
                (0.56, 0.0),
                (0.95, 0.23),
                (0.40, 0.46),
                (1.0, 0.72),
                (0.54, 1.0),
                (0.0, 0.88),
            ],
            &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6)],
        ),
        '4' => (
            &[
                (0.69, 0.0),
                (0.0, 0.67),
                (0.74, 0.64),
                (1.0, 0.61),
                (0.71, 1.0),
            ],
            &[(0, 1), (1, 2), (2, 3), (0, 2), (2, 4)],
        ),
        '5' => (
            &[
                (0.95, 0.0),
                (0.17, 0.04),
                (0.08, 0.45),
                (0.62, 0.37),
                (1.0, 0.68),
                (0.60, 1.0),
                (0.0, 0.90),
            ],
            &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6)],
        ),
        '6' => (
            &[
                (0.86, 0.03),
                (0.28, 0.20),
                (0.0, 0.63),
                (0.32, 1.0),
                (0.88, 0.92),
                (1.0, 0.59),
                (0.56, 0.42),
            ],
            &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6), (6, 2)],
        ),
        '7' => (
            &[(0.0, 0.03), (1.0, 0.0), (0.62, 0.48), (0.36, 1.0)],
            &[(0, 1), (1, 2), (2, 3)],
        ),
        '8' => (
            &[
                (0.52, 0.0),
                (0.93, 0.21),
                (0.48, 0.46),
                (0.08, 0.23),
                (1.0, 0.73),
                (0.55, 1.0),
                (0.0, 0.76),
            ],
            &[
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 0),
                (2, 4),
                (4, 5),
                (5, 6),
                (6, 2),
            ],
        ),
        '9' => (
            &[
                (0.14, 0.97),
                (0.72, 0.80),
                (1.0, 0.37),
                (0.68, 0.0),
                (0.12, 0.08),
                (0.0, 0.41),
                (0.44, 0.58),
            ],
            &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6), (6, 2)],
        ),
        _ => (&[(0.5, DOTS[0]), (0.5, DOTS[1])], &[]),
    };
    Constellation { stars, lines }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory,
    };

    #[test]
    fn every_digit_should_reach_from_the_top_to_the_bottom_of_its_frame() -> Result<()> {
        // SAFETY: A private factory; the shapes are only measured.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let frame = Frame {
            left: 10.0,
            top: 20.0,
            width: 50.0,
            height: 100.0,
        };
        for sign in '0'..='9' {
            // With a pen, since a line that is not filled has no bounds.
            // SAFETY: Read-only, on a shape of our own.
            let bounds =
                unsafe { line(&factory, sign, frame)?.GetWidenedBounds(0.01, None, None, 0.05)? };
            assert!((bounds.top - 20.0).abs() < 0.5, "{sign}: {bounds:?}");
            assert!((bounds.bottom - 120.0).abs() < 0.5, "{sign}: {bounds:?}");
            assert!(
                bounds.left >= 9.9 && bounds.right <= 60.1,
                "{sign}: {bounds:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn every_constellation_should_join_stars_that_it_has_and_leave_none_alone() {
        for sign in '0'..='9' {
            let Constellation { stars, lines } = constellation(sign);
            for star in 0..stars.len() {
                assert!(
                    lines.iter().any(|&(a, b)| a == star || b == star),
                    "{sign}: {star}"
                );
            }
            assert!(
                lines
                    .iter()
                    .all(|&(a, b)| a < stars.len() && b < stars.len() && a != b)
            );
            assert!(
                stars
                    .iter()
                    .all(|&(x, y)| (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y))
            );
        }
    }
}
