//! The styles of the lock-screen clock other than glass. Each one draws a
//! sign of the time as what lies under every sign (its shadow, its glow) and
//! the sign itself. Measures are parts of the numerals' height.
use super::{super::numerals::Shapes, *};
use muelle_config::LockClockStyle;
use windows::Win32::Graphics::{
    Direct2D::{
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_FLAT, D2D1_DASH_STYLE_CUSTOM,
        ID2D1StrokeStyle,
    },
    DirectWrite::{
        DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_LIGHT,
        DWRITE_FONT_WEIGHT_SEMI_LIGHT, DWRITE_OVERHANG_METRICS,
    },
};

/// Where the two dots of a colon are, down from the top.
const DOTS: [f32; 2] = [0.29, 0.71];

/// A sign, and its place in the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub sign: char,
    /// From the right, where the minutes always are.
    pub place: usize,
}

/// A sign's place in its drawing.
#[derive(Clone, Copy)]
pub(super) struct Cell {
    pub width: f32,
    pub height: f32,
    pub room: f32,
}

impl Cell {
    pub fn whole(&self) -> (u32, u32) {
        (
            (self.width + self.room * 2.0).ceil() as u32,
            (self.height + self.room * 2.0).ceil() as u32,
        )
    }

    fn at(&self, x: f32, y: f32) -> Vector2 {
        Vector2::new(self.room + x * self.height, self.room + y * self.height)
    }
}

pub(super) struct Page<'a> {
    pub gfx: &'a Gfx,
    pub dc: &'a ID2D1DeviceContext,
    pub cell: Cell,
    shapes: Shapes,
    pen: ID2D1StrokeStyle,
}

impl<'a> Page<'a> {
    pub fn new(gfx: &'a Gfx, dc: &'a ID2D1DeviceContext, cell: Cell) -> Result<Self> {
        // SAFETY: The device is live, and the properties through their call.
        let (factory, pen) = unsafe {
            let factory = dc.GetFactory()?;
            let pen = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            (factory, pen)
        };
        Ok(Self {
            gfx,
            dc,
            cell,
            shapes: Shapes::new(factory),
            pen,
        })
    }

    /// Of the numerals' height, in pixels.
    fn px(&self, part: f32) -> f32 {
        part * self.cell.height
    }

    fn factory(&self) -> Result<windows::Win32::Graphics::Direct2D::ID2D1Factory> {
        // SAFETY: The device is live.
        Ok(unsafe { self.dc.GetFactory()? })
    }

    fn trace(
        &self,
        dc: &ID2D1DeviceContext,
        line: &ID2D1Geometry,
        width: f32,
        color: D2D1_COLOR_F,
    ) -> Result<()> {
        // SAFETY: The brush, the line and the pen live through the call.
        unsafe {
            let ink = dc.CreateSolidColorBrush(&color, None)?;
            dc.DrawGeometry(line, &ink, width, &self.pen);
        }
        Ok(())
    }
}

fn disc(dc: &ID2D1DeviceContext, at: Vector2, radius: f32, color: D2D1_COLOR_F) -> Result<()> {
    // SAFETY: The brush and the structure live through the call.
    unsafe {
        let ink = dc.CreateSolidColorBrush(&color, None)?;
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: at,
                radiusX: radius,
                radiusY: radius,
            },
            &ink,
        );
    }
    Ok(())
}

fn plate(dc: &ID2D1DeviceContext, at: D2D_RECT_F, radius: f32, ink: &ID2D1Brush, rim: Option<f32>) {
    let rect = D2D1_ROUNDED_RECT {
        rect: at,
        radiusX: radius,
        radiusY: radius,
    };
    // SAFETY: The structure and the brush live through the calls.
    unsafe {
        match rim {
            Some(width) => dc.DrawRoundedRectangle(&rect, ink, width, None),
            None => dc.FillRoundedRectangle(&rect, ink),
        }
    }
}

fn solid(dc: &ID2D1DeviceContext, color: D2D1_COLOR_F) -> Result<ID2D1Brush> {
    // SAFETY: The color lives through the call.
    Ok(unsafe { dc.CreateSolidColorBrush(&color, None)? }.cast()?)
}

const fn tint(color: (f32, f32, f32), alpha: f32) -> D2D1_COLOR_F {
    rgb(color.0, color.1, color.2, alpha)
}

/// `color` with some white (above nought) or black in it.
fn shade((r, g, b): (f32, f32, f32), by: f32) -> (f32, f32, f32) {
    let to = if by > 0.0 { 1.0 } else { 0.0 };
    let mix = |part: f32| part + (to - part) * by.abs();
    (mix(r), mix(g), mix(b))
}

/// What lies under every sign.
pub(super) fn paint_under(page: &Page, style: LockClockStyle, piece: Piece) -> Result<()> {
    match style {
        LockClockStyle::Flip => flip_shadow(page, piece),
        LockClockStyle::Horizon => thin_shadow(page, piece),
        LockClockStyle::Bricks => brick_shadow(page, piece),
        LockClockStyle::Glass | LockClockStyle::Frosted => Ok(()),
    }
}

/// The sign itself.
pub(super) fn paint_over(page: &Page, style: LockClockStyle, piece: Piece) -> Result<()> {
    match style {
        LockClockStyle::Flip => flip_card(page, piece),
        LockClockStyle::Horizon => thin_sign(page, piece, page.dc, white(0.97)),
        LockClockStyle::Bricks => bricks(page, piece),
        LockClockStyle::Glass | LockClockStyle::Frosted => Ok(()),
    }
}

/* ------------------------------------------------------------------ Flip */

const CARD_CORNER: f32 = 0.085;
/// Half of the gap between the two halves of a card.
const SEAM: f32 = 0.006;

fn card(page: &Page) -> D2D_RECT_F {
    let Cell {
        width,
        height,
        room,
    } = page.cell;
    D2D_RECT_F {
        left: room,
        top: room,
        right: room + width,
        bottom: room + height,
    }
}

fn flip_shadow(page: &Page, piece: Piece) -> Result<()> {
    if !piece.sign.is_ascii_digit() {
        return paint_shadow(page.dc, page.px(0.02), |dc| {
            for part in DOTS {
                let x = page.cell.width / 2.0 / page.cell.height;
                disc(
                    dc,
                    page.cell.at(x, part + 0.01),
                    page.px(0.05),
                    rgb(0.0, 0.0, 0.0, 0.5),
                )?;
            }
            Ok(())
        });
    }
    for (spread, down, alpha) in [(0.045, 0.045, 0.42), (0.012, 0.010, 0.45)] {
        paint_shadow(page.dc, page.px(spread), |dc| {
            let mut at = card(page);
            at.top += page.px(down);
            at.bottom += page.px(down);
            plate(
                dc,
                at,
                page.px(CARD_CORNER),
                &solid(dc, rgb(0.0, 0.0, 0.0, alpha))?,
                None,
            );
            Ok(())
        })?;
    }
    Ok(())
}

fn flip_card(page: &Page, piece: Piece) -> Result<()> {
    let dc = page.dc;
    if !piece.sign.is_ascii_digit() {
        for part in DOTS {
            let x = page.cell.width / 2.0 / page.cell.height;
            disc(
                dc,
                page.cell.at(x, part),
                page.px(0.046),
                rgb(0.95, 0.94, 0.90, 1.0),
            )?;
        }
        return Ok(());
    }
    let at = card(page);
    let radius = page.px(CARD_CORNER);
    let middle = (at.top + at.bottom) / 2.0;
    let (up, down) = (Vector2::new(0.0, at.top), Vector2::new(0.0, at.bottom));
    let gray = |light: f32| rgb(light, light, light * 1.06, 1.0);
    let body = blend(
        dc,
        up,
        down,
        &[
            (0.0, gray(0.215)),
            (0.499, gray(0.135)),
            (0.501, gray(0.175)),
            (1.0, gray(0.105)),
        ],
    )?;
    plate(dc, at, radius, &body, None);
    let ink = blend(
        dc,
        up,
        down,
        &[
            (0.15, rgb(0.98, 0.97, 0.94, 1.0)),
            (0.499, rgb(0.93, 0.92, 0.88, 1.0)),
            (0.501, rgb(0.86, 0.85, 0.82, 1.0)),
            (0.85, rgb(0.93, 0.92, 0.89, 1.0)),
        ],
    )?;
    write_digit(
        page,
        dc,
        piece.sign,
        &Lettering {
            font: w!("Bahnschrift"),
            weight: DWRITE_FONT_WEIGHT_BOLD,
            height: 0.70,
            top: 0.15,
        },
        &ink,
    )?;
    let line = page.px(0.005).max(1.0);
    let rim = blend(
        dc,
        up,
        down,
        &[(0.0, white(0.30)), (0.12, white(0.07)), (1.0, white(0.03))],
    )?;
    let half = line / 2.0;
    plate(
        dc,
        D2D_RECT_F {
            left: at.left + half,
            top: at.top + half,
            right: at.right - half,
            bottom: at.bottom - half,
        },
        radius - half,
        &rim,
        Some(line),
    );
    // The seam, and the pins that the upper half turns on.
    let seam = page.px(SEAM).max(1.0);
    let bar = |top: f32, bottom: f32, color| -> Result<()> {
        // SAFETY: The brush and the structure live through the call.
        unsafe {
            dc.FillRectangle(
                &D2D_RECT_F {
                    left: at.left,
                    top,
                    right: at.right,
                    bottom,
                },
                &solid(dc, color)?,
            );
        }
        Ok(())
    };
    bar(middle - seam, middle + seam, rgb(0.02, 0.02, 0.03, 1.0))?;
    bar(middle + seam, middle + seam + line, white(0.10))?;
    let (long, high) = (page.px(0.030), page.px(0.050));
    for left in [at.left, at.right - long] {
        let pin = D2D_RECT_F {
            left,
            top: middle - high,
            right: left + long,
            bottom: middle + high,
        };
        plate(
            dc,
            pin,
            page.px(0.008),
            &solid(dc, rgb(0.02, 0.02, 0.03, 1.0))?,
            None,
        );
    }
    Ok(())
}

struct Lettering {
    font: windows::core::PCWSTR,
    weight: DWRITE_FONT_WEIGHT,
    /// Of a nought, and where it starts.
    height: f32,
    top: f32,
}

/// A digit in the middle of its cell. All of them stand on the same line.
fn write_digit(
    page: &Page,
    dc: &ID2D1DeviceContext,
    sign: char,
    lettering: &Lettering,
    ink: &ID2D1Brush,
) -> Result<()> {
    let lay = |sign: char, size: f32, width: f32| -> Result<IDWriteTextLayout> {
        // SAFETY: The strings live through the calls.
        unsafe {
            let format = page.gfx.dwrite.CreateTextFormat(
                lettering.font,
                None,
                lettering.weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            Ok(page
                .gfx
                .dwrite
                .CreateTextLayout(&[sign as u16], &format, width, 0.0)?)
        }
    };
    // How far the ink of a nought reaches, for letters 100 pixels large.
    // SAFETY: Read-only, on a layout of our own.
    let reach: DWRITE_OVERHANG_METRICS = unsafe { lay('0', 100.0, 400.0)?.GetOverhangMetrics()? };
    let (first, last) = (-reach.top / 100.0, reach.bottom / 100.0);
    let size = page.px(lettering.height) / (last - first);
    let at = Vector2::new(
        page.cell.room,
        page.cell.room + page.px(lettering.top) - first * size,
    );
    let layout = lay(sign, size, page.cell.width)?;
    // SAFETY: The layout and the brush live through the call.
    unsafe { dc.DrawTextLayout(at, &layout, ink, D2D1_DRAW_TEXT_OPTIONS_NONE) };
    Ok(())
}

/* --------------------------------------------------------------- Horizon */

fn thin_sign(
    page: &Page,
    piece: Piece,
    dc: &ID2D1DeviceContext,
    color: D2D1_COLOR_F,
) -> Result<()> {
    if !piece.sign.is_ascii_digit() {
        for part in DOTS {
            let x = page.cell.width / 2.0 / page.cell.height;
            disc(dc, page.cell.at(x, part), page.px(0.045), color)?;
        }
        return Ok(());
    }
    let font = if muelle_shell::system::is_windows_11() {
        w!("Segoe UI Variable Display")
    } else {
        w!("Segoe UI")
    };
    write_digit(
        page,
        dc,
        piece.sign,
        &Lettering {
            font,
            weight: DWRITE_FONT_WEIGHT_LIGHT,
            height: 1.0,
            top: 0.0,
        },
        &solid(dc, color)?,
    )
}

fn thin_shadow(page: &Page, piece: Piece) -> Result<()> {
    paint_shadow(page.dc, page.px(0.040), |dc| {
        thin_sign(page, piece, dc, rgb(0.0, 0.0, 0.0, 0.42))
    })
}

/// How far over the numerals the horizon is, and how high the way over it.
const HORIZON: f32 = 0.17;
const ZENITH: f32 = 0.80;
pub(super) const SKY: f32 = HORIZON + ZENITH + 0.14;

/// Which of the two is up, and how much of its way it has behind it. Both
/// take twelve hours, from six to six.
fn on_its_way(minute: u16) -> (bool, f32) {
    let minute = (minute + 1440 - 360) % 1440;
    (minute < 720, f32::from(minute % 720) / 720.0)
}

/// What goes over numerals `cell.width` wide: the way of the sun by day, and
/// of the moon by night. The numerals are at the bottom of the cell.
pub(super) fn paint_sky(page: &Page, minute: u16) -> Result<()> {
    let (dc, cell) = (page.dc, &page.cell);
    let (day, done) = on_its_way(minute);
    let (left, right) = (cell.room, cell.room + cell.width);
    let ground = cell.room + page.px(SKY - HORIZON);
    let middle = (left + right) / 2.0;
    let (wide, high) = (cell.width * 0.46, page.px(ZENITH));
    let at = |part: f32| {
        let angle = std::f32::consts::PI * part;
        Vector2::new(middle - wide * angle.cos(), ground - high * angle.sin())
    };
    let way = |from: f32, to: f32| -> Result<ID2D1Geometry> {
        const STEPS: usize = 72;
        let points: Vec<(f32, f32)> = (0..=STEPS)
            .map(|step| {
                let at = at(from + (to - from) * step as f32 / STEPS as f32);
                (at.X, at.Y)
            })
            .collect();
        page.shapes.lines(&[&points])
    };
    let (warm, pale) = if day {
        ((1.0, 0.72, 0.20), (1.0, 0.93, 0.74))
    } else {
        ((0.62, 0.74, 1.0), (0.93, 0.95, 1.0))
    };
    let here = at(done);
    let line = page.px(0.015);

    let ahead = way(done, 1.0)?;
    let behind = way(0.0, done)?;
    paint_shadow(dc, page.px(0.030), |dc| {
        let dark = rgb(0.0, 0.0, 0.0, 0.40);
        page.trace(dc, &ahead, line, dark)?;
        page.trace(dc, &behind, line * 2.0, dark)?;
        let ground_line = page.shapes.lines(&[&[(left, ground), (right, ground)]])?;
        page.trace(dc, &ground_line, line, dark)
    })?;
    // SAFETY: The structures, the brushes and the shapes live through the calls.
    unsafe {
        let dots = page.factory()?.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_FLAT,
                endCap: D2D1_CAP_STYLE_FLAT,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                dashStyle: D2D1_DASH_STYLE_CUSTOM,
                ..Default::default()
            },
            Some(&[0.0, 3.4]),
        )?;
        dc.DrawGeometry(&ahead, &solid(dc, white(0.72))?, line, &dots);
        let trail = blend(
            dc,
            at(0.0),
            Vector2::new(here.X.max(at(0.0).X + 1.0), here.Y),
            &[(0.0, tint(warm, 0.25)), (1.0, tint(pale, 1.0))],
        )?;
        dc.DrawGeometry(&behind, &trail, line * 1.5, &page.pen);
        // The ground fades at both ends.
        let far = blend(
            dc,
            Vector2::new(left, 0.0),
            Vector2::new(right, 0.0),
            &[
                (0.0, white(0.0)),
                (0.12, white(0.9)),
                (0.88, white(0.9)),
                (1.0, white(0.0)),
            ],
        )?;
        dc.FillRectangle(
            &D2D_RECT_F {
                left,
                top: ground - page.px(0.006),
                right,
                bottom: ground + page.px(0.006),
            },
            &far,
        );
        // Nothing of what rises or sets is seen under the ground.
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: right + cell.room,
                bottom: ground - page.px(0.006),
            },
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }
    let risen = (|| {
        let radius = page.px(0.092);
        paint_shadow(dc, page.px(0.075), |dc| {
            disc(dc, here, radius * 1.55, tint(warm, 0.75))
        })?;
        paint_shadow(dc, page.px(0.022), |dc| {
            disc(dc, here, radius * 1.12, tint(pale, 0.85))
        })?;
        if day {
            let light = blend(
                dc,
                Vector2::new(0.0, here.Y - radius),
                Vector2::new(0.0, here.Y + radius),
                &[
                    (0.0, rgb(1.0, 0.95, 0.62, 1.0)),
                    (1.0, rgb(1.0, 0.68, 0.16, 1.0)),
                ],
            )?;
            // SAFETY: The structure and the brush live through the call.
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: here,
                        radiusX: radius,
                        radiusY: radius,
                    },
                    &light,
                );
            }
            return Ok(());
        }
        disc(dc, here, radius, rgb(0.95, 0.96, 1.0, 1.0))?;
        for (x, y, size) in [
            (-0.32, -0.22, 0.24),
            (0.34, 0.16, 0.30),
            (-0.12, 0.48, 0.17),
        ] {
            let at = Vector2::new(here.X + radius * x, here.Y + radius * y);
            disc(dc, at, radius * size, rgb(0.76, 0.80, 0.92, 0.85))?;
        }
        for (part, up, size) in [
            (0.10, 0.92, 0.012),
            (0.24, 0.60, 0.008),
            (0.36, 0.98, 0.007),
            (0.71, 1.0, 0.010),
            (0.93, 0.72, 0.012),
            (0.83, 0.42, 0.007),
        ] {
            let at = Vector2::new(left + cell.width * part, ground - high * up);
            disc(dc, at, page.px(size), white(0.9))?;
        }
        anyhow::Ok(())
    })();
    // SAFETY: Takes the clip above off again.
    unsafe { dc.PopAxisAlignedClip() };
    risen
}

/* ---------------------------------------------------------------- Bricks */

/// Four studs wide and seven high.
const STUDS: (usize, usize) = (4, 7);

const fn studs(sign: char) -> [u8; STUDS.1] {
    match sign {
        '0' => [0b1111, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b1111],
        '1' => [0b0110, 0b0010, 0b0010, 0b0010, 0b0010, 0b0010, 0b0111],
        '2' => [0b1111, 0b0001, 0b0001, 0b1111, 0b1000, 0b1000, 0b1111],
        '3' => [0b1111, 0b0001, 0b0001, 0b0111, 0b0001, 0b0001, 0b1111],
        '4' => [0b1001, 0b1001, 0b1001, 0b1111, 0b0001, 0b0001, 0b0001],
        '5' => [0b1111, 0b1000, 0b1000, 0b1111, 0b0001, 0b0001, 0b1111],
        '6' => [0b1111, 0b1000, 0b1000, 0b1111, 0b1001, 0b1001, 0b1111],
        '7' => [0b1111, 0b0001, 0b0001, 0b0001, 0b0001, 0b0001, 0b0001],
        '8' => [0b1111, 0b1001, 0b1001, 0b1111, 0b1001, 0b1001, 0b1111],
        '9' => [0b1111, 0b1001, 0b1001, 0b1111, 0b0001, 0b0001, 0b1111],
        // One stud wide.
        _ => [0, 0, 1, 0, 1, 0, 0],
    }
}

/// Where a brick is, and how many studs it has across and down.
type Brick = (usize, usize, usize, usize);

/// The bricks that a numeral is laid of: long ones lying down first, then
/// what is left standing up.
fn laid(sign: char) -> Vec<Brick> {
    let columns = if sign.is_ascii_digit() { STUDS.0 } else { 1 };
    let rows = studs(sign);
    let mut free: Vec<Vec<bool>> = rows
        .iter()
        .map(|row| {
            (0..columns)
                .map(|x| row >> (columns - 1 - x) & 1 == 1)
                .collect()
        })
        .collect();
    let mut bricks = Vec::new();
    for (y, row) in free.iter_mut().enumerate() {
        let mut x = 0;
        while x < columns {
            let run = (x..columns).take_while(|&x| row[x]).count();
            if run >= 2 {
                // Four in a row are one long brick at times, or two short ones.
                let long = if run == 4 && y % 2 == 1 { 2 } else { run };
                row[x..x + long].fill(false);
                bricks.push((x, y, long, 1));
                x += long;
            } else {
                x += 1;
            }
        }
    }
    for x in 0..columns {
        let left: Vec<bool> = free.iter().map(|row| row[x]).collect();
        let mut y = 0;
        while y < STUDS.1 {
            let run = (y..STUDS.1).take_while(|&y| left[y]).count().min(3);
            if run > 0 {
                bricks.push((x, y, 1, run));
            }
            y += run.max(1);
        }
    }
    bricks
}

const RED: (f32, f32, f32) = (0.87, 0.12, 0.13);
const YELLOW: (f32, f32, f32) = (0.99, 0.77, 0.06);
const GREEN: (f32, f32, f32) = (0.10, 0.62, 0.26);
const COBALT: (f32, f32, f32) = (0.04, 0.38, 0.80);
const CHALK: (f32, f32, f32) = (0.95, 0.95, 0.94);

const fn brick_color(place: usize) -> (f32, f32, f32) {
    match place {
        0 => GREEN,
        1 => YELLOW,
        2 => CHALK,
        3 => COBALT,
        _ => RED,
    }
}

fn brick_area(page: &Page, (x, y, across, down): Brick) -> D2D_RECT_F {
    let stud = page.cell.height / STUDS.1 as f32;
    let gap = page.px(0.0035);
    let edge = |part: usize| page.cell.room + part as f32 * stud;
    D2D_RECT_F {
        left: edge(x) + gap,
        top: edge(y) + gap,
        right: edge(x + across) - gap,
        bottom: edge(y + down) - gap,
    }
}

fn brick_shadow(page: &Page, piece: Piece) -> Result<()> {
    for (spread, down, alpha) in [(0.035, 0.040, 0.42), (0.010, 0.014, 0.45)] {
        paint_shadow(page.dc, page.px(spread), |dc| {
            let dark = solid(dc, rgb(0.0, 0.0, 0.0, alpha))?;
            for brick in laid(piece.sign) {
                let mut at = brick_area(page, brick);
                at.top += page.px(down);
                at.bottom += page.px(down);
                plate(dc, at, page.px(0.012), &dark, None);
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn bricks(page: &Page, piece: Piece) -> Result<()> {
    let dc = page.dc;
    let base = brick_color(piece.place);
    let stud = page.cell.height / STUDS.1 as f32;
    for (index, brick) in laid(piece.sign).into_iter().enumerate() {
        // No two of a box are quite the same.
        let color = shade(base, [0.0, 0.07, -0.05, 0.035][index % 4]);
        let at = brick_area(page, brick);
        let round = page.px(0.012);
        let side = page.px(0.010);
        let (up, down) = (Vector2::new(0.0, at.top), Vector2::new(0.0, at.bottom));
        let edges = blend(
            dc,
            up,
            down,
            &[
                (0.0, tint(shade(color, 0.42), 1.0)),
                (0.5, tint(shade(color, 0.02), 1.0)),
                (1.0, tint(shade(color, -0.38), 1.0)),
            ],
        )?;
        plate(dc, at, round, &edges, None);
        let top = D2D_RECT_F {
            left: at.left + side,
            top: at.top + side,
            right: at.right - side,
            bottom: at.bottom - side,
        };
        let face = blend(
            dc,
            up,
            down,
            &[
                (0.0, tint(shade(color, 0.07), 1.0)),
                (1.0, tint(shade(color, -0.05), 1.0)),
            ],
        )?;
        plate(dc, top, round * 0.6, &face, None);
        let (x, y, across, along) = brick;
        for stud_x in x..x + across {
            for stud_y in y..y + along {
                let middle = Vector2::new(
                    page.cell.room + (stud_x as f32 + 0.5) * stud,
                    page.cell.room + (stud_y as f32 + 0.5) * stud,
                );
                let radius = stud * 0.30;
                let near = |by: f32| Vector2::new(middle.X + by * 0.35, middle.Y + by);
                paint_shadow(dc, radius * 0.16, |dc| {
                    disc(
                        dc,
                        near(radius * 0.26),
                        radius * 1.02,
                        tint(shade(color, -0.72), 0.60),
                    )
                })?;
                let rim = blend(
                    dc,
                    near(-radius),
                    near(radius),
                    &[
                        (0.0, tint(shade(color, 0.60), 1.0)),
                        (0.5, tint(color, 1.0)),
                        (1.0, tint(shade(color, -0.28), 1.0)),
                    ],
                )?;
                let ellipse = |radius| D2D1_ELLIPSE {
                    point: middle,
                    radiusX: radius,
                    radiusY: radius,
                };
                // SAFETY: The structures and the brush live through the call.
                unsafe { dc.FillEllipse(&ellipse(radius), &rim) };
                disc(dc, middle, radius * 0.86, tint(shade(color, 0.09), 1.0))?;
            }
        }
    }
    Ok(())
}

/* ------------------------------------------------------------------ Date */

/// How a style writes its date.
pub(super) struct DateInk {
    pub weight: DWRITE_FONT_WEIGHT,
    pub color: D2D1_COLOR_F,
    pub shadow: f32,
}

pub(super) fn date_ink(style: LockClockStyle) -> DateInk {
    let plain = DateInk {
        weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
        color: white(0.97),
        shadow: 0.34,
    };
    match style {
        LockClockStyle::Horizon => DateInk {
            weight: DWRITE_FONT_WEIGHT_SEMI_LIGHT,
            shadow: 0.45,
            ..plain
        },
        LockClockStyle::Bricks => DateInk {
            weight: DWRITE_FONT_WEIGHT_BOLD,
            shadow: 0.45,
            ..plain
        },
        LockClockStyle::Flip | LockClockStyle::Glass | LockClockStyle::Frosted => plain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bricks_should_cover_every_stud_of_a_numeral_once() {
        for sign in "0123456789:".chars() {
            let columns = if sign == ':' { 1 } else { STUDS.0 };
            let mut covered = [[0; STUDS.0]; STUDS.1];
            for (x, y, across, down) in laid(sign) {
                for row in &mut covered[y..y + down] {
                    for stud in &mut row[x..x + across] {
                        *stud += 1;
                    }
                }
            }
            for (row, bits) in covered.iter().zip(studs(sign)) {
                for (x, &times) in row.iter().enumerate().take(columns) {
                    let expected = i32::from(bits >> (columns - 1 - x) & 1);
                    assert_eq!(times, expected, "{sign}: {covered:?}");
                }
            }
        }
    }

    #[test]
    fn the_sun_should_be_up_from_six_to_six_and_the_moon_the_rest_of_the_day() {
        assert_eq!(on_its_way(6 * 60), (true, 0.0));
        assert_eq!(on_its_way(12 * 60), (true, 0.5));
        assert_eq!(on_its_way(18 * 60), (false, 0.0));
        assert_eq!(on_its_way(0), (false, 0.5));
        assert!(!on_its_way(5 * 60 + 59).0 && on_its_way(17 * 60 + 59).0);
    }
}
