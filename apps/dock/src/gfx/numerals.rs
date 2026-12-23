//! The numerals of the lock-screen clock: heavy ones of our own, cut like a
//! stencil's, built out of simple shapes. A numeral is `EM` tall, with its
//! top left corner at the origin.
use super::*;
use windows::Win32::Graphics::Direct2D::{
    Common::{D2D1_FILL_MODE_WINDING, ID2D1SimplifiedGeometrySink},
    D2D1_COMBINE_MODE, D2D1_COMBINE_MODE_EXCLUDE, D2D1_COMBINE_MODE_INTERSECT,
    D2D1_COMBINE_MODE_UNION, ID2D1Factory, ID2D1Geometry, ID2D1StrokeStyle,
};

/// The height of a numeral.
pub const EM: f32 = 1000.0;
/// Upright strokes, and the ones that lie flat where three share the height.
const STEM: f32 = 250.0;
const FLAT: f32 = 205.0;
/// Of the round numerals.
const WIDTH: f32 = 760.0;
/// Of the others, and of the colon.
const ONE: f32 = 502.0;
const FOUR: f32 = 850.0;
const SEVEN: f32 = 720.0;
const DOT: f32 = 262.0;
/// The widest digit.
pub const WIDEST: f32 = FOUR;
/// Between two parts of a numeral.
const CUT: f32 = 56.0;
/// Between two numerals.
pub const SPACE: f32 = 104.0;
/// Of every corner that points outwards.
const CORNER: f32 = 24.0;
const TOLERANCE: f32 = 0.6;
/// Past anything a numeral reaches.
const FAR: f32 = 4.0 * EM;

type Point = (f32, f32);

struct Box {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

const fn area(left: f32, top: f32, right: f32, bottom: f32) -> Box {
    Box {
        left,
        top,
        right,
        bottom,
    }
}

/// Shapes, and what can be done with them.
pub(super) struct Shapes {
    factory: ID2D1Factory,
    rounding: ID2D1StrokeStyle,
}

impl Shapes {
    pub(super) fn new(factory: ID2D1Factory) -> Result<Self> {
        // SAFETY: The properties live through the call.
        let rounding = unsafe {
            factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?
        };
        Ok(Self { factory, rounding })
    }

    fn write(
        &self,
        write: impl FnOnce(&ID2D1SimplifiedGeometrySink) -> windows::core::Result<()>,
    ) -> Result<ID2D1Geometry> {
        // SAFETY: The sink is closed before the geometry is used.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            write(&sink.cast()?)?;
            sink.Close()?;
            Ok(path.cast()?)
        }
    }

    pub(super) fn polygon(&self, points: &[Point]) -> Result<ID2D1Geometry> {
        let points: Vec<Vector2> = points.iter().map(|&(x, y)| Vector2::new(x, y)).collect();
        self.write(|sink| {
            if let Some((first, rest)) = points.split_first() {
                // SAFETY: The points live through the calls.
                unsafe {
                    sink.BeginFigure(*first, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLines(rest);
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
            }
            Ok(())
        })
    }

    /// Lines from point to point, to draw with a pen.
    pub(super) fn lines(&self, lines: &[&[Point]]) -> Result<ID2D1Geometry> {
        // SAFETY: The sink is closed before the geometry is used.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            for (&(x, y), rest) in lines.iter().filter_map(|line| line.split_first()) {
                sink.BeginFigure(Vector2::new(x, y), D2D1_FIGURE_BEGIN_HOLLOW);
                for &(x, y) in rest {
                    sink.AddLine(Vector2::new(x, y));
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            sink.Close()?;
            Ok(path.cast()?)
        }
    }

    fn block(&self, at: Box) -> Result<ID2D1Geometry> {
        self.polygon(&[
            (at.left, at.top),
            (at.right, at.top),
            (at.right, at.bottom),
            (at.left, at.bottom),
        ])
    }

    /// With round ends, or a disc when it is square.
    fn round(&self, at: Box, radius: f32) -> Result<ID2D1Geometry> {
        // SAFETY: The structure lives through the call.
        let shape = unsafe {
            self.factory
                .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: at.left,
                        top: at.top,
                        right: at.right,
                        bottom: at.bottom,
                    },
                    radiusX: radius,
                    radiusY: radius,
                })?
        };
        Ok(shape.cast()?)
    }

    fn combine(
        &self,
        one: &ID2D1Geometry,
        other: &ID2D1Geometry,
        mode: D2D1_COMBINE_MODE,
    ) -> Result<ID2D1Geometry> {
        // SAFETY: Both geometries live through the call.
        self.write(|sink| unsafe { one.CombineWithGeometry(other, mode, None, TOLERANCE, sink) })
    }

    pub(super) fn join(&self, one: &ID2D1Geometry, other: &ID2D1Geometry) -> Result<ID2D1Geometry> {
        self.combine(one, other, D2D1_COMBINE_MODE_UNION)
    }

    pub(super) fn cut(&self, from: &ID2D1Geometry, what: &ID2D1Geometry) -> Result<ID2D1Geometry> {
        self.combine(from, what, D2D1_COMBINE_MODE_EXCLUDE)
    }

    /// What two shapes have in common.
    pub(super) fn common(
        &self,
        one: &ID2D1Geometry,
        other: &ID2D1Geometry,
    ) -> Result<ID2D1Geometry> {
        self.combine(one, other, D2D1_COMBINE_MODE_INTERSECT)
    }

    /// What a round pen `width` wide covers along `line`, as one shape even
    /// where the line crosses itself.
    pub(super) fn thick(
        &self,
        line: &ID2D1Geometry,
        width: f32,
        pen: &ID2D1StrokeStyle,
    ) -> Result<ID2D1Geometry> {
        // SAFETY: The geometries and the pen live through the calls.
        let inked = self.write(|sink| unsafe { line.Widen(width, pen, None, 0.1, sink) })?;
        self.write(|sink| unsafe { inked.Outline(None, 0.1, sink) })
    }

    fn within(&self, shape: &ID2D1Geometry, at: Box) -> Result<ID2D1Geometry> {
        self.combine(shape, &self.block(at)?, D2D1_COMBINE_MODE_INTERSECT)
    }

    /// What a pen `width` wide covers along the outline.
    pub(super) fn outline(&self, shape: &ID2D1Geometry, width: f32) -> Result<ID2D1Geometry> {
        // SAFETY: The geometry and the style live through the call.
        self.write(|sink| unsafe { shape.Widen(width, &self.rounding, None, TOLERANCE, sink) })
    }

    /// Rounds the corners that point outwards.
    fn soften(&self, shape: &ID2D1Geometry, radius: f32) -> Result<ID2D1Geometry> {
        let inner = self.cut(shape, &self.outline(shape, radius * 2.0)?)?;
        self.join(&inner, &self.outline(&inner, radius * 2.0)?)
    }

    /// A round stroke: `outer` without `inner`.
    fn ring(
        &self,
        outer: Box,
        outer_radius: f32,
        inner: Box,
        inner_radius: f32,
    ) -> Result<ID2D1Geometry> {
        self.cut(
            &self.round(outer, outer_radius)?,
            &self.round(inner, inner_radius)?,
        )
    }

    /// Turned half way round.
    fn upside_down(&self, shape: &ID2D1Geometry) -> Result<ID2D1Geometry> {
        let turn = Matrix3x2 {
            M11: -1.0,
            M12: 0.0,
            M21: 0.0,
            M22: -1.0,
            M31: WIDTH,
            M32: EM,
        };
        // SAFETY: The matrix lives through the call.
        Ok(unsafe { self.factory.CreateTransformedGeometry(shape, &turn)? }.cast()?)
    }

    /// Both sides of the cut down the middle of a round numeral.
    fn halves(&self, shape: &ID2D1Geometry) -> Result<[ID2D1Geometry; 2]> {
        let (left, right) = ((WIDTH - CUT) / 2.0, (WIDTH + CUT) / 2.0);
        Ok([
            self.within(shape, area(-FAR, -FAR, left, FAR))?,
            self.within(shape, area(right, -FAR, FAR, FAR))?,
        ])
    }

    fn zero(&self) -> Result<ID2D1Geometry> {
        self.ring(
            area(0.0, 0.0, WIDTH, EM),
            WIDTH / 2.0,
            area(STEM, STEM, WIDTH - STEM, EM - STEM),
            WIDTH / 2.0 - STEM,
        )
    }

    /// The two bowls of an eight.
    fn bowls(&self) -> Result<ID2D1Geometry> {
        const WAIST: f32 = 0.472 * EM;
        const INSET: f32 = 30.0;
        let upper = self.ring(
            area(INSET, 0.0, WIDTH - INSET, WAIST + FLAT / 2.0),
            0.285 * EM,
            area(
                STEM + INSET * 0.4,
                FLAT,
                WIDTH - STEM - INSET * 0.4,
                WAIST - FLAT / 2.0,
            ),
            0.084 * EM,
        )?;
        let lower = self.ring(
            area(0.0, WAIST - FLAT / 2.0, WIDTH, EM),
            0.315 * EM,
            area(STEM, WAIST + FLAT / 2.0, WIDTH - STEM, EM - FLAT),
            0.11 * EM,
        )?;
        self.join(&upper, &lower)
    }

    /// The numeral with sharp corners.
    fn numeral(&self, digit: u32) -> Result<ID2D1Geometry> {
        let middle = WIDTH / 2.0;
        match digit {
            0 => {
                let [left, right] = self.halves(&self.zero()?)?;
                self.join(&left, &right)
            }
            1 => {
                let stem = ONE - STEM;
                let flag = self.polygon(&[
                    (stem - CUT, 62.0),
                    (stem - CUT, 254.0),
                    (0.0, 376.0),
                    (0.0, 190.0),
                ])?;
                self.join(&self.block(area(stem, 0.0, ONE, EM))?, &flag)
            }
            2 => {
                // The bowl goes on down to the left as one stroke.
                let ribbon = self.ribbon(middle, 0.0)?;
                let clear = self.ribbon(middle, CUT)?;
                let page = area(0.0, -FAR, FAR, EM);
                let ribbon = self.within(&ribbon, page)?;
                let gap = area(middle - CUT / 2.0, -FAR, middle + CUT / 2.0, middle);
                let ribbon = self.cut(&ribbon, &self.block(gap)?)?;
                // The stroke starts with a flat end.
                let start = area(-FAR, 0.322 * EM, middle, 0.540 * EM);
                let ribbon = self.cut(&ribbon, &self.block(start)?)?;
                let base = self.block(area(120.0, EM - STEM * 0.92, WIDTH, EM))?;
                self.join(&ribbon, &self.cut(&base, &clear)?)
            }
            3 => {
                let [left, right] = self.halves(&self.bowls()?)?;
                let ends = self.join(
                    &self.within(&left, area(-FAR, -FAR, FAR, 0.302 * EM))?,
                    &self.within(&left, area(-FAR, 0.680 * EM, FAR, FAR))?,
                )?;
                self.join(&right, &ends)
            }
            4 => {
                const NUB: f32 = 78.0;
                let stem = FOUR - NUB - STEM;
                let cut = stem - CUT;
                let arm = self.polygon(&[
                    (262.0, 0.0),
                    (cut, 0.0),
                    (cut, 146.0),
                    (252.0, 560.0),
                    (cut, 560.0),
                    (cut, 790.0),
                    (0.0, 790.0),
                    (0.0, 560.0),
                ])?;
                let post = self.join(
                    &self.block(area(stem, 0.0, stem + STEM, EM))?,
                    &self.block(area(stem, 560.0, FOUR, 790.0))?,
                )?;
                self.join(&arm, &post)
            }
            5 => {
                let bowl = self.ring(
                    area(0.0, 0.345 * EM, WIDTH, EM),
                    0.327 * EM,
                    area(STEM, 0.345 * EM + FLAT, WIDTH - STEM, EM - FLAT),
                    0.120 * EM,
                )?;
                let [left, right] = self.halves(&bowl)?;
                let foot = self.within(&left, area(-FAR, 0.700 * EM, FAR, FAR))?;
                let edge = (WIDTH - CUT) / 2.0;
                let arm = self.join(
                    &self.block(area(58.0, 0.0, WIDTH - 46.0, FLAT + 18.0))?,
                    &self.polygon(&[
                        (58.0, 0.0),
                        (58.0 + STEM * 0.92, 0.0),
                        (58.0 + STEM * 0.92, 0.345 * EM),
                        (edge, 0.345 * EM),
                        (edge, 0.345 * EM + FLAT),
                        (34.0, 0.345 * EM + FLAT),
                    ])?,
                )?;
                self.join(&self.join(&arm, &foot)?, &right)
            }
            6 | 9 => {
                let bowl = self.ring(
                    area(0.0, 0.352 * EM, WIDTH, EM),
                    0.324 * EM,
                    area(STEM, 0.352 * EM + FLAT, WIDTH - STEM, EM - FLAT),
                    0.118 * EM,
                )?;
                let [side, end] = self.halves(&self.zero()?)?;
                let [left, right] = self.halves(&bowl)?;
                let end = self.within(&end, area(-FAR, -FAR, FAR, 0.300 * EM))?;
                // Inside the bowl the hole is the bowl's, not the zero's.
                let side = self.cut(
                    &side,
                    &self.round(
                        area(STEM, 0.352 * EM + FLAT, WIDTH - STEM, EM - FLAT),
                        0.118 * EM,
                    )?,
                )?;
                // Where the bowl leaves the side: no nick between them.
                let left = self.join(
                    &left,
                    &self.block(area(
                        STEM * 0.8,
                        0.352 * EM,
                        (WIDTH - CUT) / 2.0,
                        0.352 * EM + FLAT * 0.6,
                    ))?,
                )?;
                let six = self.join(&self.join(&side, &left)?, &self.join(&end, &right)?)?;
                if digit == 6 {
                    Ok(six)
                } else {
                    self.upside_down(&six)
                }
            }
            7 => {
                let leg = |room: f32| {
                    self.polygon(&[
                        (438.0 - room * 1.10, 0.0),
                        (SEVEN + room, 0.0),
                        (SEVEN + room, 210.0),
                        (396.0 + room * 1.10, EM),
                        (118.0 - room * 1.10, EM),
                        (438.0 - room * 1.10, 240.0),
                    ])
                };
                let bar = self.block(area(0.0, 0.0, SEVEN, STEM * 0.92))?;
                self.join(&leg(0.0)?, &self.cut(&bar, &leg(CUT)?)?)
            }
            _ => {
                let [left, right] = self.halves(&self.bowls()?)?;
                self.join(&left, &right)
            }
        }
    }

    /// The stroke of a two: over the top and down to the left, `room` wider
    /// on both sides.
    fn ribbon(&self, middle: f32, room: f32) -> Result<ID2D1Geometry> {
        let radius = middle - STEM / 2.0;
        let turn = radius * std::f32::consts::FRAC_1_SQRT_2;
        // SAFETY: The segments live through the calls.
        let path = unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let arc = |x: f32, y: f32| D2D1_ARC_SEGMENT {
                point: Vector2::new(x, y),
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            };
            sink.BeginFigure(Vector2::new(STEM / 2.0, middle), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&arc(middle, middle - radius));
            sink.AddArc(&arc(middle + radius, middle));
            sink.AddArc(&arc(middle + turn, middle + turn));
            sink.AddLine(Vector2::new(middle + turn - EM, middle + turn + EM));
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            path
        };
        self.outline(&path.cast()?, STEM + room * 2.0)
    }

    fn colon(&self) -> Result<ID2D1Geometry> {
        let dot = |middle: f32| {
            self.round(
                area(0.0, middle - DOT / 2.0, DOT, middle + DOT / 2.0),
                DOT / 2.0,
            )
        };
        self.join(&dot(0.262 * EM)?, &dot(0.738 * EM)?)
    }
}

/// How wide a sign of a time is: a digit, or the colon.
#[must_use]
pub const fn sign_width(sign: char) -> f32 {
    match sign {
        '1' => ONE,
        '4' => FOUR,
        '7' => SEVEN,
        '0'..='9' => WIDTH,
        _ => DOT,
    }
}

/// The outline of a digit, or of the colon.
pub fn sign_shape(factory: &ID2D1Factory, sign: char) -> Result<ID2D1Geometry> {
    let shapes = Shapes::new(factory.clone())?;
    match sign.to_digit(10) {
        Some(digit) => shapes.soften(&shapes.numeral(digit)?, CORNER),
        None => shapes.colon(),
    }
}

/// The part of `shape` that shows once it is moved by `by` and laid over
/// itself: the edges that face the other way.
pub fn facing(factory: &ID2D1Factory, shape: &ID2D1Geometry, by: Point) -> Result<ID2D1Geometry> {
    let shapes = Shapes::new(factory.clone())?;
    // SAFETY: The matrix lives through the call.
    let moved =
        unsafe { factory.CreateTransformedGeometry(shape, &Matrix3x2::translation(by.0, by.1))? };
    shapes.cut(shape, &moved.cast()?)
}

/// The part of `shape` less than `depth` away from its outline.
pub fn edge(factory: &ID2D1Factory, shape: &ID2D1Geometry, depth: f32) -> Result<ID2D1Geometry> {
    let shapes = Shapes::new(factory.clone())?;
    let outline = shapes.outline(shape, depth * 2.0)?;
    shapes.combine(shape, &outline, D2D1_COMBINE_MODE_INTERSECT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory,
    };

    #[test]
    fn every_sign_should_fill_its_height_and_the_width_it_claims() -> Result<()> {
        // SAFETY: A private factory; the shapes are only measured.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        for sign in "0123456789:".chars() {
            let shape = sign_shape(&factory, sign)?;
            let bounds = unsafe { shape.GetBounds(None)? };
            // The cut down the middle takes the very top of a round one.
            let near = |found: f32, expected: f32| (found - expected).abs() < 6.0;
            assert!(near(bounds.left, 0.0), "{sign}: {bounds:?}");
            assert!(near(bounds.right, sign_width(sign)), "{sign}: {bounds:?}");
            if sign != ':' {
                assert!(near(bounds.top, 0.0), "{sign}: {bounds:?}");
                assert!(near(bounds.bottom, EM), "{sign}: {bounds:?}");
            }
        }
        Ok(())
    }
}
