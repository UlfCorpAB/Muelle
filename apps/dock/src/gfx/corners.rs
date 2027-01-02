//! Rounds the corners of a shape: each of them is cut off and a small arc put
//! in its place, and all of the rest stays the lines and curves that it was.
//!
//! Direct2D can do the same by growing and shrinking the shape, but that takes
//! it a tenth of a second for a time of day, and leaves thousands of pieces.
use super::*;
use std::cell::RefCell;
use windows::{
    Win32::Graphics::Direct2D::{
        Common::{
            D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN, D2D1_FIGURE_END, D2D1_FILL_MODE,
            D2D1_FILL_MODE_ALTERNATE, D2D1_PATH_SEGMENT, ID2D1SimplifiedGeometrySink,
            ID2D1SimplifiedGeometrySink_Impl,
        },
        D2D1_GEOMETRY_SIMPLIFICATION_OPTION_CUBICS_AND_LINES, ID2D1Factory, ID2D1Geometry,
    },
    core::implement,
};

/// Lines that turn by less than this, in radians, go on as one.
const STRAIGHT_ON: f32 = 0.14;
/// Two corners that turn by more than this together do not make one.
const WIDE: f32 = 2.9;
/// Shorter pieces than this are left over from cutting shapes.
const CRUMB: f32 = 0.05;
/// How far into a corner it is looked whether the shape is there. Nearer, the
/// walls of a sharp notch would be too close to tell.
const PROBE: f32 = 4.0;
/// How many parts a curve is measured in.
const PARTS: usize = 24;
const TOLERANCE: f32 = 0.25;

fn mix(one: Vector2, other: Vector2, part: f32) -> Vector2 {
    one + (other - one) * part
}

fn length(of: Vector2) -> f32 {
    of.X.hypot(of.Y)
}

fn dot(one: Vector2, other: Vector2) -> f32 {
    one.X * other.X + one.Y * other.Y
}

/// The angle between two directions.
fn between(one: Vector2, other: Vector2) -> f32 {
    dot(one, other).clamp(-1.0, 1.0).acos()
}

/// A line or a curve.
#[derive(Clone, Copy)]
struct Piece {
    points: [Vector2; 4],
    straight: bool,
}

impl Piece {
    fn line(from: Vector2, to: Vector2) -> Self {
        Self {
            points: [from, mix(from, to, 1.0 / 3.0), mix(from, to, 2.0 / 3.0), to],
            straight: true,
        }
    }

    /// Up to `part` of it, and from there on.
    fn split(&self, part: f32) -> (Self, Self) {
        let [a, b, c, d] = self.points;
        let (ab, bc, cd) = (mix(a, b, part), mix(b, c, part), mix(c, d, part));
        let (abc, bcd) = (mix(ab, bc, part), mix(bc, cd, part));
        let middle = mix(abc, bcd, part);
        let straight = self.straight;
        let piece = |points| Self { points, straight };
        (piece([a, ab, abc, middle]), piece([middle, bcd, cd, d]))
    }

    fn reversed(&self) -> Self {
        let [a, b, c, d] = self.points;
        Self {
            points: [d, c, b, a],
            ..*self
        }
    }

    fn length(&self) -> f32 {
        self.parts().last().map_or(0.0, |(_, length)| length)
    }

    /// How long it is up to each part of the way.
    fn parts(&self) -> impl Iterator<Item = (f32, f32)> {
        let (piece, mut last, mut all) = (*self, self.points[0], 0.0);
        (1..=PARTS).map(move |step| {
            let part = step as f32 / PARTS as f32;
            let at = if piece.straight {
                mix(piece.points[0], piece.points[3], part)
            } else {
                piece.split(part).0.points[3]
            };
            all += length(at - last);
            last = at;
            (part, all)
        })
    }

    /// What is left without the first `distance` of it, if anything is.
    fn without_start(&self, distance: f32) -> Option<Self> {
        let mut before = (0.0, 0.0);
        for (part, far) in self.parts() {
            if far > distance {
                let way = (distance - before.1) / (far - before.1);
                return Some(self.split(before.0 + (part - before.0) * way).1);
            }
            before = (part, far);
        }
        None
    }

    /// Where it heads for at its start.
    fn heading(&self) -> Vector2 {
        let [a, rest @ ..] = self.points;
        rest.into_iter()
            .map(|point| (point - a, length(point - a)))
            .find(|(_, length)| *length > CRUMB / 10.0)
            .map_or(Vector2::new(1.0, 0.0), |(way, length)| way * (1.0 / length))
    }

    /// Where it heads for at its end.
    fn leaving(&self) -> Vector2 {
        self.reversed().heading() * -1.0
    }
}

/// The closed lines of a shape, each of them from corner to corner: what lies
/// between two corners runs smoothly.
#[implement(ID2D1SimplifiedGeometrySink)]
#[derive(Default)]
struct Reader(RefCell<Vec<Vec<Piece>>>);

impl Reader_Impl {
    fn add(&self, start: Vector2, piece: impl Fn(Vector2) -> Piece) {
        if let Some(figure) = self.0.borrow_mut().last_mut() {
            let from = figure.last().map_or(start, |last| last.points[3]);
            figure.push(piece(from));
        }
    }
}

impl ID2D1SimplifiedGeometrySink_Impl for Reader_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}

    fn BeginFigure(&self, start: &Vector2, _: D2D1_FIGURE_BEGIN) {
        // A piece without a length, to begin from.
        self.0.borrow_mut().push(vec![Piece::line(*start, *start)]);
    }

    fn AddLines(&self, points: *const Vector2, count: u32) {
        // SAFETY: Direct2D hands over this many.
        for &to in unsafe { std::slice::from_raw_parts(points, count as usize) } {
            self.add(to, |from| Piece::line(from, to));
        }
    }

    fn AddBeziers(&self, curves: *const D2D1_BEZIER_SEGMENT, count: u32) {
        // SAFETY: Direct2D hands over this many.
        for curve in unsafe { std::slice::from_raw_parts(curves, count as usize) } {
            self.add(curve.point3, |from| Piece {
                points: [from, curve.point1, curve.point2, curve.point3],
                straight: false,
            });
        }
    }

    fn EndFigure(&self, _: D2D1_FIGURE_END) {
        if let Some(figure) = self.0.borrow_mut().last_mut()
            && let (Some(first), Some(last)) = (figure.first(), figure.last())
        {
            let (start, end) = (first.points[0], last.points[3]);
            figure.push(Piece::line(end, start));
            figure.retain(|piece| piece.length() > CRUMB);
        }
    }

    fn Close(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// What lies between two corners, and what the corner at its end is like.
struct Side {
    pieces: Vec<Piece>,
    length: f32,
    /// How much of it, and of the next side, makes way for the arc.
    cut: f32,
}

impl Side {
    /// Without the first `start` and the last `end` of it.
    fn trim(&mut self, start: f32, end: f32) {
        for distance in [start, end] {
            let mut left = distance;
            while left > 0.0 && !self.pieces.is_empty() {
                if let Some(rest) = self.pieces[0].without_start(left) {
                    self.pieces[0] = rest;
                    break;
                }
                left -= self.pieces.remove(0).length();
            }
            // Once more from the other end, and back again.
            self.pieces.reverse();
            for piece in &mut self.pieces {
                *piece = piece.reversed();
            }
        }
    }
}

/// What is left of the first piece that is, once `distance` is cut off.
fn after(pieces: impl Iterator<Item = Piece>, distance: f32) -> Option<Piece> {
    let mut left = distance;
    for piece in pieces {
        if let Some(rest) = piece.without_start(left) {
            return Some(rest);
        }
        left -= piece.length();
    }
    None
}

/// How much of both sides of a corner makes way for an arc of this radius. By
/// the turn alone it would be right for straight sides; curved ones open up or
/// close in, so it is looked for.
fn cut_for(before: &[Piece], next: &[Piece], turn: f32, radius: f32) -> f32 {
    let straight = radius * (turn.min(3.0) / 2.0).tan();
    if before.iter().chain(next).all(|piece| piece.straight) {
        return straight;
    }
    let (mut least, mut most) = (0.0, straight * 2.0);
    for _ in 0..8 {
        let cut = (least + most) / 2.0;
        let from = after(before.iter().rev().map(Piece::reversed), cut);
        let to = after(next.iter().copied(), cut);
        let small = from
            .zip(to)
            .is_some_and(|(from, to)| radius_between(&from.reversed(), &to) < radius);
        if small {
            least = cut;
        } else {
            most = cut;
        }
    }
    least
}

/// Lets the sides before and after the one at `short` meet in one corner, if it
/// has no room for the arcs of both of its own, which would stay sharp.
fn join_over(sides: &mut [Side], corners: &[(f32, f32)], short: usize) -> bool {
    let count = sides.len();
    let (before, next) = ((short + count - 1) % count, (short + 1) % count);
    let ((one, radius), (other, same)) = (corners[before], corners[short]);
    let whole = one + other;
    let arcs = radius * ((one / 2.0).tan() + (other / 2.0).tan());
    if count < 4
        || radius != same
        || whole > WIDE
        || sides[short].pieces.len() > 1
        || sides[short].length > arcs
    {
        return false;
    }
    let (Some(from), Some(to)) = (sides[before].pieces.last(), sides[next].pieces.first()) else {
        return false;
    };
    // By the law of sines, how far both go on until they meet.
    let (from, leave) = (from.points[3], from.leaving());
    let (to, arrive) = (to.points[0], to.heading());
    let along = length(to - from) / whole.sin();
    let (on, back) = (along * other.sin(), along * one.sin());
    let tip = from + leave * on;
    // Not if it turns one way and then the other.
    if length(to - arrive * back - tip) > CRUMB * 10.0 {
        return false;
    }
    sides[before].pieces.push(Piece::line(from, tip));
    sides[before].length += on;
    sides[next].pieces.insert(0, Piece::line(tip, to));
    sides[next].length += back;
    true
}

/// From corner to corner, or nothing for a line that has none.
fn sides(
    shape: &ID2D1Geometry,
    mut pieces: Vec<Piece>,
    (out, inward): (f32, f32),
) -> Result<Vec<Side>> {
    let turns = |one: &Piece, next: &Piece| between(one.leaving(), next.heading());
    let count = pieces.len();
    let Some(first) = (0..count)
        .find(|&place| turns(&pieces[(place + count - 1) % count], &pieces[place]) > STRAIGHT_ON)
    else {
        return Ok(Vec::new());
    };
    pieces.rotate_left(first);
    let mut sides: Vec<Side> = Vec::new();
    let mut corners = Vec::new();
    let mut side = Vec::new();
    for place in 0..count {
        let (piece, next) = (pieces[place], pieces[(place + 1) % count]);
        side.push(piece);
        let turn = turns(&piece, &next);
        if turn <= STRAIGHT_ON {
            continue;
        }
        // Whether the shape is on the inner side of the turn.
        let inner = next.heading() - piece.leaving();
        let inner = piece.points[3] + inner * (PROBE / length(inner).max(0.001));
        // SAFETY: Only looks at the shape.
        let points_out =
            unsafe { shape.FillContainsPoint(inner, None, TOLERANCE / 10.0)? }.as_bool();
        corners.push((turn, if points_out { out } else { inward }));
        let pieces = std::mem::take(&mut side);
        sides.push(Side {
            length: pieces.iter().map(Piece::length).sum(),
            pieces,
            cut: 0.0,
        });
    }
    while let Some(short) = (0..sides.len()).find(|&place| join_over(&mut sides, &corners, place)) {
        let before = (short + sides.len() - 1) % sides.len();
        corners[before].0 += corners[short].0;
        corners.remove(short);
        sides.remove(short);
    }
    for (place, (turn, radius)) in corners.into_iter().enumerate() {
        let next = &sides[(place + 1) % sides.len()].pieces;
        sides[place].cut = cut_for(&sides[place].pieces, next, turn, radius);
    }
    // Two corners share the side between them.
    let wanted: Vec<f32> = sides.iter().map(|side| side.cut).collect();
    let count = sides.len();
    for place in 0..count {
        let before = wanted[(place + count - 1) % count];
        let all = before + wanted[place];
        let room = sides[place].length * 0.98;
        if all > room {
            for (corner, cut) in [
                ((place + count - 1) % count, before),
                (place, wanted[place]),
            ] {
                sides[corner].cut = sides[corner].cut.min(cut / all * room);
            }
        }
    }
    Ok(sides)
}

/// The radius of the arc that leads from one piece to the next.
fn radius_between(from: &Piece, to: &Piece) -> f32 {
    let turn = between(from.leaving(), to.heading());
    length(to.points[0] - from.points[3]) / (2.0 * (turn / 2.0).sin()).max(0.001)
}

/// The arc from where one side ends now to where the next one starts.
fn arc(from: &Piece, to: &Piece) -> Piece {
    let (start, end) = (from.points[3], to.points[0]);
    let (leave, arrive) = (from.leaving(), to.heading());
    let turn = between(leave, arrive);
    let reach = radius_between(from, to) * 4.0 / 3.0 * (turn / 4.0).tan();
    Piece {
        points: [start, start + leave * reach, end - arrive * reach, end],
        straight: false,
    }
}

/// Rounds the corners of `shape` that point outwards, and those that point
/// inwards, with arcs of these radii, or smaller ones where there is no room.
pub fn round(
    factory: &ID2D1Factory,
    shape: &ID2D1Geometry,
    out: f32,
    inward: f32,
) -> Result<ID2D1Geometry> {
    let reader = windows::core::ComObject::new(Reader::default());
    let sink: ID2D1SimplifiedGeometrySink = reader.to_interface();
    // SAFETY: The sink lives through the call, and the new path is closed before
    // it is used.
    unsafe {
        shape.Simplify(
            D2D1_GEOMETRY_SIMPLIFICATION_OPTION_CUBICS_AND_LINES,
            None,
            TOLERANCE,
            &sink,
        )?;
        let path = factory.CreatePathGeometry()?;
        let pen = path.Open()?;
        pen.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
        for figure in reader.0.take() {
            if figure.is_empty() {
                continue;
            }
            let mut sides = sides(shape, figure.clone(), (out, inward))?;
            let count = sides.len();
            let cuts: Vec<f32> = sides.iter().map(|side| side.cut).collect();
            for (place, side) in sides.iter_mut().enumerate() {
                side.trim(cuts[(place + count - 1) % count], cuts[place]);
            }
            sides.retain(|side| !side.pieces.is_empty());
            let pieces: Vec<Piece> = if sides.is_empty() {
                figure
            } else {
                let next = |place: usize| &sides[(place + 1) % sides.len()].pieces[0];
                let all = sides.iter().enumerate().flat_map(|(place, side)| {
                    let arc = side.pieces.last().map(|last| arc(last, next(place)));
                    side.pieces.iter().copied().chain(arc)
                });
                all.collect()
            };
            pen.BeginFigure(pieces[0].points[0], D2D1_FIGURE_BEGIN_FILLED);
            for piece in &pieces {
                let [_, one, two, end] = piece.points;
                if piece.straight {
                    pen.AddLine(end);
                } else {
                    pen.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: one,
                        point2: two,
                        point3: end,
                    });
                }
            }
            pen.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        pen.Close()?;
        Ok(path.cast()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory,
    };

    fn shape(factory: &ID2D1Factory, corners: &[(f32, f32)]) -> Result<ID2D1Geometry> {
        let points: Vec<_> = corners.iter().map(|&(x, y)| Vector2::new(x, y)).collect();
        // SAFETY: The points live through the call, and the path is closed.
        unsafe {
            let path = factory.CreatePathGeometry()?;
            let pen = path.Open()?;
            pen.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
            pen.AddLines(&points[1..]);
            pen.EndFigure(D2D1_FIGURE_END_CLOSED);
            pen.Close()?;
            Ok(path.cast()?)
        }
    }

    fn area(shape: &ID2D1Geometry) -> Result<f32> {
        // SAFETY: Only measures the shape.
        Ok(unsafe { shape.ComputeArea(None, 0.01)? })
    }

    #[test]
    fn corners_should_be_rounded_by_their_own_radius() -> Result<()> {
        // SAFETY: A private factory; the shapes are only measured.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        // What a right angle loses, or a nook gains, with a radius of one.
        let corner = 1.0 - std::f32::consts::FRAC_PI_4;
        let square = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let found = area(&round(&factory, &shape(&factory, &square)?, 10.0, 3.0)?)?;
        let expected = 10_000.0 - 4.0 * corner * 100.0;
        assert!((found - expected).abs() < 2.0, "{found}, not {expected}");

        // Five corners out and one in, whichever way round it is drawn.
        let mut nook = [
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 50.0),
            (50.0, 50.0),
            (50.0, 100.0),
            (0.0, 100.0),
        ];
        let expected = 7_500.0 - 5.0 * corner * 100.0 + corner * 400.0;
        for _ in 0..2 {
            let found = area(&round(&factory, &shape(&factory, &nook)?, 10.0, 20.0)?)?;
            assert!((found - expected).abs() < 3.0, "{found}, not {expected}");
            nook.reverse();
        }

        // Without room for the radius, as round as it can be.
        let thin = [(0.0, 0.0), (100.0, 0.0), (100.0, 8.0), (0.0, 8.0)];
        let found = area(&round(&factory, &shape(&factory, &thin)?, 10.0, 3.0)?)?;
        let expected = 800.0 - 4.0 * corner * 16.0;
        assert!((found - expected).abs() < 4.0, "{found}, not {expected}");
        Ok(())
    }

    #[test]
    fn a_sharp_notch_should_get_the_radius_for_nooks() -> Result<()> {
        // SAFETY: A private factory; the shapes are only measured.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let notch = [
            (0.0, 0.0),
            (100.0, 0.0),
            (60.0, 50.0),
            (100.0, 100.0),
            (0.0, 100.0),
        ];
        let notch = notch.map(|(x, y)| {
            (
                x,
                if y == 50.0 {
                    y
                } else {
                    50.0 + (y - 50.0) * 0.3
                },
            )
        });
        let rounded = round(&factory, &shape(&factory, &notch)?, 0.0, 2.0)?;
        // How deep the notch still is: the arc ends this far from its tip.
        let half = (15.0_f32 / 40.0).atan();
        let tip = 2.0 / half.sin() - 2.0;
        // SAFETY: Only looks at the shape.
        let filled = |x: f32| unsafe {
            anyhow::Ok(
                rounded
                    .FillContainsPoint(Vector2::new(x, 50.0), None, 0.01)?
                    .as_bool(),
            )
        };
        assert!(filled(60.0 + tip - 0.3)?, "the notch is too deep");
        assert!(!filled(60.0 + tip + 0.3)?, "the notch is not deep enough");
        Ok(())
    }

    #[test]
    fn two_corners_too_near_each_other_should_become_one() -> Result<()> {
        // SAFETY: A private factory; the shapes are only measured.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        // A square without the very tip of one corner is round there all the same.
        let blunt = [
            (2.0, 0.0),
            (100.0, 0.0),
            (100.0, 100.0),
            (0.0, 100.0),
            (0.0, 1.0),
        ];
        let square = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let rounded = |corners: &[(f32, f32)], radius| {
            area(&round(&factory, &shape(&factory, corners)?, radius, 3.0)?)
        };
        let (found, expected) = (rounded(&blunt, 10.0)?, rounded(&square, 10.0)?);
        assert!((found - expected).abs() < 1.0, "{found}, not {expected}");
        // A radius that does not reach past it leaves it there.
        assert!(rounded(&blunt, 1.5)? < rounded(&square, 1.5)? - 0.3);
        Ok(())
    }

    #[test]
    fn a_shape_without_corners_should_stay_as_it_is() -> Result<()> {
        // SAFETY: A private factory; the shapes are only measured.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let circle = factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
                point: Vector2::new(0.0, 0.0),
                radiusX: 50.0,
                radiusY: 50.0,
            })?;
            let circle: ID2D1Geometry = circle.cast()?;
            let rounded = round(&factory, &circle, 10.0, 10.0)?;
            assert!((area(&rounded)? - area(&circle)?).abs() < 2.0);
        }
        Ok(())
    }
}
