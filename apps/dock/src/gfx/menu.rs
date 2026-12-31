//! What menus are drawn with. A whole menu is one picture: its texts,
//! symbols and lines are painted in one go, which is what makes it quick.
use super::*;
use windows::Win32::{
    Graphics::Direct2D::ID2D1DeviceContext5, Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    UI::Shell::SHCreateMemStream,
};

/// The symbol of a menu's row, in strokes on a square of 24 units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Hiding,
    Desktop,
    Tasks,
    Sliders,
    Gear,
    Power,
    Open,
    NewWindow,
    Window,
    CloseWindow,
    Pin,
    Remove,
    Shield,
    Folder,
    Picture,
    Undo,
    Quit,
    Stop,
    Bin,
    Apart,
    ToScreen,
    Search,
    Moon,
    Equals,
    /// Drawn by the menus themselves.
    Tick,
    More,
}

impl Sign {
    /// Whether what it stands for cannot be taken back: those rows are red.
    #[must_use]
    pub fn warns(self) -> bool {
        matches!(self, Self::Power | Self::Stop | Self::Bin)
    }

    fn strokes(self) -> &'static str {
        match self {
            Self::Hiding => r#"<path d="M3 5h18v14H3zM7 15.500h10"/>"#,
            Self::Desktop => r#"<path d="M3 5h18v11.500H3zM9 20h6"/>"#,
            Self::Tasks => r#"<path d="M3 12.500h4l3-7 4 13 3-6h4"/>"#,
            Self::Sliders => {
                r#"<path d="M4 8h9M17 8h3M4 16h3M11 16h9"/><circle cx="15" cy="8" r="2"/><circle cx="9" cy="16" r="2"/>"#
            }
            Self::Gear => {
                r#"<circle cx="12" cy="12" r="3.200"/><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.600 5.600l2.100 2.100M16.300 16.300l2.100 2.100M5.600 18.400l2.100-2.100M16.300 7.700l2.100-2.100"/>"#
            }
            Self::Power => r#"<path d="M12 3v8M7 6.300a8 8 0 1 0 10 0"/>"#,
            Self::Open => r#"<path d="M10 5H4.500v14.500H19V14M14 4h6v6M20 4l-9 9"/>"#,
            Self::NewWindow => r#"<path d="M8 8V4h12v12h-4M4 8h12v12H4z"/>"#,
            Self::Window => r#"<path d="M3 5h18v14H3zM3 9.500h18"/>"#,
            Self::CloseWindow => r#"<path d="M3 5h18v14H3zM9.500 9.500l5 5M14.500 9.500l-5 5"/>"#,
            Self::Pin => r#"<path d="M8.500 4h7l-1 6 3 3.500h-11l3-3.500zM12 13.500V20"/>"#,
            Self::Remove => r#"<circle cx="12" cy="12" r="8.500"/><path d="M8 12h8"/>"#,
            Self::Shield => {
                r#"<path d="M12 3l7.500 2.800v5.700c0 4.500-3 7.700-7.500 9.500-4.500-1.800-7.500-5-7.500-9.500V5.800z"/>"#
            }
            Self::Folder => r#"<path d="M3.500 5.500h6l2 2.500h9v11h-17z"/>"#,
            Self::Picture => {
                r#"<path d="M4 4.500h16v15H4zM4 16l5-4.500 4 3.500 2.500-2 4.500 4"/><circle cx="14.500" cy="8.800" r="1.300"/>"#
            }
            Self::Undo => {
                r#"<path d="M8.500 5.500l-4 4 4 4M5 9.500h9a4.750 4.750 0 0 1 0 9.500h-3.500"/>"#
            }
            Self::Quit => r#"<circle cx="12" cy="12" r="8.500"/><path d="M9 9l6 6M15 9l-6 6"/>"#,
            Self::Stop => {
                r#"<path d="M8.500 3.500h7l5 5v7l-5 5h-7l-5-5v-7zM9.500 9.500l5 5M14.500 9.500l-5 5"/>"#
            }
            Self::Bin => r#"<path d="M4.500 7h15M9.500 7V4.500h5V7M6.500 7l1 13h9l1-13"/>"#,
            Self::Apart => r#"<path d="M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z"/>"#,
            Self::ToScreen => {
                r#"<path d="M3 5.500h11v9.500H3zM6 19h5M16.500 10.250H22M19.500 7.750l2.500 2.500-2.500 2.500"/>"#
            }
            Self::Moon => r#"<path d="M19.500 14.500A8 8 0 0 1 9.500 4.500a8 8 0 1 0 10 10z"/>"#,
            Self::Equals => r#"<path d="M5 9h14M5 15h14"/>"#,
            Self::Search => {
                r#"<circle cx="10.500" cy="10.500" r="6.500" stroke-width="2.4"/><path d="M15.500 15.500l5 5" stroke-width="2.4"/>"#
            }
            Self::Tick => r#"<path d="M4 12.500l5.500 5.500L20 6.500" stroke-width="3.2"/>"#,
            Self::More => r#"<path d="M8 4l8 8-8 8" stroke-width="3.2"/>"#,
        }
    }
}

/// A text laid out for a row, which its middle is on.
pub struct Words {
    layout: IDWriteTextLayout,
    pub width: f32,
    pub height: f32,
}

/// Something on the picture. All measures are in pixels.
pub enum Mark<'a> {
    Words {
        words: &'a Words,
        at: (f32, f32),
        ink: D2D1_COLOR_F,
    },
    Sign {
        sign: Sign,
        at: (f32, f32),
        side: f32,
        ink: D2D1_COLOR_F,
    },
    Image {
        image: &'a IconImage,
        at: (f32, f32),
        side: f32,
    },
    Fill {
        at: (f32, f32),
        size: (f32, f32),
        ink: D2D1_COLOR_F,
    },
}

/// A colour of 0-255 a channel, and how opaque it is, 0-1.
pub const fn paint(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

impl Gfx {
    /// `text` in one line, `size` pixels large, for a row `height` tall.
    pub fn menu_words(&self, text: &str, size: f32, weight: i32, height: f32) -> Result<Words> {
        self.words(text, size, weight, None, height)
    }

    /// `text` in lines no longer than `most` pixels, from the top down.
    pub fn paragraph(&self, text: &str, size: f32, weight: i32, most: f32) -> Result<Words> {
        self.words(text, size, weight, Some(most), 0.0)
    }

    fn words(
        &self,
        text: &str,
        size: f32,
        weight: i32,
        most: Option<f32>,
        height: f32,
    ) -> Result<Words> {
        let units: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: The format and the text live through each call.
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                text_font(),
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            if most.is_none() {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            let layout =
                self.dwrite
                    .CreateTextLayout(&units, &format, most.unwrap_or(4096.0), height)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Ok(Words {
                layout,
                width: metrics.widthIncludingTrailingWhitespace.ceil(),
                height: metrics.height.ceil(),
            })
        }
    }

    /// Paints `marks`, the first one lowest, on one picture.
    pub fn menu_sheet(
        &self,
        width: f32,
        height: f32,
        marks: &[Mark],
    ) -> Result<CompositionSurfaceBrush> {
        self.draw(width as u32, height as u32, |dc| {
            for mark in marks {
                match mark {
                    Mark::Words { words, at, ink } => {
                        // SAFETY: The brush and the layout live through the call.
                        unsafe {
                            let brush = dc.CreateSolidColorBrush(ink, None)?;
                            dc.DrawTextLayout(
                                Vector2::new(at.0, at.1),
                                &words.layout,
                                &brush,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                            );
                        }
                    }
                    Mark::Sign {
                        sign,
                        at,
                        side,
                        ink,
                    } => draw_sign(dc, *sign, *at, *side, *ink)?,
                    Mark::Image { image, at, side } => draw_image_in(
                        dc,
                        image,
                        D2D_RECT_F {
                            left: at.0,
                            top: at.1,
                            right: at.0 + side,
                            bottom: at.1 + side,
                        },
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    )?,
                    Mark::Fill { at, size, ink } => {
                        let area = D2D_RECT_F {
                            left: at.0,
                            top: at.1,
                            right: at.0 + size.0,
                            bottom: at.1 + size.1,
                        };
                        // SAFETY: The brush lives through the call.
                        unsafe {
                            let brush = dc.CreateSolidColorBrush(ink, None)?;
                            dc.FillRectangle(&area, &brush);
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

fn draw_sign(
    dc: &ID2D1DeviceContext,
    sign: Sign,
    at: (f32, f32),
    side: f32,
    ink: D2D1_COLOR_F,
) -> Result<()> {
    let part = |channel: f32| (channel * 255.0).round() as u8;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#{:02x}{:02x}{:02x}" stroke-opacity="{}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
        part(ink.r),
        part(ink.g),
        part(ink.b),
        ink.a,
        sign.strokes()
    );
    // SAFETY: The stream and the document live through the drawing, and the
    // transform is put back as it was.
    unsafe {
        let stream = SHCreateMemStream(Some(svg.as_bytes())).context("symbol")?;
        let dc: ID2D1DeviceContext5 = dc.cast()?;
        let size = D2D_SIZE_F {
            width: side,
            height: side,
        };
        let document = dc.CreateSvgDocument(&stream, size)?;
        let mut before = Matrix3x2::default();
        dc.GetTransform(&mut before);
        dc.SetTransform(&(Matrix3x2::translation(at.0, at.1) * before));
        dc.DrawSvgDocument(&document);
        dc.SetTransform(&before);
    }
    Ok(())
}
