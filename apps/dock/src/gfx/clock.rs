//! The desktop clock's artwork: the card with its marks and numerals, the
//! three hands and the shadow. All measures are fractions of the card's side,
//! so the clock looks the same at any size.
use super::*;
use windows::Win32::Graphics::Direct2D::{
    D2D1_DASH_STYLE_SOLID, ID2D1Factory, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};

/// Corner radius of the card.
pub const CLOCK_RADIUS: f32 = 0.225;

/// Where the marks end, from the centre.
const DIAL: f32 = 0.452;
const HOUR_MARK: Mark = Mark {
    length: 0.040,
    width: 0.0125,
};
const MINUTE_MARK: Mark = Mark {
    length: 0.026,
    width: 0.0070,
};
const NUMERALS: f32 = 0.342;
const NUMERAL_SIZE: f32 = 0.106;

struct Mark {
    length: f32,
    width: f32,
}

/// What the clock is drawn for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockStyle {
    pub light: bool,
    /// Without colour, while an app is in use.
    pub quiet: bool,
    /// The quiet card lets the wallpaper through.
    pub glass: bool,
}

struct Palette {
    top: D2D1_COLOR_F,
    bottom: D2D1_COLOR_F,
    edge: D2D1_COLOR_F,
    /// Numerals and the marks of the hours.
    ink: D2D1_COLOR_F,
    /// The marks of the minutes.
    faint: D2D1_COLOR_F,
    /// The hour and minute hands, solid: they cross over each other.
    hands: D2D1_COLOR_F,
    second: D2D1_COLOR_F,
    /// The pin through the hands.
    pin: D2D1_COLOR_F,
}

const fn grey(level: f32, alpha: f32) -> D2D1_COLOR_F {
    rgb(level, level, level, alpha)
}

impl ClockStyle {
    const fn palette(self) -> Palette {
        let ink = if self.light { 0.0 } else { 1.0 };
        if !self.quiet {
            return if self.light {
                Palette {
                    top: grey(1.0, 1.0),
                    bottom: rgb(0.940, 0.940, 0.955, 1.0),
                    edge: grey(0.0, 0.07),
                    ink: grey(0.0, 0.88),
                    faint: grey(0.0, 0.30),
                    hands: grey(0.09, 1.0),
                    second: rgb(1.0, 0.584, 0.0, 1.0),
                    pin: grey(1.0, 1.0),
                }
            } else {
                Palette {
                    top: rgb(0.184, 0.184, 0.194, 1.0),
                    bottom: rgb(0.105, 0.105, 0.113, 1.0),
                    edge: grey(1.0, 0.13),
                    ink: grey(1.0, 0.95),
                    faint: grey(1.0, 0.36),
                    hands: grey(0.98, 1.0),
                    second: rgb(1.0, 0.624, 0.039, 1.0),
                    pin: grey(0.14, 1.0),
                }
            };
        }
        let (top, bottom) = match (self.glass, self.light) {
            (true, true) => (grey(1.0, 0.44), grey(1.0, 0.34)),
            (true, false) => (grey(0.10, 0.36), grey(0.06, 0.42)),
            (false, true) => (grey(0.90, 1.0), grey(0.86, 1.0)),
            (false, false) => (grey(0.20, 1.0), grey(0.165, 1.0)),
        };
        Palette {
            top,
            bottom,
            edge: grey(1.0, if self.light { 0.34 } else { 0.15 }),
            ink: grey(ink, 0.66),
            faint: grey(ink, 0.26),
            hands: grey(if self.light { 0.24 } else { 0.86 }, 1.0),
            second: grey(if self.light { 0.42 } else { 0.66 }, 1.0),
            pin: grey(if self.light { 0.90 } else { 0.25 }, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockHand {
    Hour,
    Minute,
    Second,
}

impl ClockHand {
    /// From the centre to the tip, and past the centre the other way.
    const fn reach(self) -> (f32, f32) {
        match self {
            Self::Hour => (0.232, HUB),
            Self::Minute => (0.392, HUB),
            Self::Second => (0.420, 0.088),
        }
    }
}

/// Radius of the disc the hour and minute hands turn on.
const HUB: f32 = 0.027;
/// The same for the second hand, over it.
const SECOND_HUB: f32 = 0.0205;
const PIN: f32 = 0.0085;
/// The thin part of the hour and minute hands, next to the centre.
const STEM: f32 = 0.016;
const STEM_END: f32 = 0.085;
const HAND: f32 = 0.036;
const SECOND_HAND: f32 = 0.0105;

/// A hand pointing at twelve, with room around it.
pub struct HandBrush {
    pub brush: CompositionSurfaceBrush,
    pub width: f32,
    pub height: f32,
    /// How far down it turns.
    pub pivot: f32,
}

impl Gfx {
    /// The card with its marks and numerals, `side` pixels wide.
    pub fn clock_face(&self, side: u32, style: ClockStyle) -> Result<CompositionSurfaceBrush> {
        self.draw(side, side, |dc| paint_face(self, dc, side as f32, style))
    }

    /// A hand of a clock `side` pixels wide. Drawn at twice its size, so that
    /// its edges stay smooth at every angle.
    pub fn clock_hand(&self, hand: ClockHand, side: f32, style: ClockStyle) -> Result<HandBrush> {
        const ROOM: f32 = 3.0;
        const DETAIL: f32 = 2.0;
        let (tip, tail) = hand.reach();
        let width = (HUB * 2.0 * side + ROOM * 2.0).ceil();
        let pivot = (tip * side + ROOM).ceil();
        let height = (pivot + tail * side + ROOM).ceil();
        let brush = self.draw((width * DETAIL) as u32, (height * DETAIL) as u32, |dc| {
            let centre = Vector2::new(width / 2.0 * DETAIL, pivot * DETAIL);
            paint_hand(dc, hand, centre, side * DETAIL, style)
        })?;
        Ok(HandBrush {
            brush,
            width,
            height,
            pivot,
        })
    }

    /// The soft shadow around a card `side` pixels wide, in a square `spread`
    /// pixels wider on every side.
    pub fn clock_shadow(&self, side: f32, spread: f32) -> Result<CompositionSurfaceBrush> {
        let whole = (side + spread * 2.0).ceil() as u32;
        self.draw(whole, whole, |dc| paint_shadow(dc, side, spread))
    }
}

fn solid(dc: &ID2D1DeviceContext, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> {
    // SAFETY: A brush on the live drawing context.
    Ok(unsafe { dc.CreateSolidColorBrush(&color, None)? })
}

fn round_ends(dc: &ID2D1DeviceContext) -> Result<ID2D1StrokeStyle> {
    // SAFETY: Read-only access to the context's factory; no dashes are passed.
    unsafe {
        let factory: ID2D1Factory = dc.GetFactory()?;
        Ok(factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
            },
            None,
        )?)
    }
}

fn rounded(left: f32, top: f32, side: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left,
            top,
            right: left + side,
            bottom: top + side,
        },
        radiusX: radius,
        radiusY: radius,
    }
}

/// `distance` from the centre of a face `side` wide, `turn` of a whole turn
/// clockwise from twelve.
fn around(side: f32, distance: f32, turn: f32) -> Vector2 {
    let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
    Vector2::new(
        side / 2.0 + distance * side * sin,
        side / 2.0 - distance * side * cos,
    )
}

fn paint_face(gfx: &Gfx, dc: &ID2D1DeviceContext, side: f32, style: ClockStyle) -> Result<()> {
    let palette = style.palette();
    let radius = CLOCK_RADIUS * side;
    // SAFETY: Drawing with live resources of this context; the gradient's
    // stops and the text live through each call.
    unsafe {
        let stops = dc.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: palette.top,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: palette.bottom,
                },
            ],
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        )?;
        let card = dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2::new(0.0, 0.0),
                endPoint: Vector2::new(0.0, side),
            },
            None,
            &stops,
        )?;
        dc.FillRoundedRectangle(&rounded(0.0, 0.0, side, radius), &card);
        let line = (side / 160.0).max(1.0);
        dc.DrawRoundedRectangle(
            &rounded(line / 2.0, line / 2.0, side - line, radius - line / 2.0),
            &solid(dc, palette.edge)?,
            line,
            None,
        );

        let ends = round_ends(dc)?;
        let ink = solid(dc, palette.ink)?;
        let faint = solid(dc, palette.faint)?;
        for minute in 0..60u8 {
            let (mark, brush) = if minute % 5 == 0 {
                (HOUR_MARK, &ink)
            } else {
                (MINUTE_MARK, &faint)
            };
            let turn = f32::from(minute) / 60.0;
            // The round ends stick out by half the width.
            let end = DIAL - mark.width / 2.0;
            dc.DrawLine(
                around(side, end - mark.length + mark.width, turn),
                around(side, end, turn),
                brush,
                mark.width * side,
                &ends,
            );
        }
        let square = NUMERAL_SIZE * side * 2.4;
        for hour in 1..=12u8 {
            let text = gfx.centered_text(&hour.to_string(), NUMERAL_SIZE * side, square)?;
            let at = around(side, NUMERALS, f32::from(hour) / 12.0);
            dc.DrawTextLayout(
                Vector2::new(at.X - square / 2.0, at.Y - square / 2.0),
                &text,
                &ink,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
    }
    Ok(())
}

/// A hand pointing at twelve that turns on `centre`, of a clock `side` wide.
fn paint_hand(
    dc: &ID2D1DeviceContext,
    hand: ClockHand,
    centre: Vector2,
    side: f32,
    style: ClockStyle,
) -> Result<()> {
    let palette = style.palette();
    let ends = round_ends(dc)?;
    let up = |distance: f32| Vector2::new(centre.X, centre.Y - distance * side);
    let disc = |radius: f32| D2D1_ELLIPSE {
        point: centre,
        radiusX: radius * side,
        radiusY: radius * side,
    };
    let (tip, tail) = hand.reach();
    // SAFETY: Drawing with live resources of this context.
    unsafe {
        if hand == ClockHand::Second {
            let ink = solid(dc, palette.second)?;
            let end = SECOND_HAND / 2.0;
            let (from, to) = (up(end - tail), up(tip - end));
            dc.DrawLine(from, to, &ink, SECOND_HAND * side, &ends);
            dc.FillEllipse(&disc(SECOND_HUB), &ink);
            dc.FillEllipse(&disc(PIN), &solid(dc, palette.pin)?);
        } else {
            let ink = solid(dc, palette.hands)?;
            dc.DrawLine(centre, up(STEM_END), &ink, STEM * side, &ends);
            let end = HAND / 2.0;
            let (from, to) = (up(STEM_END + end - STEM / 2.0), up(tip - end));
            dc.DrawLine(from, to, &ink, HAND * side, &ends);
            dc.FillEllipse(&disc(HUB), &ink);
        }
    }
    Ok(())
}

/// A blur drawn as rounded squares inside each other: it is only made when
/// the clock changes size, and nothing blurs it again on every frame.
fn paint_shadow(dc: &ID2D1DeviceContext, side: f32, spread: f32) -> Result<()> {
    const DENSITY: f32 = 0.20;
    /// How far down it falls, of `spread`.
    const FALL: f32 = 0.22;
    let steps = spread.ceil().max(1.0) as u16;
    let mut laid = 0.0f32;
    for step in 0..steps {
        let near = f32::from(step + 1) / f32::from(steps);
        // From the outside in, short of the edge by the fall.
        let out = spread * (1.0 - FALL) * (1.0 - near);
        let wanted = DENSITY * near * near * (3.0 - 2.0 * near);
        let alpha = (wanted - laid) / (1.0 - laid);
        laid = wanted;
        let brush = solid(dc, grey(0.0, alpha))?;
        let corner = spread - out;
        // SAFETY: Drawing with a live brush of this context.
        unsafe {
            dc.FillRoundedRectangle(
                &rounded(
                    corner,
                    corner + spread * FALL,
                    side + out * 2.0,
                    CLOCK_RADIUS * side + out,
                ),
                &brush,
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use muelle_core::clock::Hands;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
        D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_MAP_OPTIONS_READ,
    };

    /// Draws the clocks over a made-up wallpaper and writes the pixels (BGRA)
    /// to `MUELLE_CLOCK_PREVIEW` to look at them. The quiet ones lack the
    /// blur that the compositor adds.
    #[test]
    #[ignore = "writes a preview of the desktop clock"]
    fn preview_clocks() -> Result<()> {
        let Some(out) = std::env::var_os("MUELLE_CLOCK_PREVIEW") else {
            return Ok(());
        };
        use windows::Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        };
        // SAFETY: A private dispatcher on this test thread.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let style = |light, quiet, glass| ClockStyle {
            light,
            quiet,
            glass,
        };
        let styles = [
            style(true, false, true),
            style(false, false, true),
            style(true, true, true),
            style(false, true, true),
            style(true, true, false),
            style(false, true, false),
        ];
        let scale: f32 = std::env::var("MUELLE_CLOCK_SCALE")
            .ok()
            .and_then(|scale| scale.parse().ok())
            .unwrap_or(1.0);
        let (side, spread) = (160.0 * scale, 26.0 * scale);
        let cell = side + spread * 2.0;
        let size = D2D_SIZE_U {
            width: (cell * 3.0) as u32,
            height: (cell * 2.0) as u32,
        };
        let format = D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        };
        let bitmap = |options| D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: format,
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: options,
            ..Default::default()
        };
        let hands = Hands::at(f64::from(10 * 3600 + 9 * 60 + 36));
        // SAFETY: Drawing on a private bitmap, read back once it is done.
        unsafe {
            let dc = gfx
                ._d2d
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let target = dc.CreateBitmap(
                size,
                None,
                0,
                &bitmap(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW),
            )?;
            dc.SetTarget(&target);
            dc.BeginDraw();
            let stops = dc.CreateGradientStopCollection(
                &[
                    (0.0, rgb(0.16, 0.32, 0.72, 1.0)),
                    (1.0, rgb(0.86, 0.45, 0.52, 1.0)),
                ]
                .map(|(position, color)| D2D1_GRADIENT_STOP { position, color }),
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )?;
            let wallpaper = dc.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2::new(0.0, 0.0),
                    endPoint: Vector2::new(size.width as f32, size.height as f32),
                },
                None,
                &stops,
            )?;
            dc.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: size.width as f32,
                    bottom: size.height as f32,
                },
                &wallpaper,
            );
            for (index, style) in styles.into_iter().enumerate() {
                let (x, y) = ((index % 3) as f32 * cell, (index / 3) as f32 * cell);
                dc.SetTransform(&Matrix3x2::translation(x, y));
                paint_shadow(&dc, side, spread)?;
                let at = Matrix3x2::translation(x + spread, y + spread);
                dc.SetTransform(&at);
                paint_face(&gfx, &dc, side, style)?;
                let centre = Vector2::new(side / 2.0, side / 2.0);
                for (hand, angle) in [
                    (ClockHand::Hour, hands.hour),
                    (ClockHand::Minute, hands.minute),
                    (ClockHand::Second, hands.second),
                ] {
                    dc.SetTransform(&(Matrix3x2::rotation_around(angle, centre) * at));
                    paint_hand(&dc, hand, centre, side, style)?;
                }
            }
            dc.EndDraw(None, None)?;
            let read = dc.CreateBitmap(
                size,
                None,
                0,
                &bitmap(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW),
            )?;
            read.CopyFromBitmap(None, &target, None)?;
            let map = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut pixels = Vec::with_capacity((size.width * size.height * 4) as usize);
            for row in 0..size.height {
                pixels.extend_from_slice(std::slice::from_raw_parts(
                    map.bits.add((row * map.pitch) as usize),
                    (size.width * 4) as usize,
                ));
            }
            read.Unmap()?;
            std::fs::write(&out, pixels)?;
            println!("{}x{}", size.width, size.height);
        }
        Ok(())
    }
}
