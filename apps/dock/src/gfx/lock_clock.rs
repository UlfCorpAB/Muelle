//! The artwork of the lock-screen clock: numerals as large as a hand, with
//! the date over them. All measures are fractions of the numerals' height, so
//! the clock looks the same at any size. The glass ones are drawn here, and
//! the other styles in `styles`.
use super::numerals::{Cut, EM, facing, sign_space, sign_width};
use super::{vibrancy::Tone, *};
use muelle_config::{Config, LockClockStyle};
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, Common::D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
    D2D1_IMAGE_BRUSH_PROPERTIES, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_PARAMETERS1,
    D2D1_PROPERTY_TYPE_FLOAT, ID2D1Brush, ID2D1Geometry, ID2D1Image,
};

#[path = "lock_styles.rs"]
mod styles;
pub use styles::Piece;
use styles::{Cell, Page};

/// What the user chose for the clock: a style, and for the glass ones also how
/// they are cut and how clear they are, from 0 to 100.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Design {
    pub style: LockClockStyle,
    pub cut: Cut,
    pub translucency: u8,
}

impl Design {
    #[must_use]
    pub fn of(config: &Config) -> Self {
        // The other styles are all the same whatever the glass is like.
        let glass = Config::default();
        let glass = if config.lock_clock_style.is_glass() {
            config
        } else {
            &glass
        };
        Self {
            style: config.lock_clock_style,
            cut: Cut {
                font: glass.lock_clock_font,
                weight: glass.lock_clock_weight,
            },
            translucency: glass.lock_clock_translucency,
        }
    }

    fn clear(self) -> f32 {
        f32::from(self.translucency.min(100)) / 100.0
    }

    /// How much of the frosted wallpaper covers the sharp one behind it.
    /// Clear glass has less and less of it; frosted glass is never without.
    fn frost(self) -> f32 {
        if self.style == LockClockStyle::Frosted {
            return 1.0;
        }
        1.0 - ((self.clear() - CLEARER) / (1.0 - CLEARER)).max(0.0) * 0.86
    }

    /// What the glass does to the wallpaper that is frosted in it.
    #[must_use]
    pub const fn tone(self) -> Tone {
        match self.style {
            // A little light of its own, and the colours as they are.
            LockClockStyle::Glass => Tone {
                vibrancy: 1.12,
                gain: 1.14,
                lift: 0.030,
            },
            // As on macOS, it shines through brighter than it is.
            _ => Tone {
                vibrancy: 1.0,
                gain: 1.10,
                lift: 0.060,
            },
        }
    }

    /// How white the glass is.
    fn milk(self) -> f32 {
        let clear = self.clear();
        if self.style == LockClockStyle::Frosted {
            return 0.10 + 0.86 * (1.0 - clear).powf(1.35);
        }
        if clear < CLEARER {
            0.95 + (MILK - 0.95) * clear / CLEARER
        } else {
            MILK + (0.045 - MILK) * (clear - CLEARER) / (1.0 - CLEARER)
        }
    }

    /// Of a digit, or of the colon, for numerals of height one.
    fn sign_width(self, sign: char) -> f32 {
        let measures = measures(self.style);
        match self.style {
            LockClockStyle::Glass | LockClockStyle::Frosted => sign_width(self.cut, sign),
            _ if sign.is_ascii_digit() => measures.digit,
            _ => measures.colon,
        }
    }

    fn space(self) -> f32 {
        match self.style {
            LockClockStyle::Glass | LockClockStyle::Frosted => sign_space(self.cut),
            style => measures(style).space,
        }
    }
}

/// The glass gets clearer first by losing its white, down to `MILK` at this
/// translucency, and from there on its frost as well.
const CLEARER: f32 = 0.60;
const MILK: f32 = 0.14;

/// How a style lays the clock out.
#[derive(Clone, Copy, Debug)]
pub struct Measures {
    /// How tall the numerals are next to the glass ones.
    pub scale: f32,
    /// Widths of a digit and of the colon, and the space between two signs.
    /// The glass ones have their own: see `Design`.
    digit: f32,
    colon: f32,
    space: f32,
    /// The size of the date's letters.
    pub date: f32,
    /// From the date's baseline down to the numerals.
    pub gap: f32,
    /// From the numerals up to the top of all that is over them.
    pub over: f32,
    /// Room around everything for its shadow, or its light.
    room: f32,
}

#[must_use]
pub const fn measures(style: LockClockStyle) -> Measures {
    let glass = Measures {
        scale: 1.0,
        digit: 0.0,
        colon: 0.0,
        space: 0.0,
        date: 0.285,
        gap: 0.200,
        over: 0.400,
        room: 0.16,
    };
    match style {
        LockClockStyle::Glass | LockClockStyle::Frosted => glass,
        LockClockStyle::Flip => Measures {
            digit: 0.69,
            colon: 0.16,
            space: 0.070,
            gap: 0.180,
            over: 0.380,
            ..glass
        },
        LockClockStyle::Horizon => Measures {
            scale: 0.74,
            digit: 0.76,
            colon: 0.24,
            space: 0.03,
            // Between the ground and the way over it.
            date: 0.215,
            gap: 0.315,
            over: styles::SKY,
            room: 0.17,
        },
        LockClockStyle::Bricks => Measures {
            digit: 4.0 / 7.0,
            colon: 1.0 / 7.0,
            space: 0.115,
            date: 0.27,
            ..glass
        },
    }
}

/// How wide the widest time is.
#[must_use]
pub fn widest(design: Design) -> f32 {
    let digit = ('0'..='9')
        .map(|digit| design.sign_width(digit))
        .fold(0.0, f32::max);
    digit * 4.0 + design.sign_width(':') + design.space() * 4.0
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

/// Where each sign of a time such as "9:41" starts, and how wide it all is.
#[must_use]
pub fn line_up(design: Design, time: &str) -> (Vec<(char, f32)>, f32) {
    let space = design.space();
    let mut end = 0.0;
    let signs = time
        .chars()
        .map(|sign| {
            let start = if end > 0.0 { end + space } else { 0.0 };
            end = start + design.sign_width(sign);
            (sign, start)
        })
        .collect();
    (signs, end)
}

/// Whether the date belongs to the numerals, in the middle over them, however
/// the clock is aligned.
#[must_use]
pub const fn date_over_middle(style: LockClockStyle) -> bool {
    matches!(style, LockClockStyle::Horizon)
}

const SHADOW: f32 = 0.050;

/// The line around all of the glass: no more than a hint of it.
const RING: f32 = 0.0050;
/// Where the light falls on the edge, at the top left, and where it leaves the
/// glass again, at the bottom right. The line gets thinner and thinner as the
/// edge turns away from there.
const LIT: f32 = 0.0110;
const SPARK: f32 = 0.0090;
/// Along its edges the glass bends the light: it gathers the colours around it.
/// How wide that is, and how soft toward the middle.
const LENS: Slope = Slope {
    depth: 0.026,
    spread: 0.0065,
    alpha: 1.0,
};
/// The light inside, right behind the edge.
const GLOW: Slope = Slope {
    depth: 0.009,
    spread: 0.0075,
    alpha: 0.30,
};

struct Slope {
    depth: f32,
    spread: f32,
    alpha: f32,
}

/// The date, with `room` around it.
pub struct DateArt {
    pub brush: CompositionSurfaceBrush,
    pub width: f32,
    pub height: f32,
    pub room: f32,
    /// From the top of the drawing.
    pub baseline: f32,
}

/// A sign of the time as the layers it is made of. All have the same size,
/// with `room` around the numeral.
pub struct SignArt {
    pub shadow: CompositionSurfaceBrush,
    /// Where the wallpaper shows through, frosted.
    pub glass: Option<CompositionSurfaceBrush>,
    /// The light on the glass, or the whole sign without glass.
    pub light: CompositionSurfaceBrush,
    pub width: f32,
    pub height: f32,
}

const fn white(alpha: f32) -> D2D1_COLOR_F {
    rgb(1.0, 1.0, 1.0, alpha)
}

/// The way of the sun or the moon, to go over the numerals.
pub struct SkyArt {
    pub brush: CompositionSurfaceBrush,
    pub width: f32,
    pub height: f32,
    /// How far its top is over the numerals, and how far left of them it starts.
    pub over: f32,
    pub room: f32,
}

/// Room around numerals `height` pixels tall, and around their date.
#[must_use]
pub fn lock_room(style: LockClockStyle, height: f32) -> f32 {
    (height * measures(style).room).ceil()
}

/// A digit or the colon of glass as it lies in its drawing.
struct Sign {
    shape: ID2D1Geometry,
    cell: Cell,
}

impl Sign {
    fn new(gfx: &Gfx, cut: Cut, sign: char, height: f32) -> Result<Self> {
        // SAFETY: The device is live, and the matrix through its call.
        unsafe {
            let factory = gfx._d2d.GetFactory()?;
            let shape = gfx.outlines.of(&factory, cut, sign)?;
            let scale = height / EM;
            let room = lock_room(LockClockStyle::Glass, height);
            let place = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: room,
                M32: room,
            };
            Ok(Self {
                shape: factory.CreateTransformedGeometry(&shape, &place)?.cast()?,
                cell: Cell {
                    width: sign_width(cut, sign) * height,
                    height,
                    room,
                },
            })
        }
    }
}

/// The date as it lies in its drawing.
struct DateLine {
    layout: IDWriteTextLayout,
    width: f32,
    height: f32,
    room: f32,
    baseline: f32,
}

impl DateLine {
    /// To go over numerals `height` pixels tall.
    fn new(gfx: &Gfx, style: LockClockStyle, date: &str, height: f32) -> Result<Self> {
        let font = if muelle_shell::system::is_windows_11() {
            w!("Segoe UI Variable Display")
        } else {
            w!("Segoe UI")
        };
        let text: Vec<u16> = date.encode_utf16().collect();
        // SAFETY: The strings and buffers passed live for each call.
        unsafe {
            let format = gfx.dwrite.CreateTextFormat(
                font,
                None,
                styles::date_ink(style).weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                height * measures(style).date,
                w!(""),
            )?;
            set_text_direction(&format, date)?;
            let layout = gfx
                .dwrite
                .CreateTextLayout(&text, &format, 4096.0, 1024.0)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            let mut lines = [DWRITE_LINE_METRICS::default()];
            let mut count = 0;
            layout.GetLineMetrics(Some(&mut lines), &mut count)?;
            Ok(Self {
                layout,
                width: metrics.width,
                height: metrics.height,
                room: lock_room(style, height),
                baseline: lines[0].baseline,
            })
        }
    }

    fn whole(&self) -> (u32, u32) {
        (
            (self.width + self.room * 2.0).ceil() as u32,
            (self.height + self.room * 2.0).ceil() as u32,
        )
    }
}

impl Gfx {
    /// The date to go over numerals `height` pixels tall.
    pub fn lock_date(&self, style: LockClockStyle, date: &str, height: f32) -> Result<DateArt> {
        let line = DateLine::new(self, style, date, height)?;
        let (width, tall) = line.whole();
        Ok(DateArt {
            brush: self.draw(width, tall, |dc| paint_date(dc, style, &line, height))?,
            width: width as f32,
            height: tall as f32,
            room: line.room,
            baseline: line.room + line.baseline,
        })
    }

    /// A digit or the colon, `height` pixels tall. `glass`: the wallpaper can
    /// show through it, frosted.
    pub fn lock_sign(
        &self,
        design: Design,
        piece: Piece,
        height: f32,
        glass: bool,
    ) -> Result<SignArt> {
        let style = design.style;
        if style.is_glass() {
            let sign = Sign::new(self, design.cut, piece.sign, height)?;
            // Without glass behind it, only as clear as it can be read.
            let milk = if glass { design.milk() } else { 0.93 };
            let (width, tall) = sign.cell.whole();
            return Ok(SignArt {
                shadow: self.draw(width, tall, |dc| paint_sign_shadow(dc, &sign))?,
                glass: glass
                    .then(|| self.draw(width, tall, |dc| paint_frost(dc, &sign, design)))
                    .transpose()?,
                light: self.draw(width, tall, |dc| paint_light(dc, &sign, style, milk))?,
                width: width as f32,
                height: tall as f32,
            });
        }
        let cell = cell_of(style, piece.sign, height);
        let (width, tall) = cell.whole();
        Ok(SignArt {
            shadow: self.draw(width, tall, |dc| {
                styles::paint_under(&Page::new(self, dc, cell)?, style, piece)
            })?,
            glass: None,
            light: self.draw(width, tall, |dc| {
                styles::paint_over(&Page::new(self, dc, cell)?, style, piece)
            })?,
            width: width as f32,
            height: tall as f32,
        })
    }

    /// What the sky is like at `minute`, for the style that has one, over
    /// numerals `width` and `height` pixels large.
    pub fn lock_sky(
        &self,
        style: LockClockStyle,
        minute: u16,
        width: f32,
        height: f32,
    ) -> Result<Option<SkyArt>> {
        if style != LockClockStyle::Horizon {
            return Ok(None);
        }
        let (cell, tall) = sky_cell(style, width, height);
        let whole = (width + cell.room * 2.0).ceil() as u32;
        Ok(Some(SkyArt {
            brush: self.draw(whole, tall, |dc| {
                styles::paint_sky(&Page::new(self, dc, cell)?, minute)
            })?,
            width: whole as f32,
            height: tall as f32,
            over: cell.room + height * styles::SKY,
            room: cell.room,
        }))
    }
}

fn cell_of(style: LockClockStyle, sign: char, height: f32) -> Cell {
    let measures = measures(style);
    let width = if sign.is_ascii_digit() {
        measures.digit
    } else {
        measures.colon
    };
    Cell {
        width: width * height,
        height,
        room: lock_room(style, height),
    }
}

/// The sky's place in its drawing, and how tall that is: down to the numerals.
fn sky_cell(style: LockClockStyle, width: f32, height: f32) -> (Cell, u32) {
    let room = lock_room(style, height);
    let cell = Cell {
        width,
        height,
        room,
    };
    (cell, (height * styles::SKY + room).ceil() as u32)
}

fn fill(dc: &ID2D1DeviceContext, shape: &ID2D1Geometry, color: D2D1_COLOR_F) -> Result<()> {
    // SAFETY: The brush and the shape live through the call.
    unsafe {
        let brush = dc.CreateSolidColorBrush(&color, None)?;
        dc.FillGeometry(shape, &brush, None);
    }
    Ok(())
}

/// Fills the part of a sign less than `depth` away from its outline: what a pen
/// twice as wide draws along it, clipped to the sign. Finding the shape of that
/// part would take ten times as long.
fn fill_edge(dc: &ID2D1DeviceContext, sign: &Sign, depth: f32, ink: &ID2D1Brush) -> Result<()> {
    let (width, height) = sign.cell.whole();
    let mut clip = D2D1_LAYER_PARAMETERS1 {
        contentBounds: D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: width as f32,
            bottom: height as f32,
        },
        geometricMask: ManuallyDrop::new(Some(sign.shape.clone())),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: 1.0,
        ..Default::default()
    };
    // SAFETY: The shape, the brush and the structures live through the calls, and
    // the layer gives its shape back once.
    unsafe {
        let pen = dc.GetFactory()?.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            },
            None,
        );
        if let Ok(pen) = &pen {
            dc.PushLayer(&clip, None);
            dc.DrawGeometry(&sign.shape, ink, depth * 2.0, pen);
            dc.PopLayer();
        }
        ManuallyDrop::drop(&mut clip.geometricMask);
        pen?;
    }
    Ok(())
}

fn plain(dc: &ID2D1DeviceContext, color: D2D1_COLOR_F) -> Result<ID2D1Brush> {
    // SAFETY: The colour lives through the call.
    Ok(unsafe { dc.CreateSolidColorBrush(&color, None)? }.cast()?)
}

fn blend(
    dc: &ID2D1DeviceContext,
    from: Vector2,
    to: Vector2,
    stops: &[(f32, D2D1_COLOR_F)],
) -> Result<ID2D1Brush> {
    let stops: Vec<_> = stops
        .iter()
        .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
        .collect();
    // SAFETY: The stops and the structures live through the calls.
    unsafe {
        let stops = dc.CreateGradientStopCollection(
            &stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        )?;
        let brush = dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: from,
                endPoint: to,
            },
            None,
            &stops,
        )?;
        Ok(brush.cast()?)
    }
}

/// What `paint` draws, out of focus.
fn blurred(
    dc: &ID2D1DeviceContext,
    deviation: f32,
    paint: impl FnOnce(&ID2D1DeviceContext) -> Result<()>,
) -> Result<ID2D1Image> {
    // SAFETY: The target and the transform are put back before the effect is
    // used; its value lives through the call.
    unsafe {
        let target = dc.GetTarget()?;
        let mut transform = Matrix3x2::default();
        dc.GetTransform(&mut transform);
        let sharp = dc.CreateCommandList()?;
        dc.SetTarget(&sharp);
        dc.SetTransform(&Matrix3x2::identity());
        let painted = paint(dc);
        dc.SetTarget(&target);
        dc.SetTransform(&transform);
        painted?;
        sharp.Close()?;
        let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        blur.SetInput(0, &sharp, true);
        blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
            D2D1_PROPERTY_TYPE_FLOAT,
            &deviation.to_le_bytes(),
        )?;
        Ok(blur.GetOutput()?)
    }
}

/// What `paint` draws of a sign, out of focus and kept inside of it.
fn paint_slope(
    dc: &ID2D1DeviceContext,
    Sign { shape, cell }: &Sign,
    spread: f32,
    paint: impl FnOnce(&ID2D1DeviceContext) -> Result<()>,
) -> Result<()> {
    let soft = blurred(dc, spread, paint)?;
    let (width, height) = cell.whole();
    // SAFETY: The image, the brush and the shape live through the calls.
    unsafe {
        let brush = dc.CreateImageBrush(
            &soft,
            &D2D1_IMAGE_BRUSH_PROPERTIES {
                sourceRectangle: D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: width as f32,
                    bottom: height as f32,
                },
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
            },
            None,
        )?;
        dc.FillGeometry(shape, &brush, None);
    }
    Ok(())
}

fn paint_sign_shadow(dc: &ID2D1DeviceContext, sign: &Sign) -> Result<()> {
    paint_shadow(dc, sign.cell.height * SHADOW, |dc| {
        fill(dc, &sign.shape, rgb(0.0, 0.0, 0.0, 0.17))
    })
}

fn paint_date(
    dc: &ID2D1DeviceContext,
    style: LockClockStyle,
    line: &DateLine,
    height: f32,
) -> Result<()> {
    let ink = styles::date_ink(style);
    let write = |dc: &ID2D1DeviceContext, color| {
        // SAFETY: The brush and the layout live through the calls.
        unsafe {
            let ink = dc.CreateSolidColorBrush(&color, None)?;
            let at = Vector2::new(line.room, line.room);
            dc.DrawTextLayout(at, &line.layout, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        anyhow::Ok(())
    };
    paint_shadow(dc, height * SHADOW * 0.7, |dc| {
        write(dc, rgb(0.0, 0.0, 0.0, ink.shadow))
    })?;
    write(dc, ink.color)
}

fn paint_shadow(
    dc: &ID2D1DeviceContext,
    deviation: f32,
    paint: impl FnOnce(&ID2D1DeviceContext) -> Result<()>,
) -> Result<()> {
    let shadow = blurred(dc, deviation, paint)?;
    // SAFETY: The image lives through the call.
    unsafe {
        dc.DrawImage(
            &shadow,
            None,
            None,
            D2D1_INTERPOLATION_MODE_LINEAR,
            D2D1_COMPOSITE_MODE_SOURCE_OVER,
        );
    }
    Ok(())
}

/// How much of the frosted wallpaper shows where: all of it along the edges of
/// clear glass.
fn paint_frost(dc: &ID2D1DeviceContext, sign: &Sign, design: Design) -> Result<()> {
    let Sign { shape, cell } = sign;
    fill(dc, shape, white(design.frost()))?;
    if design.style == LockClockStyle::Frosted {
        return Ok(());
    }
    paint_slope(dc, sign, LENS.spread * cell.height, |dc| {
        fill_edge(
            dc,
            sign,
            LENS.depth * cell.height,
            &plain(dc, white(LENS.alpha))?,
        )
    })
}

/// The light on the glass. `milk`: how white it is.
fn paint_light(
    dc: &ID2D1DeviceContext,
    sign: &Sign,
    style: LockClockStyle,
    milk: f32,
) -> Result<()> {
    let Sign { shape, cell } = sign;
    let Cell { height, room, .. } = cell;
    let (top, bottom) = (*room, room + height);
    let down = |stops: &[(f32, D2D1_COLOR_F)]| {
        blend(dc, Vector2::new(0.0, top), Vector2::new(0.0, bottom), stops)
    };
    // SAFETY: The shapes and the brushes live through the calls.
    unsafe {
        let factory = dc.GetFactory()?;
        if style == LockClockStyle::Frosted {
            let body = down(&[
                (0.0, white((milk * 1.10).min(0.97))),
                (1.0, white(milk * 0.94)),
            ])?;
            dc.FillGeometry(shape, &body, None);
            // Matt: no more than the edge itself, lighter where the light is.
            let line = down(&[(0.0, white(0.42)), (0.5, white(0.20)), (1.0, white(0.14))])?;
            return fill_edge(dc, sign, RING * height, &line);
        }
        let body = down(&[
            (0.0, white((milk * 1.20).min(0.97))),
            (0.45, white(milk)),
            (1.0, white(milk * 0.85)),
        ])?;
        dc.FillGeometry(shape, &body, None);
        let facing_light = |depth: f32| {
            let by = depth * height;
            facing(&factory, shape, (by * 0.70, by))
        };
        let glow = facing_light(GLOW.depth)?;
        paint_slope(dc, sign, GLOW.spread * height, |dc| {
            fill(dc, &glow, white(GLOW.alpha))
        })?;
        let glow = facing_light(-GLOW.depth)?;
        paint_slope(dc, sign, GLOW.spread * height, |dc| {
            fill(dc, &glow, white(GLOW.alpha * 0.6))
        })?;
        fill_edge(dc, sign, RING * height, &plain(dc, white(0.17))?)?;
        // Brightest at the corner that it comes from, or goes to.
        let across = |stops: &[(f32, D2D1_COLOR_F)]| {
            let (right, bottom) = (room + cell.width, bottom);
            blend(
                dc,
                Vector2::new(*room, top),
                Vector2::new(right, bottom),
                stops,
            )
        };
        let lit = across(&[(0.0, white(0.98)), (0.45, white(0.68)), (1.0, white(0.42))])?;
        dc.FillGeometry(&facing_light(LIT)?, &lit, None);
        let spark = across(&[(0.0, white(0.26)), (0.55, white(0.46)), (1.0, white(0.86))])?;
        dc.FillGeometry(&facing_light(-SPARK)?, &spark, None);
        Ok(())
    }
}

/// For tests that draw.
#[cfg(test)]
pub fn private_gfx() -> Result<(windows::System::DispatcherQueueController, Gfx)> {
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
        DispatcherQueueOptions,
    };
    // SAFETY: A private dispatcher on this test thread.
    let queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    Ok((queue, Gfx::new()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use muelle_config::LockClockFont;
    use std::{cell::RefCell, rc::Rc};
    use windows::Win32::Graphics::Direct2D::{
        CLSID_D2D1ColorMatrix,
        Common::{
            D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN, D2D1_FIGURE_END, D2D1_FILL_MODE,
            D2D1_PATH_SEGMENT, ID2D1SimplifiedGeometrySink, ID2D1SimplifiedGeometrySink_Impl,
        },
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
        D2D1_COLORMATRIX_PROP_CLAMP_OUTPUT, D2D1_COLORMATRIX_PROP_COLOR_MATRIX,
        D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_EXTEND_MODE_MIRROR,
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GEOMETRY_SIMPLIFICATION_OPTION_LINES,
        D2D1_LAYER_PARAMETERS1, D2D1_MAP_OPTIONS_READ, D2D1_PROPERTY_TYPE_BOOL,
        D2D1_PROPERTY_TYPE_MATRIX_5X4, D2D1CreateFactory, ID2D1Bitmap1, ID2D1Factory,
    };

    const STYLES: [LockClockStyle; 5] = [
        LockClockStyle::Glass,
        LockClockStyle::Frosted,
        LockClockStyle::Flip,
        LockClockStyle::Horizon,
        LockClockStyle::Bricks,
    ];

    fn design(style: LockClockStyle) -> Design {
        Design::of(&Config {
            lock_clock_style: style,
            ..Default::default()
        })
    }

    /// Every style, and clear glass in every typeface.
    fn designs() -> impl Iterator<Item = Design> {
        let glass = design(LockClockStyle::Glass);
        let fonts = LockClockFont::ALL.into_iter().flat_map(move |font| {
            [0, 100].map(|weight| Design {
                cut: Cut { font, weight },
                ..glass
            })
        });
        STYLES.into_iter().map(design).chain(fonts)
    }

    #[test]
    fn only_the_glass_styles_should_change_with_the_typeface_and_the_sliders() {
        let other = |style| {
            Design::of(&Config {
                lock_clock_style: style,
                lock_clock_font: LockClockFont::Serif,
                lock_clock_weight: 10,
                lock_clock_translucency: 90,
                ..Default::default()
            })
        };
        for style in STYLES {
            assert_eq!(other(style) != design(style), style.is_glass(), "{style:?}");
        }
    }

    #[test]
    fn glass_should_go_from_white_to_clear_and_stay_matt_when_it_is_frosted() {
        for style in [LockClockStyle::Glass, LockClockStyle::Frosted] {
            let at = |translucency| Design {
                translucency,
                ..design(style)
            };
            for (less, more) in (0..100).map(|clear| (at(clear), at(clear + 1))) {
                assert!(less.milk() > more.milk() && less.frost() >= more.frost());
            }
            assert!(at(0).milk() > 0.9 && at(0).frost() == 1.0, "{style:?}");
            assert!(at(100).milk() < 0.15, "{style:?}");
            let matt = style == LockClockStyle::Frosted;
            assert_eq!(at(100).frost() == 1.0, matt, "{style:?}");
            assert!(matt || at(100).frost() < 0.2);
        }
    }

    #[test]
    fn signs_should_follow_each_other_with_the_same_space_between() {
        for style in designs() {
            let (signs, width) = line_up(style, "9:41");
            let order: String = signs.iter().map(|(sign, _)| *sign).collect();
            assert_eq!(order, "9:41");
            let wide = |sign: &str| line_up(style, sign).1;
            assert!((signs[1].1 - wide("9") - style.space()).abs() < 1e-4);
            assert!((width - signs[3].1 - wide("1")).abs() < 1e-4);
            assert_eq!(line_up(style, "").1, 0.0);
        }
    }

    #[test]
    fn no_time_should_be_wider_than_the_widest() {
        for style in designs() {
            for minute in 0..24 * 60 {
                let time = format!("{}:{:02}", minute / 60, minute % 60);
                assert!(line_up(style, &time).1 <= widest(style) + 1e-4, "{style:?}");
            }
        }
    }

    /// A picture in memory to draw on, and to read back.
    struct Easel<'a> {
        gfx: &'a Gfx,
        dc: ID2D1DeviceContext,
        size: D2D_SIZE_U,
        target: ID2D1Bitmap1,
    }

    fn pixels(
        options: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS,
    ) -> D2D1_BITMAP_PROPERTIES1 {
        D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: options,
            ..Default::default()
        }
    }

    impl<'a> Easel<'a> {
        fn new(gfx: &'a Gfx, width: u32, height: u32) -> Result<Self> {
            let size = D2D_SIZE_U { width, height };
            // SAFETY: A private device and bitmap.
            unsafe {
                let dc = gfx
                    ._d2d
                    .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
                let target = dc.CreateBitmap(
                    size,
                    None,
                    0,
                    &pixels(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW),
                )?;
                dc.SetTarget(&target);
                dc.BeginDraw();
                dc.Clear(None);
                Ok(Self {
                    gfx,
                    dc,
                    size,
                    target,
                })
            }
        }

        /// Draws a whole clock as the window puts it together. `frost`: what
        /// shows through glass.
        fn clock(
            &self,
            design: Design,
            (time, minute, date): (&str, u16, &str),
            (left, top): (f32, f32),
            tall: f32,
            frost: Option<&windows::Win32::Graphics::Direct2D::ID2D1ImageBrush>,
        ) -> Result<()> {
            let dc = &self.dc;
            let style = design.style;
            let (signs, width) = line_up(design, time);
            let room = lock_room(style, tall);
            let to = |x: f32, y: f32| {
                // SAFETY: The matrix lives through the call.
                unsafe { dc.SetTransform(&Matrix3x2::translation(x.round(), y.round())) };
            };
            if style == LockClockStyle::Horizon {
                to(left - room, top - room - tall * styles::SKY);
                let (cell, _) = sky_cell(style, width * tall, tall);
                styles::paint_sky(&Page::new(self.gfx, dc, cell)?, minute)?;
            }
            let count = signs.len();
            for over in [false, true] {
                for (index, &(sign, start)) in signs.iter().enumerate() {
                    let (x, y) = ((left + start * tall).round() - room, top - room);
                    to(x, y);
                    let piece = Piece {
                        sign,
                        place: count - 1 - index,
                    };
                    let shape;
                    let cell;
                    if style.is_glass() {
                        let sign = Sign::new(self.gfx, design.cut, sign, tall)?;
                        if !over {
                            paint_sign_shadow(dc, &sign)?;
                            continue;
                        }
                        (shape, cell) = (Some(sign.shape), sign.cell);
                    } else {
                        cell = cell_of(style, sign, tall);
                        let page = Page::new(self.gfx, dc, cell)?;
                        if !over {
                            styles::paint_under(&page, style, piece)?;
                            continue;
                        }
                        shape = None;
                    }
                    match shape {
                        Some(shape) => {
                            let sign = Sign { shape, cell };
                            if let Some(frost) = frost {
                                self.frosted(&sign, design, frost, (x.round(), y.round()))?;
                            }
                            let milk = if frost.is_some() { design.milk() } else { 0.93 };
                            paint_light(dc, &sign, style, milk)?;
                        }
                        None => {
                            styles::paint_over(&Page::new(self.gfx, dc, cell)?, style, piece)?;
                        }
                    }
                }
            }
            if !date.is_empty() {
                let line = DateLine::new(self.gfx, style, date, tall)?;
                to(
                    left + (width * tall - line.width) / 2.0 - line.room,
                    top - tall * measures(style).gap - line.room - line.baseline,
                );
                paint_date(dc, style, &line, tall)?;
            }
            to(0.0, 0.0);
            Ok(())
        }

        /// The frosted wallpaper in a sign that starts `at` in the picture, as
        /// strong as its mask says.
        fn frosted(
            &self,
            sign: &Sign,
            design: Design,
            frost: &windows::Win32::Graphics::Direct2D::ID2D1ImageBrush,
            at: (f32, f32),
        ) -> Result<()> {
            let dc = &self.dc;
            let mask = blurred(dc, 0.0, |dc| paint_frost(dc, sign, design))?;
            let (width, height) = sign.cell.whole();
            let whole = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: width as f32,
                bottom: height as f32,
            };
            // SAFETY: The brushes and the structures live through the calls.
            unsafe {
                let mask: ID2D1Brush = dc
                    .CreateImageBrush(
                        &mask,
                        &D2D1_IMAGE_BRUSH_PROPERTIES {
                            sourceRectangle: whole,
                            extendModeX: D2D1_EXTEND_MODE_CLAMP,
                            extendModeY: D2D1_EXTEND_MODE_CLAMP,
                            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
                        },
                        None,
                    )?
                    .cast()?;
                frost.SetTransform(&Matrix3x2::translation(-at.0, -at.1));
                dc.PushLayer(
                    &D2D1_LAYER_PARAMETERS1 {
                        contentBounds: whole,
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(Some(mask)),
                        ..Default::default()
                    },
                    None,
                );
                dc.FillRectangle(&whole, frost);
                dc.PopLayer();
            }
            Ok(())
        }

        /// The pixels (BGRA, premultiplied).
        fn finish(self) -> Result<Vec<u8>> {
            let D2D_SIZE_U { width, height } = self.size;
            // SAFETY: Reads a private bitmap back once it is done.
            unsafe {
                self.dc.EndDraw(None, None)?;
                let read = self.dc.CreateBitmap(
                    self.size,
                    None,
                    0,
                    &pixels(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW),
                )?;
                read.CopyFromBitmap(None, &self.target, None)?;
                let map = read.Map(D2D1_MAP_OPTIONS_READ)?;
                let mut pixels = Vec::with_capacity((width * height * 4) as usize);
                for row in 0..height {
                    pixels.extend_from_slice(std::slice::from_raw_parts(
                        map.bits.add((row * map.pitch) as usize),
                        (width * 4) as usize,
                    ));
                }
                read.Unmap()?;
                Ok(pixels)
            }
        }
    }

    /// "flip", or "glass:serif:75:60" with a typeface, a weight and a
    /// translucency.
    fn design_named(name: &str) -> Result<Design> {
        let mut parts = name.split(':');
        let mut config = Config {
            lock_clock_style: serde_json::from_value(serde_json::json!(parts.next()))?,
            ..Default::default()
        };
        if let Some(font) = parts.next() {
            config.lock_clock_font = serde_json::from_value(serde_json::json!(font))?;
        }
        if let Some(weight) = parts.next() {
            config.lock_clock_weight = weight.parse()?;
        }
        if let Some(clear) = parts.next() {
            config.lock_clock_translucency = clear.parse()?;
        }
        Ok(Design::of(&config))
    }

    /// Draws `MUELLE_LOCK_LINES` ("glass 12:21|flip 9:41", see `design_named`)
    /// over a picture and writes the pixels (BGRA) to `MUELLE_LOCK_PREVIEW` to look at them. The
    /// picture is pixels too, `MUELLE_LOCK_SIZE` ("1210x710") of them.
    #[test]
    #[ignore = "writes a preview of the lock-screen clock"]
    fn preview_lock_clock() -> Result<()> {
        let var = |name: &str| std::env::var(name).ok();
        let (Some(out), Some(back)) = (var("MUELLE_LOCK_PREVIEW"), var("MUELLE_LOCK_BACK")) else {
            return Ok(());
        };
        let size = var("MUELLE_LOCK_SIZE").unwrap_or_else(|| "1210x710".into());
        let (width, height) = size.split_once('x').context("size")?;
        let lines = var("MUELLE_LOCK_LINES").unwrap_or_else(|| "glass 12:21".into());
        let tall: f32 = var("MUELLE_LOCK_HEIGHT").map_or(Ok(185.0), |tall| tall.parse())?;
        let date = var("MUELLE_LOCK_DATE").unwrap_or_default();
        let (_queue, gfx) = private_gfx()?;
        let easel = Easel::new(&gfx, width.parse()?, height.parse()?)?;
        let wallpaper = std::fs::read(back)?;
        let D2D_SIZE_U { width, height } = easel.size;
        assert_eq!(wallpaper.len(), (width * height * 4) as usize);
        let dc = &easel.dc;
        // SAFETY: Drawing on a private bitmap, here and right below.
        let frost = unsafe {
            let wallpaper = dc.CreateBitmap(
                easel.size,
                Some(wallpaper.as_ptr().cast()),
                width * 4,
                &pixels(D2D1_BITMAP_OPTIONS_NONE),
            )?;
            let sharp = D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
            dc.DrawBitmap(&wallpaper, None, 1.0, sharp, None, None);
            // As the compositor would frost it.
            let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
            blur.SetInput(0, &wallpaper, true);
            blur.SetValue(
                D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                D2D1_PROPERTY_TYPE_FLOAT,
                &14.0f32.to_le_bytes(),
            )?;
            blur.GetOutput()?.cast::<ID2D1Image>()?
        };
        let toned = |design: Design| unsafe {
            let vivid = dc.CreateEffect(&CLSID_D2D1ColorMatrix)?;
            vivid.SetInput(0, &frost, true);
            let matrix = design.tone().matrix();
            vivid.SetValue(
                D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32,
                D2D1_PROPERTY_TYPE_MATRIX_5X4,
                std::slice::from_raw_parts(matrix.as_ptr().cast(), size_of_val(&matrix)),
            )?;
            vivid.SetValue(
                D2D1_COLORMATRIX_PROP_CLAMP_OUTPUT.0 as u32,
                D2D1_PROPERTY_TYPE_BOOL,
                &1i32.to_le_bytes(),
            )?;
            let brush = dc.CreateImageBrush(
                &vivid.GetOutput()?,
                &D2D1_IMAGE_BRUSH_PROPERTIES {
                    sourceRectangle: D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: width as f32,
                        bottom: height as f32,
                    },
                    extendModeX: D2D1_EXTEND_MODE_MIRROR,
                    extendModeY: D2D1_EXTEND_MODE_MIRROR,
                    interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
                },
                None,
            )?;
            anyhow::Ok(brush)
        };
        let lines: Vec<&str> = lines.split('|').collect();
        let each = height as f32 / lines.len() as f32;
        for (index, line) in lines.iter().enumerate() {
            let (style, time) = line.split_once(' ').context("style and time")?;
            let design = design_named(style)?;
            // Or just some digits.
            let (hours, minutes) = time.split_once(':').unwrap_or(("0", "0"));
            let minute = hours.parse::<u16>()? * 60 + minutes.parse::<u16>()?;
            let left = (width as f32 - line_up(design, time).1 * tall) / 2.0;
            let over = measures(design.style).over * tall;
            let top = each * (index as f32 + 0.5) - (tall + over) / 2.0 + over;
            easel.clock(
                design,
                (time, minute, &date),
                (left, top),
                tall,
                Some(&toned(design)?),
            )?;
        }
        std::fs::write(&out, easel.finish()?)?;
        Ok(())
    }

    /// The outlines of the glass numerals, which Settings draws itself: see
    /// `scripts/Export-ClockStyles.ps1`.
    #[test]
    #[ignore = "writes the outlines of the numerals for Settings"]
    fn export_lock_numerals() -> Result<()> {
        const TIME: &str = "9:41";
        let Ok(folder) = std::env::var("MUELLE_LOCK_EXPORT") else {
            return Ok(());
        };
        // SAFETY: Plain creation, for this thread alone.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let mut fonts = serde_json::Map::new();
        for font in LockClockFont::ALL {
            let mut weights = Vec::new();
            for weight in (0..=100).step_by(10) {
                let design = Design {
                    cut: Cut { font, weight },
                    ..design(LockClockStyle::Glass)
                };
                let (places, wide) = line_up(design, TIME);
                let mut path = String::new();
                for (sign, start) in places {
                    let shape = crate::gfx::numerals::sign_shape(&factory, design.cut, sign)?;
                    path += &svg_path(&shape, start * 1000.0)?;
                }
                weights.push(serde_json::json!({
                    "width": (wide * 1000.0).round() as i32, "path": path,
                }));
            }
            let named = serde_json::to_value(font)?;
            let name = named.as_str().context("a typeface without a name")?;
            fonts.insert(name.into(), weights.into());
        }
        std::fs::write(
            std::path::Path::new(&folder).join("numerals.json"),
            serde_json::to_string(&fonts)?,
        )?;
        Ok(())
    }

    /// A shape as Settings can draw it, in thousandths of a numeral's height,
    /// moved to the right by `left`. Lines will do: it is drawn small.
    fn svg_path(shape: &ID2D1Geometry, left: f32) -> Result<String> {
        let rings = Rc::new(RefCell::new(Vec::new()));
        let sink: ID2D1SimplifiedGeometrySink = Rings(rings.clone()).into();
        // SAFETY: The sink lives through the call.
        unsafe {
            shape.Simplify(D2D1_GEOMETRY_SIMPLIFICATION_OPTION_LINES, None, 0.5, &sink)?;
        }
        let mut path = String::new();
        for ring in rings.take() {
            let mut from = (0, 0);
            for (index, at) in without_needless(&ring).into_iter().enumerate() {
                let at = ((at.X + left).round() as i32, at.Y.round() as i32);
                path += &if index == 0 {
                    format!("M{} {}", at.0, at.1)
                } else {
                    format!("l{} {}", at.0 - from.0, at.1 - from.1)
                };
                from = at;
            }
            path += "z";
        }
        Ok(path)
    }

    /// The points of a line without those that it passes close by anyway.
    fn without_needless(line: &[Vector2]) -> Vec<Vector2> {
        const CLOSE: f32 = 1.2;
        let &[first, .., last] = line else {
            return line.to_vec();
        };
        let along = last - first;
        let away = |at: Vector2| {
            let from = at - first;
            let length = along.X.hypot(along.Y);
            if length < 1.0 {
                from.X.hypot(from.Y)
            } else {
                (from.X * along.Y - from.Y * along.X).abs() / length
            }
        };
        let (farthest, distance) = line
            .iter()
            .map(|at| away(*at))
            .enumerate()
            .max_by(|one, other| one.1.total_cmp(&other.1))
            .unwrap_or_default();
        if distance < CLOSE {
            return vec![first, last];
        }
        let mut kept = without_needless(&line[..=farthest]);
        kept.pop();
        kept.extend(without_needless(&line[farthest..]));
        kept
    }

    /// Takes the outlines of a shape apart.
    #[windows::core::implement(ID2D1SimplifiedGeometrySink)]
    struct Rings(Rc<RefCell<Vec<Vec<Vector2>>>>);

    impl ID2D1SimplifiedGeometrySink_Impl for Rings_Impl {
        fn SetFillMode(&self, _mode: D2D1_FILL_MODE) {}

        fn SetSegmentFlags(&self, _flags: D2D1_PATH_SEGMENT) {}

        fn BeginFigure(&self, start: &Vector2, _begin: D2D1_FIGURE_BEGIN) {
            self.0.borrow_mut().push(vec![*start]);
        }

        fn AddLines(&self, points: *const Vector2, count: u32) {
            if let Some(ring) = self.0.borrow_mut().last_mut() {
                // SAFETY: Direct2D passes that many points.
                ring.extend(unsafe { std::slice::from_raw_parts(points, count as usize) });
            }
        }

        fn AddBeziers(&self, _curves: *const D2D1_BEZIER_SEGMENT, _count: u32) {
            unreachable!("only lines were asked for");
        }

        fn EndFigure(&self, _end: D2D1_FIGURE_END) {}

        fn Close(&self) -> windows::core::Result<()> {
            Ok(())
        }
    }

    /// Draws each of the other styles on nothing, for the pictures in Settings:
    /// see `scripts/Export-ClockStyles.ps1`, which turns them into PNG files.
    #[test]
    #[ignore = "writes the pictures of the styles for Settings"]
    fn export_lock_styles() -> Result<()> {
        const TALL: f32 = 160.0;
        const TIME: (&str, u16, &str) = ("9:41", 9 * 60 + 41, "");
        let Ok(folder) = std::env::var("MUELLE_LOCK_EXPORT") else {
            return Ok(());
        };
        let folder = std::path::PathBuf::from(folder);
        let mut described = serde_json::Map::new();
        let (_queue, gfx) = private_gfx()?;
        for style in STYLES {
            let named = serde_json::to_value(style)?;
            let name = named.as_str().context("a style without a name")?;
            let Measures {
                scale,
                date,
                gap,
                over,
                ..
            } = measures(style);
            let part = |pixels: f32| (pixels / TALL * 1000.0).round() as i32;
            if style.is_glass() {
                described.insert(
                    name.into(),
                    serde_json::json!({
                        "scale": 1.0, "over": part(over * TALL),
                        "date": part(date * TALL), "gap": part(gap * TALL),
                    }),
                );
                continue;
            }
            let design = design(style);
            let (room, wide) = (lock_room(style, TALL), line_up(design, TIME.0).1);
            // The date is not in the picture: Settings writes it.
            let above = if style == LockClockStyle::Horizon {
                over
            } else {
                0.0
            };
            let width = (wide * TALL + room * 2.0).ceil();
            let height = ((1.0 + above) * TALL + room * 2.0).ceil();
            let easel = Easel::new(&gfx, width as u32, height as u32)?;
            easel.clock(design, TIME, (room, room + above * TALL), TALL, None)?;
            std::fs::write(folder.join(format!("{name}.bgra")), easel.finish()?)?;
            described.insert(
                name.into(),
                serde_json::json!({
                    "pixels": [width as u32, height as u32], "scale": (f64::from(scale) * 100.0).round() / 100.0,
                    "width": part(wide * TALL), "over": part(over * TALL),
                    "picture": [-part(room), -part(room + above * TALL), part(width), part(height)],
                    "date": part(date * TALL), "gap": part(gap * TALL),
                }),
            );
        }
        let described = serde_json::to_string_pretty(&described)?;
        std::fs::write(folder.join("styles.json"), described)?;
        Ok(())
    }
}
