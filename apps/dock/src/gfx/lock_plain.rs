//! The styles of the lock-screen clock in one plain ink, after Apple's own
//! guidance: a sans-serif typeface in medium to bold, no shadows, frames or
//! ornaments, and one colour at most, with a meaning. What matters less is
//! frosted glass in the same shape instead of another colour.
//!
//! The ink is white, or nearly black on a bright wallpaper.
use super::super::numerals::shared;
use super::faces::{MARK, Part, Piece, RING, mark};
use super::*;

/// Of what is secondary, next to the ink itself.
const QUIET: f32 = 0.70;
/// How much ink there is on the glass of the quiet signs. Without glass behind
/// them they need more.
const STACKED: f32 = 0.50;
const AHEAD: f32 = 0.30;
const LAYERED: f32 = 0.48;
const PLAINER: f32 = 0.14;
/// Of the marks of the minutes to come.
const TO_COME: f32 = 0.30;

/// The ring around the time: first what stays, then the minutes that have
/// passed, and the one it is.
pub struct RingArt {
    /// All of it, quiet, and the passed minutes over it.
    pub still: CompositionSurfaceBrush,
    pub passed: CompositionSurfaceBrush,
    pub width: f32,
    pub height: f32,
    /// From the top of the numerals up to the top of the drawing, and from the
    /// left of the clock.
    pub over: f32,
    pub room: f32,
    pub now: CompositionSurfaceBrush,
    /// A square, and where it is in the drawing.
    pub side: f32,
    pub at: (f32, f32),
}

impl Design {
    /// The ink, or as much of it as `alpha` on what is behind.
    pub(super) const fn ink(self, alpha: f32) -> D2D1_COLOR_F {
        if !self.dark {
            return white(alpha);
        }
        if alpha < 1.0 {
            rgb(0.078, 0.078, 0.094, alpha)
        } else {
            rgb(0.114, 0.114, 0.122, 1.0)
        }
    }

    /// Of a line of the date.
    pub(super) fn date_ink(self, line: usize) -> D2D1_COLOR_F {
        let quiet = self.style == LockClockStyle::Hour && line > 0;
        self.ink(if quiet { QUIET } else { 1.0 })
    }

    /// The minute it is: the one thing in colour.
    const fn accent(self) -> D2D1_COLOR_F {
        if self.dark {
            rgb(1.0, 0.541, 0.0, 1.0)
        } else {
            rgb(1.0, 0.624, 0.039, 1.0)
        }
    }

    /// How much ink a part of the time has if it is of glass, and otherwise
    /// nothing.
    fn on_glass(self, piece: Piece) -> Option<f32> {
        match (self.style, piece.part) {
            (LockClockStyle::Stack, _) if piece.place < 2 => Some(STACKED),
            (LockClockStyle::Passing, Part::Whole) => Some(AHEAD),
            (LockClockStyle::Layers, Part::Whole) => Some(LAYERED),
            _ => None,
        }
    }
}

/// A part of the time, and how much ink is on it. `true`: on glass.
pub(super) fn plain_sign(
    gfx: &Gfx,
    design: Design,
    piece: Piece,
    height: f32,
    glass: bool,
) -> Result<(Sign, f32, bool)> {
    let face = design.face(piece.place).context("a style without one")?;
    // SAFETY: The device is live.
    let factory = unsafe { gfx._d2d.GetFactory()? };
    let mut shape = gfx.outlines.of(&factory, face, piece.sign)?;
    if let Part::Shared(next) = piece.part {
        let next = gfx.outlines.of(&factory, face, next)?;
        let by = design.step(piece.sign, piece.place) * EM;
        shape = shared(&factory, &shape, &next, by)?;
    }
    let sign = Sign::cut(
        &factory,
        &shape,
        Cell {
            width: design.sign_width(piece.sign, piece.place) * height,
            height: design.tall(piece.place) * height,
            room: lock_room(design.style, height),
        },
    )?;
    Ok(match design.on_glass(piece) {
        Some(ink) if glass => (sign, ink, true),
        Some(ink) => (sign, ink + PLAINER, false),
        None => (sign, 1.0, false),
    })
}

/// The shape of one mark of the ring, in a drawing with `room` around the ring.
fn mark_shape(
    dc: &ID2D1DeviceContext,
    minute: u16,
    (left, top): (f32, f32),
    height: f32,
) -> Result<ID2D1Geometry> {
    let ((x, y), turn) = mark(minute);
    let (long, thick) = (MARK.0 * height, MARK.1 * height);
    let rect = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: -thick / 2.0,
            top: -long / 2.0,
            right: thick / 2.0,
            bottom: long / 2.0,
        },
        radiusX: thick / 2.0,
        radiusY: thick / 2.0,
    };
    let (sin, cos) = turn.sin_cos();
    let place = Matrix3x2 {
        M11: cos,
        M12: sin,
        M21: -sin,
        M22: cos,
        M31: left + x * height,
        M32: top + y * height,
    };
    // SAFETY: The structures live through the calls.
    unsafe {
        let factory = dc.GetFactory()?;
        let mark = factory.CreateRoundedRectangleGeometry(&rect)?;
        Ok(factory.CreateTransformedGeometry(&mark, &place)?.cast()?)
    }
}

/// Some of the minutes, for numerals `height` pixels tall.
pub(super) fn paint_marks(
    dc: &ID2D1DeviceContext,
    minutes: std::ops::Range<u16>,
    from: (f32, f32),
    height: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    for minute in minutes {
        fill(dc, &mark_shape(dc, minute, from, height)?, color)?;
    }
    Ok(())
}

impl Design {
    pub(super) const fn to_come(self) -> D2D1_COLOR_F {
        self.ink(TO_COME)
    }

    pub(super) const fn now(self) -> D2D1_COLOR_F {
        self.accent()
    }
}

impl Gfx {
    /// The ring at a minute of the hour, for the style that has one.
    pub fn lock_ring(&self, design: Design, minute: u16, height: f32) -> Result<Option<RingArt>> {
        if design.style != LockClockStyle::Ring {
            return Ok(None);
        }
        let room = lock_room(design.style, height);
        let whole = |part: f32| (part * height + room * 2.0).ceil() as u32;
        let (width, tall) = (whole(RING.0), whole(RING.1));
        let all = |minutes: std::ops::Range<u16>, color| {
            self.draw(width, tall, |dc| {
                paint_marks(dc, minutes, (room, room), height, color)
            })
        };
        let side = (MARK.0 * height * 1.25).ceil();
        let ((x, y), _) = mark(minute);
        let at = |part: f32| (room + part * height - side / 2.0).floor();
        let (left, top) = (at(x), at(y));
        Ok(Some(RingArt {
            still: all(0..60, design.to_come())?,
            passed: all(0..minute, design.ink(1.0))?,
            width: width as f32,
            height: tall as f32,
            over: measures(design.style).over * height + room,
            room,
            now: self.draw(side as u32, side as u32, |dc| {
                let from = (room - left, room - top);
                paint_marks(dc, minute..minute + 1, from, height, design.now())
            })?,
            side,
            at: (left, top),
        }))
    }
}
