//! The numerals of the lock-screen clock's glass style: our own, in six
//! typefaces and any thickness. A numeral is `EM` tall, with its top left
//! corner at the origin.
//!
//! All of them come from one set of outlines, whose measures follow from how
//! thick the strokes are (`Strokes`). As in the typefaces of today's systems,
//! nothing is a circle: a bowl has flat shoulders and nearly straight sides,
//! strokes that lie flat are thinner than upright ones, and numerals get wider
//! as they get heavier.
use super::*;
use muelle_config::LockClockFont;
use std::cell::RefCell;
use windows::Win32::Graphics::Direct2D::{
    Common::{
        D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN, D2D1_FILL_MODE, D2D1_FILL_MODE_ALTERNATE,
        D2D1_FILL_MODE_WINDING, ID2D1SimplifiedGeometrySink,
    },
    D2D1_CAP_STYLE, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND, D2D1_CAP_STYLE_SQUARE,
    D2D1_COMBINE_MODE, D2D1_COMBINE_MODE_EXCLUDE, D2D1_COMBINE_MODE_INTERSECT,
    D2D1_COMBINE_MODE_UNION, ID2D1Factory, ID2D1Geometry,
};

#[path = "tall.rs"]
mod tall;

/// The height of a numeral. Everything else here is a part of it.
pub const EM: f32 = 1000.0;
/// How far a round numeral reaches past a flat one, up and down: it would look
/// smaller otherwise.
const OVER: f32 = 0.012;
/// Where the dots of the colon are.
const DOTS: [f32; 2] = [0.268, 0.732];
const TOLERANCE: f32 = 0.5;
/// How much of a stroke is empty when it is a pair of rails.
const BETWEEN_RAILS: f32 = 0.36;
/// Past anything a numeral reaches.
const FAR: f32 = 4.0;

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

/// A typeface at a thickness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub font: LockClockFont,
    /// From 0 to 100.
    pub weight: u8,
}

/// What numerals are cut from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Cut(Cut),
    /// Much taller than they are wide, for the clock's style of that name.
    Tall,
}

impl From<Cut> for Face {
    fn from(cut: Cut) -> Self {
        Self::Cut(cut)
    }
}

/// Where a path goes next.
enum To {
    Line(Point),
    /// Around `corner`, which both ends head for, to `end`: how far each of
    /// them follows its straight line there. A circle takes 0.55.
    Turn {
        corner: Point,
        end: Point,
        leave: f32,
        arrive: f32,
    },
}

/// One closed line.
struct Path {
    start: Point,
    to: Vec<To>,
}

impl Path {
    const fn from(start: Point) -> Self {
        Self {
            start,
            to: Vec::new(),
        }
    }

    fn line(mut self, end: Point) -> Self {
        self.to.push(To::Line(end));
        self
    }

    /// From a side of a bowl over to its top or bottom.
    fn rise(self, corner: Point, end: Point) -> Self {
        self.bend(corner, end, SIDE, SHOULDER)
    }

    /// From the top or bottom of a bowl over to its side.
    fn fall(self, corner: Point, end: Point) -> Self {
        self.bend(corner, end, SHOULDER, SIDE)
    }

    fn bend(mut self, corner: Point, end: Point, leave: f32, arrive: f32) -> Self {
        self.to.push(To::Turn {
            corner,
            end,
            leave,
            arrive,
        });
        self
    }

    /// From the top or bottom of a six, `from` high, around its back to the other
    /// end, `to`.
    fn back(self, left: f32, from: f32, to: Point) -> Self {
        self.bend((left, from), (left, WIDEST), BACK, SWEEP)
            .bend((left, to.1), to, SWEEP, BACK)
    }

    /// A closed bowl.
    fn bowl(at: &Box) -> Self {
        Self::oval(at, SHOULDER, SIDE)
    }

    /// The same, as square as this at its top and bottom, and at its sides.
    fn oval(at: &Box, top: f32, side: f32) -> Self {
        let (x, y) = ((at.left + at.right) / 2.0, (at.top + at.bottom) / 2.0);
        Self::from((x, at.top))
            .bend((at.right, at.top), (at.right, y), top, side)
            .bend((at.right, at.bottom), (x, at.bottom), side, top)
            .bend((at.left, at.bottom), (at.left, y), top, side)
            .bend((at.left, at.top), (x, at.top), side, top)
    }

    fn ends_where_it_starts(&self) -> bool {
        self.to.last().is_some_and(|to| match *to {
            To::Line(end) | To::Turn { end, .. } => end == self.start,
        })
    }

    /// Begins a figure and draws it, at the size of an `EM`.
    fn trace(&self, sink: &ID2D1SimplifiedGeometrySink, begin: D2D1_FIGURE_BEGIN) {
        let point = |(x, y): Point| Vector2::new(x * EM, y * EM);
        let mut at = self.start;
        // SAFETY: The segments live through the calls.
        unsafe {
            sink.BeginFigure(point(at), begin);
            for to in &self.to {
                match *to {
                    To::Line(end) => {
                        sink.AddLines(&[point(end)]);
                        at = end;
                    }
                    To::Turn {
                        corner,
                        end,
                        leave,
                        arrive,
                    } => {
                        let toward = |from: Point, part: f32| {
                            point((
                                from.0 + (corner.0 - from.0) * part,
                                from.1 + (corner.1 - from.1) * part,
                            ))
                        };
                        sink.AddBeziers(&[D2D1_BEZIER_SEGMENT {
                            point1: toward(at, leave),
                            point2: toward(end, arrive),
                            point3: point(end),
                        }]);
                        at = end;
                    }
                }
            }
        }
    }

    fn block(at: &Box) -> Self {
        Self::polygon(&[
            (at.left, at.top),
            (at.right, at.top),
            (at.right, at.bottom),
            (at.left, at.bottom),
        ])
    }

    fn polygon(points: &[Point]) -> Self {
        points[1..]
            .iter()
            .fold(Self::from(points[0]), |path, &point| path.line(point))
    }
}

/// Where the pen goes for the typefaces that are drawn with one: along the
/// middle of the strokes.
impl Strokes {
    /// `past`: how far the open ends go on, next to half a stroke. With round
    /// ends they do not.
    fn lines(&self, digit: u32, past: f32) -> Vec<Path> {
        let width = self.width(digit);
        let (across, down) = (self.stem / 2.0, self.flat / 2.0);
        let (left, right) = (across, width - across);
        let (top, bottom) = (down - OVER, 1.0 - down + OVER);
        let (roof, ground) = (down, 1.0 - down);
        let (aside, along) = (across * past, down * past);
        let middle = width / 2.0;
        match digit {
            0 => vec![Path::bowl(&area(left, top, right, bottom))],
            1 => vec![
                // Cut off square to its slant, it reaches further anyway.
                Path::from((left - aside * 0.3, 0.215 + down + aside * 0.19))
                    .line((right, roof))
                    .line((right, ground + along)),
            ],
            2 => {
                let corner = (right, 0.400);
                let foot = (left + 0.004, ground);
                let part = 0.36;
                vec![
                    Path::from((left, 0.285 + along))
                        .rise((left, top), (middle, top))
                        .fall((right, top), (right, 0.276))
                        .bend(
                            corner,
                            (
                                corner.0 + (foot.0 - corner.0) * part,
                                corner.1 + (foot.1 - corner.1) * part,
                            ),
                            0.70,
                            0.62,
                        )
                        .line(foot)
                        .line((right + aside, ground)),
                ]
            }
            3 => {
                let (waist, bend) = (0.482, middle + self.at(0.02, 0.05));
                let bar = self.at(0.215, 0.255) + across - aside;
                vec![
                    Path::from((left + 0.018, 0.255 + along))
                        .rise((left + 0.018, top), (middle, top))
                        .fall((right - 0.034, top), (right - 0.034, 0.258))
                        .rise((right - 0.034, waist), (bend, waist))
                        .line((bar, waist)),
                    Path::from((bend, waist))
                        .fall((right, waist), (right, 0.722))
                        .rise((right, bottom), (middle, bottom))
                        .fall((left, bottom), (left, 0.742 - along)),
                ]
            }
            4 => {
                let at = self.crossing();
                let (stem, bar) = ((at.left + at.right) / 2.0, (at.top + at.bottom) / 2.0);
                vec![
                    Path::from((stem, ground + along))
                        .line((stem, roof))
                        .line((left, bar))
                        .line((right + aside, bar)),
                ]
            }
            5 => {
                let (stem, bowl) = (left + self.at(0.052, 0.030), 0.345 + down);
                vec![
                    Path::from((right - 0.045 + aside, roof))
                        .line((stem, roof))
                        .line((stem - 0.028, 0.480))
                        .bend((stem + 0.090, bowl), (middle, bowl), 0.50, SHOULDER)
                        .fall((right, bowl), (right, 0.668))
                        .rise((right, bottom), (middle, bottom))
                        .fall((left, bottom), (left, 0.735 - along)),
                ]
            }
            // See `pen_six`: its back, as far as its end and `past` it, and its bowl.
            6 | 9 => {
                let [(tip, end), _] = self.end_of_arm();
                let (middle, past) = (self.middle_of_six(), past * 0.04);
                let tip = (tip - self.stem * 0.4975 + past * 0.13, end + past);
                vec![
                    self.over_arm(tip, top, middle)
                        .back(left, top, (middle, bottom)),
                    Path::oval(&self.bowl_of_six(), HOLE, HOLE),
                ]
            }
            7 => {
                let (foot, wide) = self.leg();
                // Far enough to be cut off straight.
                let along = along * 1.9;
                let lean = (right - foot - wide / 2.0) / (ground - roof) * along;
                vec![
                    Path::from((left - aside, roof))
                        .line((right, roof))
                        .line((foot + wide / 2.0 - lean, ground + along)),
                ]
            }
            _ => {
                let waist = 0.474;
                let inset = 0.034;
                vec![
                    Path::bowl(&area(left + inset, top, right - inset, waist)),
                    Path::bowl(&area(left, waist, right, bottom)),
                ]
            }
        }
    }

    /// The bowl of a six that is drawn with a pen, along the middle of its
    /// stroke.
    fn bowl_of_six(&self) -> Box {
        let hole = self.hole_of_six();
        let (across, down) = (self.stem / 2.0, self.flat / 2.0);
        area(
            hole.left - across,
            hole.top - down,
            hole.right + across,
            hole.bottom + down,
        )
    }
}

/// How square the bowls are: at their sides, and at their tops.
const SIDE: f32 = 0.625;
const SHOULDER: f32 = 0.575;
/// The six, measured off one that its user chose: how far down its back is
/// widest, how square the back is at its top and bottom, and beside them, and
/// how round its bowl is inside.
const WIDEST: f32 = 0.512;
const BACK: f32 = 0.566;
const SWEEP: f32 = 0.680;
const HOLE: f32 = 0.567;

/// What the measures of the numerals follow from.
#[derive(Clone, Copy, Debug)]
struct Strokes {
    /// Of an upright stroke, and of one that lies flat.
    stem: f32,
    flat: f32,
    /// How far they are on the way from a light typeface to a heavy one.
    heavy: f32,
}

impl Strokes {
    fn of(Cut { font, weight }: Cut) -> Self {
        // The thinnest and the thickest stem, and how thick a flat stroke is
        // next to them.
        let (thin, thick, light, black) = match font {
            LockClockFont::Standard => (0.042, 0.300, 0.94, 0.74),
            LockClockFont::Rounded => (0.050, 0.285, 0.96, 0.80),
            LockClockFont::Stencil => (0.060, 0.306, 0.94, 0.76),
            LockClockFont::Serif => (0.055, 0.290, 0.62, 0.36),
            LockClockFont::Slab => (0.045, 0.265, 0.94, 0.74),
            LockClockFont::Rails => (0.110, 0.285, 0.92, 0.78),
        };
        let weight = f32::from(weight.min(100)) / 100.0;
        let mix = |from: f32, to: f32| from + (to - from) * weight;
        let stem = mix(thin, thick);
        let heavy = (stem - 0.092) / (0.256 - 0.092);
        Self {
            stem,
            flat: stem * mix(light, black),
            heavy,
        }
    }

    /// A measure that is `light` in a light typeface and `heavy` in a heavy one.
    fn at(&self, light: f32, heavy: f32) -> f32 {
        light + (heavy - light) * self.heavy
    }

    /// A measure that is `chosen` where a stem is as thick as in the nine that its
    /// user chose, and goes in one curve to `light` and to `heavy`.
    fn around(&self, light: f32, chosen: f32, heavy: f32) -> f32 {
        let (x, at) = (self.heavy, 0.460);
        light * (x - at) * (x - 1.0) / at - chosen * x * (x - 1.0) / (at * (1.0 - at))
            + heavy * x * (x - at) / (1.0 - at)
    }

    /// The space a stencil leaves between two parts.
    fn gap(&self) -> f32 {
        self.at(0.046, 0.060)
    }

    fn space(&self) -> f32 {
        self.at(0.128, 0.104)
    }

    fn dot(&self) -> f32 {
        self.stem * 1.02 + 0.006
    }

    /// How wide the outline of a digit is.
    fn width(&self, digit: u32) -> f32 {
        match digit {
            0 => self.at(0.715, 0.835),
            1 => self.at(0.268, 0.258) + self.stem,
            2 => self.at(0.650, 0.762),
            3 => self.at(0.685, 0.800),
            4 => self.at(0.755, 0.870),
            5 => self.at(0.680, 0.785),
            6 | 9 => self.at(0.712, 0.822),
            7 => self.at(0.648, 0.738),
            _ => self.at(0.705, 0.830),
        }
    }

    fn digit(&self, digit: u32) -> Vec<Path> {
        match digit {
            0 => self.zero(),
            1 => self.one(),
            2 => self.two(),
            3 => self.three(),
            4 => self.four(),
            5 => self.five(),
            6 | 9 => self.six(),
            7 => self.seven(),
            _ => self.eight(),
        }
    }

    fn zero(&self) -> Vec<Path> {
        let Self { stem, flat, .. } = *self;
        let width = self.width(0);
        vec![
            Path::bowl(&area(0.0, -OVER, width, 1.0 + OVER)),
            Path::bowl(&area(stem, flat - OVER, width - stem, 1.0 - flat + OVER)),
        ]
    }

    fn one(&self) -> Vec<Path> {
        let width = self.width(1);
        let stem = width - self.stem;
        // The flag: its outer end, and how much it drops down to there.
        let drop = 0.178;
        let end = drop + self.flat * 1.10;
        vec![Path::polygon(&[
            (stem, 0.0),
            (width, 0.0),
            (width, 1.0),
            (stem, 1.0),
            (stem, end - drop),
            (0.0, end),
            (0.0, drop),
        ])]
    }

    /// The corners that the right side of a two turns around, outside and
    /// inside, and where the outer edge of its slanted stroke meets the base.
    fn slant(&self) -> [Point; 3] {
        let width = self.width(2);
        [
            (width - 0.006, 0.412),
            (width - self.stem, 0.386),
            (0.018 + self.stem * 1.25, 1.0 - self.flat),
        ]
    }

    fn two(&self) -> Vec<Path> {
        let Self { stem, flat, .. } = *self;
        let width = self.width(2);
        let [outer, inner, meet] = self.slant();
        let middle = width * 0.495;
        let end = self.at(0.282, 0.325);
        let left = (0.004, 1.0 - flat * 0.88);
        let toward = |from: Point, to: Point, part: f32| {
            (
                from.0 + (to.0 - from.0) * part,
                from.1 + (to.1 - from.1) * part,
            )
        };
        vec![
            Path::from((0.0, end))
                .rise((0.0, -OVER), (middle, -OVER))
                .fall((outer.0, -OVER), (outer.0, 0.274))
                .bend(outer, toward(outer, meet, 0.44), 0.70, 0.62)
                .line(meet)
                .line((width, meet.1))
                .line((width, 1.0))
                .line((left.0, 1.0))
                .line(left)
                .line(toward(inner, left, 0.34))
                .bend(inner, (inner.0, 0.292), 0.62, 0.70)
                .rise((inner.0, flat - OVER), (middle, flat - OVER))
                .fall((stem * 0.94, flat - OVER), (stem * 0.94, end)),
        ]
    }

    fn three(&self) -> Vec<Path> {
        let Self { stem, flat, .. } = *self;
        let width = self.width(3);
        let (right, bar) = (width - 0.038, flat * 0.90);
        let (upper, lower) = (self.at(0.340, 0.405), self.at(0.340, 0.400));
        let (first, last) = (self.at(0.250, 0.288), self.at(0.742, 0.706));
        let (above, below) = (0.483 - bar / 2.0, 0.483 + bar / 2.0);
        let notch = (self.at(0.450, 0.572), 0.480);
        let bar_end = self.at(0.215, 0.285);
        let bend = self.at(0.360, 0.430);
        let left = 0.022;
        let inner = right - stem * 0.94;
        vec![
            Path::from((left, first))
                .rise((left, -OVER), (upper, -OVER))
                .fall((right, -OVER), (right, 0.246))
                .rise((right, notch.1 - 0.050), notch)
                .fall((width, notch.1 + 0.055), (width, 0.718))
                .rise((width, 1.0 + OVER), (lower, 1.0 + OVER))
                .fall((0.0, 1.0 + OVER), (0.0, last))
                .line((stem * 0.96, last))
                .rise((stem * 0.96, 1.0 - flat + OVER), (lower, 1.0 - flat + OVER))
                .fall((width - stem, 1.0 - flat + OVER), (width - stem, 0.706))
                .rise((width - stem, below), (bend, below))
                .line((bar_end, below))
                .line((bar_end, above))
                .line((bend, above))
                .fall((inner, above), (inner, 0.268))
                .rise((inner, flat - OVER), (upper, flat - OVER))
                .fall(
                    (left + stem * 0.94, flat - OVER),
                    (left + stem * 0.94, first),
                ),
        ]
    }

    /// The stem of a four and its bar: left, right, top and bottom.
    fn crossing(&self) -> Box {
        let right = self.width(4) - self.at(0.155, 0.122);
        let bottom = self.at(0.775, 0.826);
        area(right - self.stem, bottom - self.flat * 0.97, right, bottom)
    }

    fn four(&self) -> Vec<Path> {
        let at = self.crossing();
        let width = self.width(4);
        // The inside, and the slanted stroke along it.
        let (left, tip) = (self.flat * 1.08, self.flat * 0.90 + 0.012);
        let steep = (at.top - tip) / (at.left - left);
        let start = at.top - self.at(0.002, 0.018);
        vec![
            Path::polygon(&[
                (start / steep, 0.0),
                (at.right, 0.0),
                (at.right, at.top),
                (width, at.top),
                (width, at.bottom),
                (at.right, at.bottom),
                (at.right, 1.0),
                (at.left, 1.0),
                (at.left, at.bottom),
                (0.0, at.bottom),
                (0.0, start),
            ]),
            Path::polygon(&[(left, at.top), (at.left, at.top), (at.left, tip)]),
        ]
    }

    fn five(&self) -> Vec<Path> {
        let Self { stem, flat, .. } = *self;
        let width = self.width(5);
        let bar = (self.at(0.072, 0.062), self.at(0.622, 0.722));
        let last = self.at(0.738, 0.706);
        let top = self.at(0.347, 0.338);
        let side = self.at(0.678, 0.662);
        let middle = self.at(0.340, 0.392);
        let notch = (stem * 0.90 + 0.016, self.at(0.462, 0.448));
        let corner = (stem * 0.90 + 0.012, self.at(0.560, 0.590));
        let hollow = top + flat * 0.90;
        vec![
            Path::from((bar.0, 0.0))
                .line((bar.1, 0.0))
                .line((bar.1, flat))
                .line((bar.0 + stem * 0.80, flat))
                .line(notch)
                .bend(
                    (notch.0 + self.at(0.075, 0.085), top),
                    (self.at(0.360, 0.455), top),
                    0.55,
                    SHOULDER,
                )
                .fall((width, top), (width, side))
                .rise((width, 1.0 + OVER), (middle, 1.0 + OVER))
                .fall((0.0, 1.0 + OVER), (0.0, last))
                .line((stem * 0.94, last))
                .rise(
                    (stem * 0.94, 1.0 - flat + OVER),
                    (middle, 1.0 - flat + OVER),
                )
                .fall((width - stem, 1.0 - flat + OVER), (width - stem, side))
                .rise((width - stem, hollow), (middle, hollow))
                .bend(
                    (corner.0 + self.at(0.080, 0.060), hollow),
                    corner,
                    SHOULDER,
                    0.55,
                )
                .line((0.016, corner.1)),
        ]
    }

    /// Where the top and the bottom of a six are.
    fn middle_of_six(&self) -> f32 {
        self.at(0.371, 0.423)
    }

    /// Where the arm of a six ends: outside, and inside.
    fn end_of_arm(&self) -> [Point; 2] {
        let end = self.at(0.236, 0.268);
        let tip = self.width(6) - self.at(0.018, 0.012);
        [(tip, end), (tip - self.stem * 0.995, end)]
    }

    /// From the end of the arm of a six over its top.
    fn over_arm(&self, tip: Point, top: f32, middle: f32) -> Path {
        let corner = (tip.0 - self.at(0.024, 0.040), top);
        Path::from(tip).bend(corner, (middle, top), 0.348, 0.777)
    }

    /// And back to it on the inside.
    fn under_arm(&self, path: Path, top: f32, tip: Point) -> Path {
        path.bend(
            (tip.0 - self.at(0.030, 0.047), top),
            tip,
            self.at(0.703, 0.572),
            self.at(0.507, 0.792),
        )
    }

    fn hole_of_six(&self) -> Box {
        let Self { stem, flat, .. } = *self;
        area(
            stem + 0.012 + 0.018 * self.heavy,
            self.at(0.349, 0.340) + flat * 0.92,
            self.width(6) - stem,
            1.0 - flat + OVER,
        )
    }

    fn six(&self) -> Vec<Path> {
        let [tip, inner] = self.end_of_arm();
        let arm = self.over_arm(tip, -OVER, self.middle_of_six());
        let whole = self.under_arm(self.around_six(arm), self.flat - OVER, inner);
        vec![whole, Path::oval(&self.hole_of_six(), HOLE, HOLE)]
    }

    /// The same with an arm that stays equally thick up to its round end. Its
    /// user chose it, as a nine, and its measures in the middle are that one's.
    /// The others were fitted to it: as even a stroke, and as even a curve.
    fn round_six(&self) -> Vec<Path> {
        let (middle, under) = (self.middle_of_six(), self.flat - OVER);
        // How far its end reaches to the right, and down.
        let right = self.width(6) - 0.033;
        let low = self.end_of_arm()[0].1 + 0.023;
        let along = |part: f32| middle + (right - middle) * part;
        let side = (
            right,
            (low + OVER) * self.around(0.828, 0.743, 0.710) - OVER,
        );
        let bottom = (along(self.around(0.866, 0.796, 0.770)), low);
        // On its inner side the arm swings out into its end: where it does, on
        // the line between the corners of both curves.
        let first = along(self.around(0.504, 0.312, 0.118));
        let second = along(self.around(0.759, 0.669, 0.643));
        let part = self.around(0.596, 0.435, 0.200);
        let swing = (
            first + (second - first) * part,
            under + (low - under) * part,
        );
        let arm = Path::from(side).bend(
            (right, -OVER),
            (middle, -OVER),
            self.around(0.332, 0.516, 0.664),
            self.around(0.693, 0.574, 0.437),
        );
        let whole = self
            .around_six(arm)
            .bend(
                (first, under),
                swing,
                0.960,
                self.around(0.340, 0.416, 0.391),
            )
            .bend(
                (second, low),
                bottom,
                self.around(0.527, 0.605, 0.613),
                0.960,
            )
            .bend((right, low), side, 0.485, 0.720);
        vec![whole, Path::oval(&self.hole_of_six(), HOLE, HOLE)]
    }

    /// From the top of a six, where its `arm` leads, around its back and its bowl
    /// and up inside its back, to below its top.
    fn around_six(&self, arm: Path) -> Path {
        let Self { stem, flat, .. } = *self;
        let width = self.width(6);
        let middle = self.middle_of_six();
        let top = self.at(0.349, 0.340);
        let side = self.at(0.678, 0.662);
        let notch = (stem * 0.967, self.at(0.528, 0.492));
        arm.back(0.0, -OVER, (middle, 1.0 + OVER))
            .bend((width, 1.0 + OVER), (width, side), 0.553, 0.583)
            .bend((width, top), (self.at(0.390, 0.505), top), 0.573, 0.589)
            .bend((notch.0 + self.at(0.065, 0.082), top), notch, 0.738, 0.501)
            .bend((notch.0, flat - OVER), (middle, flat - OVER), 0.655, 0.613)
    }

    /// The stem of a five or a six by itself, as a stencil has it, and where
    /// its inner side is.
    fn lone_stem(&self, digit: u32) -> (Path, f32) {
        let Self { stem, flat, .. } = *self;
        if digit == 5 {
            let (left, right) = (self.at(0.072, 0.062), self.at(0.622, 0.722));
            let foot = (stem * 0.90 + 0.016, self.at(0.560, 0.590));
            let path = Path::polygon(&[
                (left, 0.0),
                (right, 0.0),
                (right, flat),
                (left + stem * 0.80, flat),
                foot,
                (0.016, foot.1),
            ]);
            return (path, left + stem * 0.80);
        }
        let [tip, inner] = self.end_of_arm();
        let middle = self.middle_of_six();
        let path = self
            .over_arm(tip, -OVER, middle)
            .back(0.0, -OVER, (middle, 1.0 + OVER))
            .line((middle, 1.0 - flat + OVER))
            .back(stem, 1.0 - flat + OVER, (middle, flat - OVER));
        let path = self.under_arm(path, flat - OVER, inner);
        (path, stem)
    }

    /// How far its foot is from the left, and how wide that is.
    fn leg(&self) -> (f32, f32) {
        (self.at(0.096, 0.076), self.stem * 1.05)
    }

    fn seven(&self) -> Vec<Path> {
        let width = self.width(7);
        let (foot, wide) = self.leg();
        let bend = (width - self.stem * 0.985, self.flat);
        vec![Path::polygon(&[
            (0.0, 0.0),
            (width, 0.0),
            (width, self.flat * 0.985),
            (foot + wide, 1.0),
            (foot, 1.0),
            bend,
            (0.0, self.flat),
        ])]
    }

    fn eight(&self) -> Vec<Path> {
        let Self { stem, flat, .. } = *self;
        let width = self.width(8);
        let middle = width / 2.0;
        let inset = self.at(0.034, 0.036);
        let right = width - inset;
        let waist = 0.470;
        let notch = self.at(0.214, 0.238);
        let half = flat * 0.92 / 2.0;
        let inner = stem * 0.96 + inset;
        vec![
            Path::from((middle, -OVER))
                .fall((right, -OVER), (right, 0.250))
                .rise((right, waist - 0.050), (width - notch, waist))
                .fall((width, waist + 0.055), (width, 0.724))
                .rise((width, 1.0 + OVER), (middle, 1.0 + OVER))
                .fall((0.0, 1.0 + OVER), (0.0, 0.724))
                .rise((0.0, waist + 0.055), (notch, waist))
                .fall((inset, waist - 0.050), (inset, 0.250))
                .rise((inset, -OVER), (middle, -OVER)),
            Path::bowl(&area(
                inner,
                flat - OVER,
                width - inner,
                waist + 0.008 - half,
            )),
            Path::bowl(&area(
                stem,
                waist + 0.008 + half,
                width - stem,
                1.0 - flat + OVER,
            )),
        ]
    }
}

/// Shapes, and what can be done with them.
pub(super) struct Shapes {
    factory: ID2D1Factory,
}

impl Shapes {
    pub(super) fn new(factory: ID2D1Factory) -> Self {
        Self { factory }
    }

    fn write(
        &self,
        fill: D2D1_FILL_MODE,
        write: impl FnOnce(&ID2D1SimplifiedGeometrySink) -> windows::core::Result<()>,
    ) -> Result<ID2D1Geometry> {
        // SAFETY: The sink is closed before the geometry is used.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.SetFillMode(fill);
            write(&sink.cast()?)?;
            sink.Close()?;
            Ok(path.cast()?)
        }
    }

    /// The first of `paths`, without what is inside of the others.
    fn paths(&self, paths: &[Path]) -> Result<ID2D1Geometry> {
        self.write(D2D1_FILL_MODE_ALTERNATE, |sink| {
            for path in paths {
                path.trace(sink, D2D1_FIGURE_BEGIN_FILLED);
                // SAFETY: Ends the figure that `trace` began.
                unsafe { sink.EndFigure(D2D1_FIGURE_END_CLOSED) };
            }
            Ok(())
        })
    }

    /// What a pen covers along `paths`: `across` wide where they go up and
    /// down, and `flat` high where they lie flat.
    fn drawn(
        &self,
        paths: &[Path],
        (across, flat): (f32, f32),
        cap: D2D1_CAP_STYLE,
    ) -> Result<ID2D1Geometry> {
        let lines = self.write(D2D1_FILL_MODE_WINDING, |sink| {
            for path in paths {
                path.trace(sink, D2D1_FIGURE_BEGIN_HOLLOW);
                let closed = path.ends_where_it_starts();
                // SAFETY: Ends the figure that `trace` began.
                unsafe {
                    sink.EndFigure(if closed {
                        D2D1_FIGURE_END_CLOSED
                    } else {
                        D2D1_FIGURE_END_OPEN
                    });
                }
            }
            Ok(())
        })?;
        let tall = |by: f32| Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: by,
            M31: 0.0,
            M32: 0.0,
        };
        // A round pen, on lines that are stretched for it and squeezed back.
        // SAFETY: The structures and the geometries live through the calls.
        unsafe {
            let stretched = self
                .factory
                .CreateTransformedGeometry(&lines, &tall(across / flat))?;
            let pen = self.factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: cap,
                    endCap: cap,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let squeeze = tall(flat / across);
            let inked = self.write(D2D1_FILL_MODE_WINDING, |sink| {
                stretched.Widen(across * EM, &pen, Some(&squeeze), TOLERANCE, sink)
            })?;
            self.write(D2D1_FILL_MODE_WINDING, |sink| {
                inked.Outline(None, TOLERANCE, sink)
            })
        }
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

    fn combine(
        &self,
        one: &ID2D1Geometry,
        other: &ID2D1Geometry,
        mode: D2D1_COMBINE_MODE,
    ) -> Result<ID2D1Geometry> {
        // SAFETY: Both geometries live through the call.
        self.write(D2D1_FILL_MODE_WINDING, |sink| unsafe {
            one.CombineWithGeometry(other, mode, None, TOLERANCE, sink)
        })
    }

    pub(super) fn join(&self, one: &ID2D1Geometry, other: &ID2D1Geometry) -> Result<ID2D1Geometry> {
        self.combine(one, other, D2D1_COMBINE_MODE_UNION)
    }

    pub(super) fn cut(&self, from: &ID2D1Geometry, what: &ID2D1Geometry) -> Result<ID2D1Geometry> {
        self.combine(from, what, D2D1_COMBINE_MODE_EXCLUDE)
    }

    /// Rounds the corners that point outwards, and the ones that point
    /// inwards.
    fn soften(&self, shape: &ID2D1Geometry, out: f32, inward: f32) -> Result<ID2D1Geometry> {
        super::corners::round(&self.factory, shape, out, inward)
    }

    /// A six drawn with a pen of this `size`. Its bowl starts behind its back, and
    /// its back does not show in the bowl.
    fn pen_six(
        &self,
        strokes: &Strokes,
        size: (f32, f32),
        cap: D2D1_CAP_STYLE,
    ) -> Result<ID2D1Geometry> {
        let lines = strokes.lines(6, 1.0);
        let [back, bowl] = [&lines[..1], &lines[1..]].map(|part| self.drawn(part, size, cap));
        let middle = strokes.middle_of_six();
        let (left, down) = (strokes.stem / 2.0, strokes.flat / 2.0 - OVER);
        let inside = Path::from((middle, down))
            .back(left, down, (middle, 1.0 - down))
            .line((middle, FAR))
            .line((FAR, FAR))
            .line((FAR, -FAR))
            .line((middle, -FAR));
        // Only as far as its bowl goes on: a cap would stick out.
        let after = self.paths(&[Path::block(&area(middle + 0.004, 0.66, FAR, FAR))])?;
        let back = self.cut(&back?, &after)?;
        let bowl = self.combine(&bowl?, &self.paths(&[inside])?, D2D1_COMBINE_MODE_INTERSECT)?;
        let at = strokes.bowl_of_six();
        let hole = area(
            at.left + size.0 / 2.0,
            at.top + size.1 / 2.0,
            at.right - size.0 / 2.0,
            at.bottom - size.1 / 2.0,
        );
        self.cut(
            &self.join(&back, &bowl)?,
            &self.paths(&[Path::oval(&hole, HOLE, HOLE)])?,
        )
    }

    /// Turned half way round, in a box `width` wide.
    fn upside_down(&self, shape: &ID2D1Geometry, width: f32) -> Result<ID2D1Geometry> {
        let turn = Matrix3x2 {
            M11: -1.0,
            M12: 0.0,
            M21: 0.0,
            M22: -1.0,
            M31: width * EM,
            M32: EM,
        };
        // SAFETY: The matrix lives through the call.
        Ok(unsafe { self.factory.CreateTransformedGeometry(shape, &turn)? }.cast()?)
    }

    /// Everything but the serifs of a digit, with sharp corners.
    fn digit(&self, strokes: &Strokes, digit: u32) -> Result<ID2D1Geometry> {
        self.turned(strokes, digit, self.paths(&strokes.digit(digit))?)
    }

    /// A nine is a six upside down.
    fn turned(&self, strokes: &Strokes, digit: u32, shape: ID2D1Geometry) -> Result<ID2D1Geometry> {
        if digit == 9 {
            self.upside_down(&shape, strokes.width(9))
        } else {
            Ok(shape)
        }
    }

    /// Where a stencil keeps its paper together.
    fn bridges(&self, strokes: &Strokes, digit: u32) -> Result<ID2D1Geometry> {
        let gap = strokes.gap();
        let upright = |x: f32, top: f32, bottom: f32| {
            Path::block(&area(x - gap / 2.0, top, x + gap / 2.0, bottom))
        };
        let width = strokes.width(digit);
        let path = match digit {
            1 => {
                let stem = width - strokes.stem;
                Path::block(&area(stem - gap, -FAR, stem, FAR))
            }
            2 => {
                let top = self.paths(&[upright(width * 0.495, -FAR, 0.36)])?;
                // Along the slanted stroke, down to the ground.
                let [outer, _, meet] = strokes.slant();
                let lean = (outer.0 - meet.0) / (meet.1 - outer.1);
                let along = |y: f32| meet.0 + (meet.1 - y) * lean;
                let wide = gap * (1.0 + lean * lean).sqrt();
                let foot = self.paths(&[Path::polygon(&[
                    (along(meet.1), meet.1),
                    (along(meet.1) + wide, meet.1 - 0.001),
                    (along(1.1) + wide, 1.1),
                    (along(1.1), 1.1),
                ])])?;
                return self.join(&top, &foot);
            }
            3 => {
                // Without the stub of the bar that is left of it.
                let middle = strokes.at(0.340, 0.402);
                let stub = area(
                    -FAR,
                    0.483 - strokes.flat * 0.46,
                    middle,
                    0.483 + strokes.flat * 0.46,
                );
                return self.join(
                    &self.paths(&[upright(middle, -FAR, FAR)])?,
                    &self.paths(&[Path::block(&stub)])?,
                );
            }
            4 => {
                let at = strokes.crossing();
                Path::block(&area(at.left - gap, -FAR, at.left, FAR))
            }
            7 => {
                let (foot, _) = strokes.leg();
                let bend = (width - strokes.stem * 0.985, strokes.flat);
                let lean = (bend.0 - foot) / (1.0 - bend.1);
                let along = |y: f32| bend.0 + (bend.1 - y) * lean;
                let wide = gap * (1.0 + lean * lean).sqrt();
                Path::polygon(&[
                    (along(-0.1) - wide, -0.1),
                    (along(-0.1), -0.1),
                    (along(bend.1), bend.1),
                    (along(bend.1) - wide, bend.1 + 0.001),
                ])
            }
            _ => upright(width / 2.0, -FAR, FAR),
        };
        self.paths(&[path])
    }

    /// A digit cut out of paper: it takes a stencil's bridges to hold what is
    /// inside of it.
    fn stencil(&self, strokes: &Strokes, digit: u32) -> Result<ID2D1Geometry> {
        let shape = self.paths(&strokes.digit(digit))?;
        if !matches!(digit, 5 | 6 | 9) {
            return self.cut(&shape, &self.bridges(strokes, digit)?);
        }
        // The bowl is cut off right beside the stem, and at the bottom, as at
        // the top of a six, in the middle.
        let gap = strokes.gap();
        let (stem, side) = strokes.lone_stem(digit);
        let middle = if digit == 5 {
            strokes.at(0.345, 0.395)
        } else {
            strokes.middle_of_six()
        };
        let block = |left: f32, top: f32, right: f32, bottom: f32| {
            self.paths(&[Path::block(&area(left, top, right, bottom))])
        };
        // Between the end of the top and the bowl, whatever the weight.
        let below = 0.302;
        let bowl = self.cut(&shape, &block(-FAR, -FAR, FAR, below)?)?;
        let bowl = self.cut(&bowl, &block(-FAR, -FAR, side + gap, 0.66)?)?;
        let whole = if digit == 5 {
            self.join(&bowl, &self.paths(&[stem])?)?
        } else {
            let bowl = self.cut(&bowl, &block(-FAR, 0.60, middle, FAR)?)?;
            self.join(&bowl, &self.paths(&[stem])?)?
        };
        let whole = self.cut(
            &whole,
            &block(middle - gap / 2.0, 0.66, middle + gap / 2.0, FAR)?,
        )?;
        if digit == 5 {
            return Ok(whole);
        }
        self.cut(
            &whole,
            &block(middle - gap / 2.0, -FAR, middle + gap / 2.0, below)?,
        )
    }

    /// The feet and the beaks of a digit, `thick` high and `long` to each
    /// side of a stem.
    fn serifs(
        &self,
        strokes: &Strokes,
        digit: u32,
        thick: f32,
        long: f32,
    ) -> Result<Vec<ID2D1Geometry>> {
        let width = strokes.width(digit);
        let foot =
            |left: f32, right: f32| Path::block(&area(left - long, 1.0 - thick, right + long, 1.0));
        let tall = strokes.flat + long * 0.95;
        let paths = match digit {
            1 => vec![foot(width - strokes.stem, width)],
            4 => {
                let at = strokes.crossing();
                vec![foot(at.left, at.right)]
            }
            2 => vec![Path::polygon(&[
                (width, 1.0),
                (width, 1.0 - tall),
                (width - thick, 1.0 - tall),
                (width - thick * 1.5, 1.0 - strokes.flat * 0.5),
            ])],
            7 => vec![Path::polygon(&[
                (0.0, 0.0),
                (0.0, tall),
                (thick, tall),
                (thick * 1.5, strokes.flat * 0.5),
                (thick * 1.5, 0.0),
            ])],
            _ => Vec::new(),
        };
        paths
            .iter()
            .map(|path| self.paths(std::slice::from_ref(path)))
            .collect()
    }

    fn numeral(&self, cut: Cut, digit: u32) -> Result<ID2D1Geometry> {
        let strokes = Strokes::of(cut);
        let Strokes { stem, flat, .. } = strokes;
        // Where strokes meet they are half as thick, and have to bear it too.
        let corner = (stem * 55.0 + 13.0).min(flat * EM * 0.20);
        let nook = corner * 0.40;
        match cut.font {
            LockClockFont::Standard => {
                self.soften(&self.digit(&strokes, digit)?, corner * 0.70, nook * 0.6)
            }
            LockClockFont::Stencil => {
                let shape = self.stencil(&strokes, digit)?;
                self.soften(&self.turned(&strokes, digit, shape)?, corner, nook)
            }
            LockClockFont::Serif | LockClockFont::Slab => {
                let serif = cut.font == LockClockFont::Serif;
                let (thick, long) = if serif {
                    (flat * 0.92, strokes.at(0.095, 0.105))
                } else {
                    (flat * 0.90, strokes.at(0.100, 0.092))
                };
                let whole = self
                    .serifs(&strokes, digit, thick, long)?
                    .iter()
                    .try_fold(self.digit(&strokes, digit)?, |whole, serif| {
                        self.join(&whole, serif)
                    })?;
                if serif && matches!(digit, 1 | 2 | 7) {
                    // They grow out of their stems.
                    self.soften(&whole, corner, stem * 150.0 + 6.0)
                } else if serif {
                    self.soften(&whole, corner, nook)
                } else {
                    self.soften(&whole, corner * 0.70, nook * 0.6)
                }
            }
            LockClockFont::Rounded => {
                if matches!(digit, 6 | 9) {
                    let six = self.soften(&self.paths(&strokes.round_six())?, 0.0, nook * 0.6)?;
                    return self.turned(&strokes, digit, six);
                }
                let lines = strokes.lines(digit, 0.0);
                let shape = self.drawn(&lines, (stem, flat), D2D1_CAP_STYLE_ROUND)?;
                self.turned(&strokes, digit, shape)
            }
            LockClockFont::Rails => {
                let space = (stem * BETWEEN_RAILS, flat * BETWEEN_RAILS);
                let (whole, between) = if matches!(digit, 6 | 9) {
                    (
                        self.pen_six(&strokes, (stem, flat), D2D1_CAP_STYLE_FLAT)?,
                        self.pen_six(&strokes, space, D2D1_CAP_STYLE_SQUARE)?,
                    )
                } else {
                    let lines = strokes.lines(digit, 1.0);
                    (
                        self.drawn(&lines, (stem, flat), D2D1_CAP_STYLE_FLAT)?,
                        self.drawn(&lines, space, D2D1_CAP_STYLE_SQUARE)?,
                    )
                };
                let mut rails = self.cut(&whole, &between)?;
                if matches!(digit, 6 | 9) {
                    // The end of its arm is level.
                    let [_, (_, end)] = strokes.end_of_arm();
                    let below = area(strokes.middle_of_six(), end, FAR, end + 0.06);
                    rails = self.cut(&rails, &self.paths(&[Path::block(&below)])?)?;
                }
                if digit == 7 {
                    // Its leg is slanted, but it stands on the ground.
                    let ground = area(-FAR, 1.0, FAR, FAR);
                    rails = self.cut(&rails, &self.paths(&[Path::block(&ground)])?)?;
                }
                let end = flat * EM * (1.0 - BETWEEN_RAILS) * 0.10;
                self.turned(&strokes, digit, self.soften(&rails, end, 0.5)?)
            }
        }
    }

    fn colon(&self, cut: Cut) -> Result<ID2D1Geometry> {
        let strokes = Strokes::of(cut);
        let dot = strokes.dot();
        let dots = |inset: f32| {
            let paths = DOTS.map(|middle| {
                // SAFETY: The structure lives through the call.
                let disc = unsafe {
                    self.factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
                        point: Vector2::new(dot / 2.0 * EM, middle * EM),
                        radiusX: (dot / 2.0 - inset) * EM,
                        radiusY: (dot / 2.0 - inset) * EM,
                    })
                };
                anyhow::Ok(disc?.cast::<ID2D1Geometry>()?)
            });
            let [upper, lower] = paths;
            self.join(&upper?, &lower?)
        };
        if cut.font == LockClockFont::Rails {
            self.cut(&dots(0.0)?, &dots(dot * (1.0 - BETWEEN_RAILS) / 2.0)?)
        } else {
            dots(0.0)
        }
    }
}

/// How wide a sign of a time is, a digit or the colon, for numerals of height
/// one.
#[must_use]
pub fn sign_width(face: impl Into<Face>, sign: char) -> f32 {
    let cut = match face.into() {
        Face::Cut(cut) => cut,
        Face::Tall => return tall::width(sign),
    };
    let strokes = Strokes::of(cut);
    let Some(digit) = sign.to_digit(10) else {
        return strokes.dot();
    };
    let foot = match (cut.font, digit) {
        (LockClockFont::Serif, 1) => strokes.at(0.095, 0.105),
        (LockClockFont::Slab, 1) => strokes.at(0.100, 0.092),
        _ => 0.0,
    };
    strokes.width(digit) + foot
}

/// The space between two signs.
#[must_use]
pub fn sign_space(face: impl Into<Face>) -> f32 {
    match face.into() {
        Face::Cut(cut) => Strokes::of(cut).space(),
        Face::Tall => tall::SPACE,
    }
}

/// The outlines in use. Finding one takes longer than drawing it, and how clear
/// the glass is does not change them.
#[derive(Clone, Default)]
pub struct Outlines(RefCell<Vec<(Face, char, ID2D1Geometry)>>);

impl Outlines {
    /// Enough for the signs of the styles that mix two weights. A slider goes
    /// through far more on its way.
    const MOST: usize = 48;

    /// See [`sign_shape`]; always from the same `factory`.
    pub fn of(
        &self,
        factory: &ID2D1Factory,
        face: impl Into<Face>,
        sign: char,
    ) -> Result<ID2D1Geometry> {
        let face = face.into();
        let known = &mut *self.0.borrow_mut();
        if let Some((.., shape)) = known
            .iter()
            .find(|(of, drawn, _)| (*of, *drawn) == (face, sign))
        {
            return Ok(shape.clone());
        }
        let shape = sign_shape(factory, face, sign)?;
        if known.len() == Self::MOST {
            known.clear();
        }
        known.push((face, sign, shape.clone()));
        Ok(shape)
    }
}

/// The outline of a digit, or of the colon.
pub fn sign_shape(
    factory: &ID2D1Factory,
    face: impl Into<Face>,
    sign: char,
) -> Result<ID2D1Geometry> {
    let shapes = Shapes::new(factory.clone());
    match (face.into(), sign.to_digit(10)) {
        (Face::Tall, _) => shapes.tall(sign),
        (Face::Cut(cut), Some(digit)) => shapes.numeral(cut, digit),
        (Face::Cut(cut), None) => shapes.colon(cut),
    }
}

/// What two shapes have in common, with the second one moved to the right `by`.
pub fn shared(
    factory: &ID2D1Factory,
    one: &ID2D1Geometry,
    other: &ID2D1Geometry,
    by: f32,
) -> Result<ID2D1Geometry> {
    let shapes = Shapes::new(factory.clone());
    // SAFETY: The matrix lives through the call.
    let moved =
        unsafe { factory.CreateTransformedGeometry(other, &Matrix3x2::translation(by, 0.0))? };
    shapes.combine(one, &moved.cast()?, D2D1_COMBINE_MODE_INTERSECT)
}

/// What is left of a shape up to `right`.
#[cfg(test)]
pub fn up_to(factory: &ID2D1Factory, shape: &ID2D1Geometry, right: f32) -> Result<ID2D1Geometry> {
    let shapes = Shapes::new(factory.clone());
    let all = area(-FAR, -FAR, right / EM, FAR);
    let page = shapes.paths(&[Path::block(&all)])?;
    shapes.combine(shape, &page, D2D1_COMBINE_MODE_INTERSECT)
}

/// The part of `shape` that shows once it is moved by `by` and laid over
/// itself: the edges that face the other way.
pub fn facing(factory: &ID2D1Factory, shape: &ID2D1Geometry, by: Point) -> Result<ID2D1Geometry> {
    let shapes = Shapes::new(factory.clone());
    // SAFETY: The matrix lives through the call.
    let moved =
        unsafe { factory.CreateTransformedGeometry(shape, &Matrix3x2::translation(by.0, by.1))? };
    shapes.cut(shape, &moved.cast()?)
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
        for font in LockClockFont::ALL {
            for weight in [0, 25, 50, 75, 100] {
                let cut = Cut { font, weight };
                for sign in "0123456789:".chars() {
                    let shape = sign_shape(&factory, cut, sign)?;
                    // SAFETY: Only measures the shape.
                    let bounds = unsafe { shape.GetBounds(None)? };
                    let told = format!("{cut:?} {sign}: {bounds:?}");
                    // Rounded corners and the cut down the middle take a little.
                    let near = |found: f32, expected: f32| (found - expected).abs() < 30.0;
                    assert!(near(bounds.left, 0.0), "{told}");
                    assert!(near(bounds.right, sign_width(cut, sign) * EM), "{told}");
                    if sign != ':' {
                        assert!(near(bounds.top, 0.0), "{told}");
                        assert!(near(bounds.bottom, EM), "{told}");
                    }
                }
            }
        }
        for sign in "0123456789:".chars() {
            let shape = sign_shape(&factory, Face::Tall, sign)?;
            // SAFETY: Only measures the shape.
            let bounds = unsafe { shape.GetBounds(None)? };
            let told = format!("{sign}: {bounds:?}");
            let near = |found: f32, expected: f32| (found - expected).abs() < 8.0;
            assert!(near(bounds.left, 0.0), "{told}");
            assert!(
                near(bounds.right, sign_width(Face::Tall, sign) * EM),
                "{told}"
            );
            if sign != ':' {
                assert!(near(bounds.top, 0.0), "{told}");
                assert!(near(bounds.bottom, EM), "{told}");
            }
        }
        Ok(())
    }

    /// Wherever the slider stands: a shape that lost a part, or filled a hole,
    /// would jump between two steps.
    #[test]
    fn every_step_of_the_thickness_should_be_a_small_one() -> Result<()> {
        // SAFETY: A private factory; the shapes are only measured.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let mut jumps = Vec::new();
        for font in LockClockFont::ALL {
            for sign in "0123456789".chars() {
                let mut last: Option<f32> = None;
                for weight in 0..=100 {
                    let shape = sign_shape(&factory, Cut { font, weight }, sign)?;
                    // SAFETY: Only measures the shape.
                    let area = unsafe { shape.ComputeArea(None, 0.1)? };
                    if let Some(last) = last {
                        let more = area / last - 1.0;
                        if !(-0.002..0.07).contains(&more) {
                            jumps.push(format!("{font:?} {sign} at {weight}: {more:.3}"));
                        }
                    }
                    last = Some(area);
                }
            }
        }
        assert!(jumps.is_empty(), "{jumps:#?}");
        Ok(())
    }

    /// Where its outline is, measured in the two pictures its user sent, a six
    /// for every font and a nine for the arm of the rounded one, here turned: how
    /// far down, and then each edge from the left, in parts of its height.
    #[test]
    fn six_should_be_the_one_its_user_chose() -> Result<()> {
        type Rows = [(f32, &'static [f32]); 7];
        const SIX: Rows = [
            (0.18, &[0.075, 0.296, 0.498, 0.720]),
            (0.28, &[0.031, 0.219]),
            (0.42, &[0.004, 0.185, 0.244, 0.654]),
            (0.56, &[0.001, 0.245, 0.540, 0.745]),
            (0.66, &[0.012, 0.210, 0.574, 0.760]),
            (0.78, &[0.050, 0.249, 0.536, 0.740]),
            (0.92, &[0.154, 0.640]),
        ];
        const ROUNDED_ARM: Rows = [
            (0.06, &[0.184, 0.613]),
            (0.10, &[0.135, 0.662]),
            (0.18, &[0.075, 0.269, 0.516, 0.712]),
            (0.20, &[0.064, 0.248, 0.537, 0.715]),
            (0.21, &[0.059, 0.240, 0.546, 0.715]),
            (0.24, &[0.046, 0.219, 0.571, 0.710]),
            (0.26, &[0.038, 0.209, 0.592, 0.695]),
        ];
        // SAFETY: A private factory; the shape is only measured.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let tall = 1.0 + 2.0 * OVER;
        for (font, weight, rows) in [
            (LockClockFont::Standard, 58, SIX),
            (LockClockFont::Rounded, 50, ROUNDED_ARM),
        ] {
            let six = sign_shape(&factory, Cut { font, weight }, '6')?;
            for (down, edges) in rows {
                for (at, edge) in edges.iter().enumerate() {
                    for (beside, filled) in [(-0.008, at % 2 == 1), (0.008, at % 2 == 0)] {
                        let point =
                            Vector2::new((edge + beside) * tall * EM, (down * tall - OVER) * EM);
                        // SAFETY: Only measures the shape.
                        let found = unsafe { six.FillContainsPoint(point, None, 0.1)? };
                        assert_eq!(
                            found.as_bool(),
                            filled,
                            "{font:?}: {down} down, beside {edge}"
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn outlines_should_be_kept_and_not_pile_up() -> Result<()> {
        // SAFETY: A private factory; nothing is drawn.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let outlines = Outlines::default();
        let cut = |weight| Cut {
            font: LockClockFont::Serif,
            weight,
        };
        let first = outlines.of(&factory, cut(50), '6')?;
        assert_eq!(outlines.of(&factory, cut(50), '6')?, first);
        assert_ne!(outlines.of(&factory, cut(50), '9')?, first);
        assert_ne!(outlines.of(&factory, cut(51), '6')?, first);
        // Those of two weights are kept side by side, and never too many.
        assert_eq!(outlines.of(&factory, cut(50), '6')?, first);
        for weight in 0..100 {
            outlines.of(&factory, cut(weight), '1')?;
            assert!(outlines.0.borrow().len() <= Outlines::MOST);
        }
        Ok(())
    }

    #[test]
    fn a_heavier_numeral_should_be_wider_and_thicker() {
        for font in LockClockFont::ALL {
            let at = |weight| Strokes::of(Cut { font, weight });
            assert!(at(0).stem < at(50).stem && at(50).stem < at(100).stem);
            assert!(at(0).flat < at(50).flat && at(50).flat < at(100).flat);
            for digit in 0..10 {
                assert!(
                    at(0).width(digit) < at(100).width(digit),
                    "{font:?} {digit}"
                );
            }
            // More than all the way is all the way.
            assert_eq!(at(100).stem, at(200).stem);
        }
    }
}
