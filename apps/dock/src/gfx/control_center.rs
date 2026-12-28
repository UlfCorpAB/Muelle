//! What the control center is drawn with: its symbols, a song's cover, text
//! on a few lines, and the line being written.
use super::*;
use windows::Win32::{
    Graphics::{
        Direct2D::{ID2D1DeviceContext5, ID2D1LinearGradientBrush, ID2D1SolidColorBrush},
        DirectWrite::{DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_RANGE},
    },
    UI::Shell::SHCreateMemStream,
};

/// Strokes and shapes on a square of 24 units, as SVG writes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelSymbol {
    Next,
    Recent,
    Note,
    /// The "+" on the dot.
    Add,
    Tick,
    Play,
    Stop,
    Plus,
    Cross,
    Back,
    Undo,
    Minus,
    Dark,
    Lyrics,
    Clock,
    Night,
    Sun,
    Speaker,
    Muted,
    Output,
    Headphones,
    Unfold,
}

impl PanelSymbol {
    fn svg(self) -> &'static str {
        match self {
            Self::Next => r##"<path d="M3 12h17M13 5l7 7-7 7" stroke-width="3"/>"##,
            Self::Recent => {
                r##"<path d="M3.5 12a8.5 8.5 0 1 0 2.7-6.2L3.5 8.3M3.5 3.7v4.6h4.6M12 7.3V12l3.3 2" stroke-width="2"/>"##
            }
            Self::Note => {
                r##"<path d="M6 3h8.5L19 7.5V21H6zM14 3v5h5M9.3 12.5h6.2M9.3 16.3h4.2" stroke-width="2"/>"##
            }
            Self::Add => r##"<path d="M5.5 12h13M12 5.5v13" stroke-width="3.2"/>"##,
            Self::Tick => r##"<path d="M5 12.5l4.5 4.5L19 7.5" stroke-width="2.4"/>"##,
            Self::Play => r##"<path d="M8 5.5v13l10.5-6.5z" fill="#fff"/>"##,
            Self::Stop => {
                r##"<path d="M8.5 7h7A1.5 1.5 0 0 1 17 8.5v7a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 7 15.5v-7A1.5 1.5 0 0 1 8.5 7z" fill="#fff"/>"##
            }
            Self::Plus => r##"<path d="M5 12h14M12 5v14" stroke-width="2.6"/>"##,
            Self::Cross => r##"<path d="M7 7l10 10M17 7L7 17" stroke-width="2.4"/>"##,
            Self::Back => r##"<path d="M14.5 6l-6 6 6 6" stroke-width="2.4"/>"##,
            Self::Undo => {
                r##"<path d="M8.5 5.5l-4 4 4 4M5 9.5h9a4.75 4.75 0 0 1 0 9.5h-3.5" stroke-width="2.2"/>"##
            }
            Self::Minus => r##"<path d="M5 12h14" stroke-width="2.6"/>"##,
            Self::Dark => {
                r##"<path d="M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17z"/><path d="M12 3.5a8.5 8.5 0 0 1 0 17z" fill="#fff"/>"##
            }
            Self::Lyrics => {
                r##"<path d="M5 5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-7l-4.5 3.5V17H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM7.5 9.5h9M7.5 12.8h5.5"/>"##
            }
            Self::Clock => {
                r##"<path d="M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM12 7v5l3.3 2"/>"##
            }
            Self::Night => r##"<path d="M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z"/>"##,
            Self::Sun => {
                r##"<path d="M12 8.2a3.8 3.8 0 1 0 0 7.6 3.8 3.8 0 0 0 0-7.6zM12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6L7 7M17 17l1.4 1.4M18.4 5.6L17 7M7 17l-1.4 1.4"/>"##
            }
            Self::Speaker => {
                r##"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" fill="#fff"/><path d="M15 9.2a4 4 0 0 1 0 5.6M17.6 6.7a7.5 7.5 0 0 1 0 10.6"/>"##
            }
            Self::Muted => {
                r##"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" fill="#fff"/><path d="M4 3.5l16.5 17" stroke-width="2.2"/>"##
            }
            Self::Output => {
                r##"<path d="M9 3h6a2.5 2.5 0 0 1 2.5 2.5v13A2.5 2.5 0 0 1 15 21H9a2.5 2.5 0 0 1-2.5-2.5v-13A2.5 2.5 0 0 1 9 3zM12 11.5a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 7.2v.1"/>"##
            }
            Self::Headphones => {
                r##"<path d="M4 15v-2.5a8 8 0 0 1 16 0V15M5.1 14h.8a1.6 1.6 0 0 1 1.6 1.6v2.8A1.6 1.6 0 0 1 5.9 20h-.8a1.6 1.6 0 0 1-1.6-1.6v-2.8A1.6 1.6 0 0 1 5.1 14zM18.1 14h.8a1.6 1.6 0 0 1 1.6 1.6v2.8a1.6 1.6 0 0 1-1.6 1.6h-.8a1.6 1.6 0 0 1-1.6-1.6v-2.8A1.6 1.6 0 0 1 18.1 14z"/>"##
            }
            Self::Unfold => r##"<path d="M6 9.5l6 6 6-6"/>"##,
        }
    }
}

/// Text as it is laid out, in logical pixels.
#[derive(Clone, Copy, Debug)]
pub struct Block<'a> {
    pub text: &'a str,
    pub size: f32,
    pub bold: bool,
    pub struck: bool,
    pub width: f32,
    /// What does not fit on these ends in "…".
    pub lines: u32,
}

/// How much larger than the green dot its picture is, for the rings around it.
pub const DOT_ROOM: f32 = 4.0;

/// A small rounded square with a few letters. All in pixels, but the
/// gradient's ends, which are shares of the side.
struct Badge<'a> {
    text: &'a str,
    text_size: f32,
    side: f32,
    radius: f32,
    from: ((f32, f32), D2D1_COLOR_F),
    to: ((f32, f32), D2D1_COLOR_F),
    edge: D2D1_COLOR_F,
    line: f32,
    ink: D2D1_COLOR_F,
}

impl Gfx {
    /// A symbol in white, to be used as a mask, `side` pixels square.
    pub fn panel_symbol(&self, symbol: PanelSymbol, side: f32) -> Result<CompositionSurfaceBrush> {
        let side = side.round().max(1.0);
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
            symbol.svg()
        );
        self.draw(side as u32, side as u32, |dc| {
            // SAFETY: The stream and the document live through the drawing.
            unsafe {
                let stream = SHCreateMemStream(Some(svg.as_bytes())).context("symbol")?;
                let dc: ID2D1DeviceContext5 = dc.cast()?;
                let size = D2D_SIZE_F {
                    width: side,
                    height: side,
                };
                dc.DrawSvgDocument(&dc.CreateSvgDocument(&stream, size)?);
            }
            Ok(())
        })
    }

    /// A song's cover as Session Desk makes them up: its initials on dark
    /// grey, `shade` percent light at the top left.
    pub fn song_cover(
        &self,
        initials: &str,
        shade: u8,
        side: f32,
        scale: f32,
    ) -> Result<CompositionSurfaceBrush> {
        let grey = |light: f32| rgb(light * 0.96, light * 0.985, light * 1.04, 1.0);
        self.badge(&Badge {
            text: initials,
            text_size: 10.0 * scale,
            side: side.round(),
            radius: side * 0.27,
            from: ((0.2, 0.0), grey(f32::from(shade) / 100.0)),
            to: ((0.8, 1.0), grey(0.13)),
            edge: rgb(1.0, 1.0, 1.0, 0.22),
            line: scale.round().max(1.0),
            ink: WHITE,
        })
    }

    /// The round light at the end of the control center's bottom shelf, on or
    /// off: `side` pixels across, and `DOT_ROOM` more around it.
    pub fn dot(
        &self,
        on: bool,
        light: bool,
        side: f32,
        scale: f32,
    ) -> Result<CompositionSurfaceBrush> {
        let whole = side + 2.0 * (DOT_ROOM * scale).round();
        let middle = Vector2::new(whole / 2.0, whole / 2.0);
        let circle = |radius: f32| D2D1_ELLIPSE {
            point: middle,
            radiusX: radius,
            radiusY: radius,
        };
        let radius = side / 2.0;
        self.draw(whole as u32, whole as u32, |dc| {
            // SAFETY: Everything passed lives through each call.
            unsafe {
                // Sunk into the shelf: a dark ring, and the light on its rim.
                let rings = if light { (0.2, 0.7) } else { (0.36, 0.14) };
                let dark = dc.CreateSolidColorBrush(&rgb(0.0, 0.0, 0.0, rings.0), None)?;
                let rim = dc.CreateSolidColorBrush(&rgb(1.0, 1.0, 1.0, rings.1), None)?;
                let line = 2.0 * scale;
                dc.DrawEllipse(&circle(radius + line / 2.0), &dark, line, None);
                let thin = 0.6 * scale;
                dc.DrawEllipse(&circle(radius + line + thin / 2.0), &rim, thin, None);
                if !on {
                    let grey = if light { 0.0 } else { 1.0 };
                    let off = dc.CreateSolidColorBrush(&rgb(grey, grey, grey, 0.1), None)?;
                    dc.FillEllipse(&circle(radius), &off);
                    return Ok(());
                }
                // Straight down and faint: anything rounder makes a ball of it.
                let ends = [middle.Y - radius, middle.Y + radius];
                let [from, to] = ends.map(|y| Vector2::new(middle.X, y));
                let shades = [rgb(0.373, 0.929, 0.486, 1.0), rgb(0.173, 0.765, 0.290, 1.0)];
                let lit = shaded(dc, (from, to), shades)?;
                dc.FillEllipse(&circle(radius), &lit);
            }
            Ok(())
        })
    }

    fn badge(&self, badge: &Badge<'_>) -> Result<CompositionSurfaceBrush> {
        let side = badge.side;
        let shape = |inset: f32| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: inset,
                top: inset,
                right: side - inset,
                bottom: side - inset,
            },
            radiusX: badge.radius - inset,
            radiusY: badge.radius - inset,
        };
        self.draw(side as u32, side as u32, |dc| {
            // SAFETY: Everything passed lives through each call.
            unsafe {
                let [(from, light), (to, dark)] = [badge.from, badge.to];
                let [from, to] = [from, to].map(|(x, y)| Vector2::new(side * x, side * y));
                let fill = shaded(dc, (from, to), [light, dark])?;
                dc.FillRoundedRectangle(&shape(0.0), &fill);
                let edge = dc.CreateSolidColorBrush(&badge.edge, None)?;
                dc.DrawRoundedRectangle(&shape(badge.line / 2.0), &edge, badge.line, None);
                let layout = self.block(badge.text, badge.text_size, true, side)?;
                layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                layout.SetMaxHeight(side)?;
                let ink = dc.CreateSolidColorBrush(&badge.ink, None)?;
                draw_layout(dc, &layout, (0.0, 0.0), &ink);
            }
            Ok(())
        })
    }

    /// How wide a line of text is, in the unit `size` is in.
    pub fn text_width(&self, text: &str, size: f32, bold: bool) -> Result<f32> {
        let layout = self.block(text, size, bold, 100_000.0)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: The metrics live through the call.
        unsafe { layout.GetMetrics(&raw mut metrics)? };
        Ok(metrics.width)
    }

    /// `text` in one layout `width` pixels wide, `size` in pixels too.
    fn block(&self, text: &str, size: f32, bold: bool, width: f32) -> Result<IDWriteTextLayout> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: The strings live through the calls.
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                text_font(),
                None,
                if bold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            set_text_direction(&format, text)?;
            Ok(self
                .dwrite
                .CreateTextLayout(&utf16, &format, width.max(1.0), 100_000.0)?)
        }
    }

    /// Text in white, to be used as a mask, on as many lines as it takes and
    /// is allowed.
    pub fn text_block(&self, block: Block<'_>, scale: f32) -> Result<LabelBrush> {
        let (size, width) = (block.size * scale, (block.width * scale).floor().max(1.0));
        let lines = block.lines.max(1) as usize;
        let mut text = block.text.to_owned();
        let mut layout = self.block(&text, size, block.bold, width)?;
        if let Some(mut end) = line_end(&layout, &text, lines)? {
            // Cut where the last line ends, and then for the "…" to fit.
            loop {
                text = format!("{}…", block.text[..end].trim_end());
                layout = self.block(&text, size, block.bold, width)?;
                if line_end(&layout, &text, lines)?.is_none() || end == 0 {
                    break;
                }
                end = block.text[..end]
                    .char_indices()
                    .next_back()
                    .map_or(0, |(at, _)| at);
            }
        }
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: The metrics and the layout live through the calls.
        unsafe {
            if block.struck {
                let all = DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: text.encode_utf16().count() as u32,
                };
                layout.SetStrikethrough(true, all)?;
            }
            layout.GetMetrics(&raw mut metrics)?;
        }
        let height = metrics.height.ceil().max(1.0);
        // Text that reads from the right keeps to the right edge.
        let left = metrics.left.max(0.0).floor();
        let shown = (metrics.width.ceil() + 1.0).clamp(1.0, width);
        let brush = self.draw(shown as u32, height as u32, |dc| {
            // SAFETY: The brush lives through the drawing.
            unsafe {
                let ink = dc.CreateSolidColorBrush(&WHITE, None)?;
                draw_layout(dc, &layout, (-left, 0.0), &ink);
            }
            Ok(())
        })?;
        Ok(LabelBrush {
            brush,
            width: shown,
            height,
        })
    }

    /// Where the caret goes at each of `stops` (in bytes) in a line of text,
    /// in pixels from its start.
    pub fn caret_places(
        &self,
        text: &str,
        size: f32,
        scale: f32,
        stops: &[usize],
    ) -> Result<Vec<f32>> {
        let layout = self.line(text, size * scale)?;
        let place = |stop: &usize| -> Result<f32> {
            let at = text[..*stop].encode_utf16().count() as u32;
            let (mut x, mut y) = (0.0, 0.0);
            let mut metrics = DWRITE_HIT_TEST_METRICS::default();
            // SAFETY: The results live through the call.
            unsafe {
                layout.HitTestTextPosition(at, false, &raw mut x, &raw mut y, &raw mut metrics)?;
            }
            Ok(x)
        };
        stops.iter().map(place).collect()
    }

    /// What shows of a line of text through an opening of `width` by
    /// `height` pixels, `shift` pixels into it; in white, for a mask.
    pub fn line_through(
        &self,
        text: &str,
        size: f32,
        scale: f32,
        (width, height): (f32, f32),
        shift: f32,
    ) -> Result<CompositionSurfaceBrush> {
        let layout = self.line(text, size * scale)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: The metrics live through the call.
        unsafe { layout.GetMetrics(&raw mut metrics)? };
        let top = ((height - metrics.height) / 2.0).round();
        self.draw(width.max(1.0) as u32, height.max(1.0) as u32, |dc| {
            // SAFETY: The brush lives through the drawing.
            unsafe {
                let ink = dc.CreateSolidColorBrush(&WHITE, None)?;
                draw_layout(dc, &layout, (-shift, top), &ink);
            }
            Ok(())
        })
    }

    /// One line, however long. Always from the left, so that the caret's
    /// places count from its start.
    fn line(&self, text: &str, size: f32) -> Result<IDWriteTextLayout> {
        let layout = self.block(text, size, false, 100_000.0)?;
        // SAFETY: Plain settings of our own layout.
        unsafe {
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            layout.SetTextAlignment(
                windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            layout.SetReadingDirection(
                windows::Win32::Graphics::DirectWrite::DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
            )?;
        }
        Ok(layout)
    }
}

/// From one colour to another, between two points.
fn shaded(
    dc: &ID2D1DeviceContext,
    (from, to): (Vector2, Vector2),
    [first, last]: [D2D1_COLOR_F; 2],
) -> Result<ID2D1LinearGradientBrush> {
    let stop = |position, color| D2D1_GRADIENT_STOP { position, color };
    // SAFETY: The stops live through the calls.
    unsafe {
        let stops = dc.CreateGradientStopCollection(
            &[stop(0.0, first), stop(1.0, last)],
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
        )?;
        let along = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: from,
            endPoint: to,
        };
        Ok(dc.CreateLinearGradientBrush(&along, None, &stops)?)
    }
}

unsafe fn draw_layout(
    dc: &ID2D1DeviceContext,
    layout: &IDWriteTextLayout,
    (x, y): (f32, f32),
    ink: &ID2D1SolidColorBrush,
) {
    // SAFETY: The caller keeps the layout and the brush alive.
    unsafe {
        dc.DrawTextLayout(Vector2::new(x, y), layout, ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
    }
}

/// Where the last of `most` lines ends, in bytes, if there are more.
fn line_end(layout: &IDWriteTextLayout, text: &str, most: usize) -> Result<Option<usize>> {
    let mut count = 0;
    // SAFETY: Without room it only counts them, and says that there was none.
    let _ = unsafe { layout.GetLineMetrics(None, &raw mut count) };
    if count as usize <= most {
        return Ok(None);
    }
    let mut lines = vec![DWRITE_LINE_METRICS::default(); count as usize];
    // SAFETY: There is room for as many as it said.
    unsafe { layout.GetLineMetrics(Some(&mut lines), &raw mut count)? };
    let units: u32 = lines[..most].iter().map(|line| line.length).sum();
    let mut seen = 0;
    let end = text.char_indices().find_map(|(at, sign)| {
        let past = seen >= units;
        seen += sign.len_utf16() as u32;
        past.then_some(at)
    });
    Ok(Some(end.unwrap_or(text.len())))
}
