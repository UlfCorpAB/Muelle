//! How the lock-screen clock is laid out in each style: where every sign of the
//! time goes, and the lines of the date. All of it is in heights of the
//! numerals, from the top left corner of the whole clock to the right, and down
//! from the top of the numerals.
use super::super::numerals::{Cut, Face, sign_space, sign_width};
use super::{Design, measures};
use muelle_config::{LockClockFont, LockClockStyle};
use std::f32::consts::{FRAC_PI_2, PI};

/// Which side of the clock stays in place while its width changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Middle,
    Right,
}

impl Align {
    /// Where something starts that leaves this much free.
    fn of(self, free: f32) -> f32 {
        match self {
            Self::Left => 0.0,
            Self::Middle => free / 2.0,
            Self::Right => free,
        }
    }
}

/// What a part of the time shows of its sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Whole,
    /// Solid, over the whole one: as much of it as the hour has passed.
    Passed,
    /// What it has in common with the next one, which lies over it.
    Shared(char),
}

/// A part of the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub sign: char,
    /// From the right, where the minutes always are.
    pub place: usize,
    pub part: Part,
}

impl Piece {
    /// Whether the two stand for the same part of the time, whatever it is.
    pub fn stands_for(self, other: Self) -> bool {
        self.place == other.place
            && std::mem::discriminant(&self.part) == std::mem::discriminant(&other.part)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub piece: Piece,
    pub x: f32,
    pub y: f32,
}

/// A line of the date.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub x: f32,
    pub baseline: f32,
}

/// A whole clock.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub signs: Vec<Placed>,
    pub lines: Vec<Line>,
    pub width: f32,
    /// Where the time starts, and how wide it is.
    pub time: (f32, f32),
}

/// The large hour's minutes, next to it, and how far away they are.
const SMALL: f32 = 0.4545;
const BESIDE: f32 = 0.091;
/// The baseline of the weekday there. The date is on the same line as the hour.
const WEEKDAY: f32 = 0.792;
/// From the hours down to the minutes under them.
pub(super) const ROW: f32 = 1.143;

/// The ring: how wide and how tall it is, how far its marks reach in from there,
/// how thick they are, and its corners. In heights of the numerals in it.
pub(super) const RING: (f32, f32) = (4.629, 2.771);
pub(super) const MARK: (f32, f32) = (0.164, 0.043);
const CORNER: f32 = 0.743;

const fn cut(font: LockClockFont, weight: u8) -> Face {
    Face::Cut(Cut { font, weight })
}

impl Design {
    /// What a sign is cut from. Not for the styles that draw each of them in a
    /// way of their own.
    pub(super) fn face(self, place: usize) -> Option<Face> {
        use LockClockFont::{Rounded, Standard};
        Some(match self.style {
            LockClockStyle::Glass | LockClockStyle::Frosted => self.cut.into(),
            // Small ones are a little lighter, to look equally thick.
            LockClockStyle::Hour if place < 2 => cut(Standard, 70),
            LockClockStyle::Hour | LockClockStyle::Passing => cut(Standard, 80),
            LockClockStyle::Stack => cut(Standard, 90),
            LockClockStyle::Ring => cut(Standard, 70),
            LockClockStyle::Layers => cut(Rounded, 90),
            LockClockStyle::Tall => Face::Tall,
            LockClockStyle::Flip | LockClockStyle::Horizon | LockClockStyle::Bricks => return None,
        })
    }

    /// How tall a sign is.
    pub(super) const fn tall(self, place: usize) -> f32 {
        match self.style {
            LockClockStyle::Hour if place < 2 => SMALL,
            _ => 1.0,
        }
    }

    pub(super) fn sign_width(self, sign: char, place: usize) -> f32 {
        let measures = measures(self.style);
        match self.face(place) {
            Some(face) => sign_width(face, sign) * self.tall(place),
            None if sign.is_ascii_digit() => measures.digit,
            None => measures.colon,
        }
    }

    /// Between two signs.
    fn space(self, place: usize) -> f32 {
        match self.style {
            LockClockStyle::Glass | LockClockStyle::Frosted => sign_space(self.cut),
            LockClockStyle::Tall => sign_space(Face::Tall),
            style => measures(style).space * self.tall(place),
        }
    }

    /// Lines some of the signs of a time up from `x` on. Says where they end.
    fn line_up(self, signs: &mut Vec<Placed>, of: &[(char, usize)], x: f32, y: f32) -> f32 {
        let mut end = x;
        for (index, &(sign, place)) in of.iter().enumerate() {
            let x = if index > 0 {
                end + self.space(place)
            } else {
                x
            };
            end = x + self.sign_width(sign, place);
            let mut put = |part| {
                let piece = Piece { sign, place, part };
                signs.push(Placed { piece, x, y });
            };
            put(Part::Whole);
            match (self.style, of.get(index + 1)) {
                (LockClockStyle::Passing, _) => put(Part::Passed),
                (LockClockStyle::Layers, Some(&(next, _))) => put(Part::Shared(next)),
                _ => {}
            }
        }
        end
    }

    /// How far right of a sign the next one starts that lies over it.
    pub(super) fn step(self, sign: char, place: usize) -> f32 {
        self.sign_width(sign, place) + self.space(place)
    }

    /// Lays a time such as "9:41" out with the lines of its date, which are
    /// this wide.
    #[must_use]
    pub fn block(self, align: Align, time: &str, lines: &[f32]) -> Block {
        let count = time.chars().count();
        let signs: Vec<(char, usize)> = time
            .chars()
            .enumerate()
            .map(|(index, sign)| (sign, count - 1 - index))
            .collect();
        let digits: Vec<_> = signs
            .iter()
            .copied()
            .filter(|(sign, _)| sign.is_ascii_digit())
            .collect();
        let (hours, minutes) = digits.split_at(digits.len().saturating_sub(2));
        let first = lines.first().copied().unwrap_or(0.0);
        let baseline = -measures(self.style).gap;
        let mut block = Block::default();
        let out = &mut block.signs;
        match self.style {
            LockClockStyle::Hour => {
                let left = self.line_up(out, hours, 0.0, 0.0) + BESIDE;
                let end = self.line_up(out, minutes, left, 0.0);
                let broad = lines.iter().copied().fold(0.0, f32::max);
                block.width = end.max(left + broad);
                block.time = (0.0, block.width);
                block.lines = lines
                    .iter()
                    .zip([WEEKDAY, 1.0])
                    .map(|(_, baseline)| Line { x: left, baseline })
                    .collect();
            }
            LockClockStyle::Stack => {
                let over = self.line_up(out, hours, 0.0, 0.0);
                let above = out.len();
                let under = self.line_up(out, minutes, 0.0, ROW);
                let width = first.max(over).max(under);
                for (index, sign) in out.iter_mut().enumerate() {
                    sign.x += align.of(width - if index < above { over } else { under });
                }
                block.width = width;
                block.time = (0.0, width);
                block.lines = lines
                    .iter()
                    .map(|line| Line {
                        x: align.of(width - line),
                        baseline,
                    })
                    .collect();
            }
            style => {
                let time = if style == LockClockStyle::Layers {
                    &digits
                } else {
                    &signs
                };
                let wide = self.line_up(out, time, 0.0, 0.0);
                block.width = match style {
                    LockClockStyle::Ring => RING.0,
                    _ if style.is_plain() => wide.max(first),
                    _ => wide,
                };
                let left = (block.width - wide) / 2.0;
                for sign in out {
                    sign.x += left;
                }
                block.time = (left, wide);
                // The date belongs to the numerals in these, in the middle over
                // them, however the clock is aligned.
                let align = if style.is_plain() || style == LockClockStyle::Horizon {
                    Align::Middle
                } else {
                    align
                };
                block.lines = lines
                    .iter()
                    .map(|line| Line {
                        x: align.of(block.width - line),
                        baseline,
                    })
                    .collect();
            }
        }
        block
    }
}

/// How wide the widest time is, with its date.
#[must_use]
pub fn widest(design: Design) -> f32 {
    let date = [measures(design.style).broad; 2];
    ('0'..='9')
        .map(|digit| format!("{digit}{digit}:{digit}{digit}"))
        .map(|time| design.block(Align::Left, &time, &date).width)
        .fold(0.0, f32::max)
}

/// The same at any thickness. The window is that wide, so that it stays where it
/// is while the thickness changes: Windows moves a window a frame before what
/// changed inside of it shows.
#[must_use]
pub fn widest_of_all(design: Design) -> f32 {
    let at = |weight| {
        let cut = Cut {
            weight,
            ..design.cut
        };
        widest(Design { cut, ..design })
    };
    widest(design).max(at(0)).max(at(100))
}

/// The middle of a minute's mark in the ring, from the ring's top left corner,
/// and the way out of the ring there. They go around clockwise from the top,
/// equally far from each other.
#[must_use]
pub(super) fn mark(minute: u16) -> ((f32, f32), f32) {
    let edge = MARK.0 / 2.0;
    // Of the line that all their middles are on.
    let (wide, tall) = (RING.0 - MARK.0, RING.1 - MARK.0);
    let (across, down) = (wide / 2.0 - CORNER, tall / 2.0 - CORNER);
    let bend = CORNER * FRAC_PI_2;
    let quarter = across + bend + down;
    let along = quarter * 4.0 * f32::from(minute % 60) / 60.0;
    // Every quarter mirrors the one before it.
    let side = (along / quarter) as u32;
    let rest = along - quarter * side as f32;
    let back = side % 2 == 1;
    let rest = if back { quarter - rest } else { rest };
    // From the middle of the ring, up and to the right.
    let (x, y, angle) = if rest < across {
        (rest, tall / 2.0, 0.0)
    } else if rest < across + bend {
        let turn = (rest - across) / CORNER;
        (
            across + CORNER * turn.sin(),
            down + CORNER * turn.cos(),
            turn,
        )
    } else {
        (wide / 2.0, down - (rest - across - bend), FRAC_PI_2)
    };
    let (x, y, angle) = match side {
        0 => (x, -y, angle),
        1 => (x, y, PI - angle),
        2 => (-x, y, PI + angle),
        _ => (-x, -y, -angle),
    };
    ((edge + wide / 2.0 + x, edge + tall / 2.0 + y), angle)
}
