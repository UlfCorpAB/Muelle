//! What the start menu is drawn with: names cut to their place, the plates
//! behind its tiles, and the letter of an app without an icon.
use super::*;
use windows::Win32::Graphics::DirectWrite::{DWRITE_FONT_WEIGHT, DWRITE_TEXT_ALIGNMENT_LEADING};

/// A name on one line. All in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Caption<'a> {
    pub text: &'a str,
    pub size: f32,
    pub weight: i32,
    /// What does not fit in it ends in "…".
    pub room: (f32, f32),
    pub centred: bool,
}

/// A rounded area, and the thin line around it.
#[derive(Clone, Copy, Debug)]
pub struct Plate {
    pub size: (f32, f32),
    pub radius: f32,
    pub fill: D2D1_COLOR_F,
    pub edge: D2D1_COLOR_F,
    pub line: f32,
}

impl Gfx {
    pub fn caption(
        &self,
        caption: Caption<'_>,
        ink: D2D1_COLOR_F,
    ) -> Result<CompositionSurfaceBrush> {
        let (width, height) = caption.room;
        let layout = self.caption_layout(caption)?;
        self.draw(width.max(1.0) as u32, height.max(1.0) as u32, |dc| {
            // SAFETY: The brush and the layout live through the drawing.
            unsafe {
                let ink = dc.CreateSolidColorBrush(&ink, None)?;
                let at = Vector2::new(0.0, 0.0);
                dc.DrawTextLayout(at, &layout, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            Ok(())
        })
    }

    /// How wide the text itself is, no wider than its room.
    pub fn caption_width(&self, caption: Caption<'_>) -> Result<f32> {
        let layout = self.caption_layout(caption)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: The metrics live through the call.
        unsafe { layout.GetMetrics(&raw mut metrics)? };
        Ok(metrics.width.ceil().min(caption.room.0))
    }

    fn caption_layout(&self, caption: Caption<'_>) -> Result<IDWriteTextLayout> {
        let units: Vec<u16> = caption.text.encode_utf16().collect();
        // SAFETY: The text, the format and the sign live through each call.
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                text_font(),
                None,
                DWRITE_FONT_WEIGHT(caption.weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                caption.size,
                w!(""),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetTextAlignment(if caption.centred {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            })?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            let sign = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(&raw const trimming, &sign)?;
            let (width, height) = caption.room;
            Ok(self
                .dwrite
                .CreateTextLayout(&units, &format, width, height)?)
        }
    }

    pub fn plate(&self, plate: Plate) -> Result<CompositionSurfaceBrush> {
        let (width, height) = plate.size;
        self.draw(width as u32, height as u32, |dc| fill_plate(dc, plate))
    }

    /// A page with its corner folded, `fold` pixels large. The inks: its own,
    /// the corner's, and that of the line around it, one pixel thin.
    pub fn paper(
        &self,
        size: (f32, f32),
        fold: f32,
        inks: [D2D1_COLOR_F; 3],
    ) -> Result<CompositionSurfaceBrush> {
        let ((width, height), radius) = (size, fold * 0.45);
        self.draw(width as u32, height as u32, |dc| {
            // SAFETY: Each figure is ended and closed before it is drawn, and
            // the brushes live through the calls.
            unsafe {
                let factory = dc.GetFactory()?;
                let at = Vector2::new;
                let around = |point| D2D1_ARC_SEGMENT {
                    point,
                    size: D2D_SIZE_F {
                        width: radius,
                        height: radius,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                };
                let page = factory.CreatePathGeometry()?;
                let sink = page.Open()?;
                sink.BeginFigure(at(radius, 0.0), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(at(width - fold, 0.0));
                sink.AddLine(at(width, fold));
                sink.AddLine(at(width, height - radius));
                sink.AddArc(&around(at(width - radius, height)));
                sink.AddLine(at(radius, height));
                sink.AddArc(&around(at(0.0, height - radius)));
                sink.AddLine(at(0.0, radius));
                sink.AddArc(&around(at(radius, 0.0)));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                let corner = factory.CreatePathGeometry()?;
                let sink = corner.Open()?;
                sink.BeginFigure(at(width - fold, 0.0), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(at(width, fold));
                sink.AddLine(at(width - fold + radius, fold));
                sink.AddArc(&around(at(width - fold, fold - radius)));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                let [own, folded, line] = inks;
                for (shape, ink) in [(&page, own), (&corner, folded)] {
                    let ink = dc.CreateSolidColorBrush(&ink, None)?;
                    dc.FillGeometry(shape, &ink, None);
                }
                // Half of it lies outside the picture.
                let line = dc.CreateSolidColorBrush(&line, None)?;
                dc.DrawGeometry(&page, &line, 2.0, None);
            }
            Ok(())
        })
    }

    /// In place of an icon that cannot be read: the name's first letter.
    pub fn letter_icon(
        &self,
        name: &str,
        side: f32,
        fill: D2D1_COLOR_F,
        ink: D2D1_COLOR_F,
    ) -> Result<CompositionSurfaceBrush> {
        let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
        let letter = self.centered_text(&letter, side * 0.46, side)?;
        let plate = Plate {
            size: (side, side),
            radius: side * 0.225,
            fill,
            edge: paint_nothing(),
            line: 0.0,
        };
        self.draw(side as u32, side as u32, |dc| {
            fill_plate(dc, plate)?;
            // SAFETY: The brush and the layout live through the drawing.
            unsafe {
                let ink = dc.CreateSolidColorBrush(&ink, None)?;
                let at = Vector2::new(0.0, 0.0);
                dc.DrawTextLayout(at, &letter, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            Ok(())
        })
    }
}

const fn paint_nothing() -> D2D1_COLOR_F {
    menu::paint(0, 0, 0, 0.0)
}

fn fill_plate(dc: &ID2D1DeviceContext, plate: Plate) -> Result<()> {
    let shape = |inset: f32| D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: inset,
            top: inset,
            right: plate.size.0 - inset,
            bottom: plate.size.1 - inset,
        },
        radiusX: plate.radius - inset,
        radiusY: plate.radius - inset,
    };
    // SAFETY: The brushes live through the calls.
    unsafe {
        let fill = dc.CreateSolidColorBrush(&plate.fill, None)?;
        dc.FillRoundedRectangle(&shape(0.0), &fill);
        if plate.line > 0.0 {
            let edge = dc.CreateSolidColorBrush(&plate.edge, None)?;
            dc.DrawRoundedRectangle(&shape(plate.line / 2.0), &edge, plate.line, None);
        }
    }
    Ok(())
}
