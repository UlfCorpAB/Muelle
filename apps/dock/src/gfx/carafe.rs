//! Caffeine's symbol in the menu bar: a coffee pot seen from the side. On, it
//! is half full of coffee; off, it is empty and faded. Measures are in the
//! symbol's own 18 units.
use super::*;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, ID2D1Factory, ID2D1PathGeometry,
};

const SIDE: f32 = 18.0;
const LINE: f32 = 1.25;
/// Where the coffee comes to.
const LEVEL: f32 = 9.3;
const COFFEE: D2D1_COLOR_F = rgb(0.96, 0.53, 0.13, 1.0);
/// Its surface, lit from above.
const SURFACE: D2D1_COLOR_F = rgb(1.0, 0.72, 0.36, 1.0);

impl Gfx {
    pub fn carafe_brush(&self, on: bool, scale: f32, ink: Ink) -> Result<LabelBrush> {
        let side = (SIDE * scale).round();
        let brush = self.draw(side as u32, side as u32, |dc| {
            paint(dc, (0.0, 0.0), side / SIDE, on, ink)
        })?;
        Ok(LabelBrush {
            brush,
            width: side,
            height: side,
        })
    }
}

fn paint(
    dc: &ID2D1DeviceContext,
    (left, top): (f32, f32),
    unit: f32,
    on: bool,
    ink: Ink,
) -> Result<()> {
    let at = |x: f32, y: f32| Vector2::new(left + x * unit, top + y * unit);
    let area = |from: (f32, f32), to: (f32, f32)| {
        let (from, to) = (at(from.0, from.1), at(to.0, to.1));
        D2D_RECT_F {
            left: from.X,
            top: from.Y,
            right: to.X,
            bottom: to.Y,
        }
    };
    // SAFETY: The geometries, style and brushes live through the calls.
    unsafe {
        let factory = dc.GetFactory()?;
        let round = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            },
            None,
        )?;
        let glass = dc.CreateSolidColorBrush(&if on { ink.color() } else { ink.faded() }, None)?;
        let line = (LINE * unit).max(1.0);
        // Shoulders that widen from the neck to a belly, and a flat bottom.
        let pot = curves(
            &factory,
            at,
            (4.6, 4.4),
            &[
                [(3.6, 6.3), (1.7, 8.0), (1.7, 11.1)],
                [(1.7, 13.0), (2.2, 14.6), (2.9, 15.7)],
                [(3.2, 16.2), (3.6, 16.4), (4.2, 16.4)],
                [(6.2, 16.4), (8.4, 16.4), (10.4, 16.4)],
                [(11.0, 16.4), (11.4, 16.2), (11.7, 15.7)],
                [(12.4, 14.6), (12.9, 13.0), (12.9, 11.1)],
                [(12.9, 8.0), (11.0, 6.3), (10.0, 4.4)],
            ],
            true,
        )?;
        if on {
            let coffee = dc.CreateSolidColorBrush(&COFFEE, None)?;
            let surface = dc.CreateSolidColorBrush(&SURFACE, None)?;
            for (from, to, brush) in [(LEVEL, SIDE, &coffee), (LEVEL, LEVEL + 1.2, &surface)] {
                dc.PushAxisAlignedClip(
                    &area((0.0, from), (SIDE, to)),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
                dc.FillGeometry(&pot, brush, None);
                dc.PopAxisAlignedClip();
            }
        }
        dc.DrawGeometry(&pot, &glass, line, &round);
        // The lid, flat, reaching over the spout.
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: area((2.6, 1.5), (11.4, 3.7)),
                radiusX: 0.8 * unit,
                radiusY: 0.8 * unit,
            },
            &glass,
        );
        let handle = curves(
            &factory,
            at,
            (12.3, 2.6),
            &[
                [(13.2, 2.6), (14.0, 2.6), (14.6, 2.6)],
                [(16.0, 2.6), (16.7, 3.6), (16.7, 5.0)],
                [(16.7, 7.2), (16.3, 9.4), (15.5, 11.4)],
            ],
            false,
        )?;
        dc.DrawGeometry(&handle, &glass, line * 1.35, &round);
    }
    Ok(())
}

fn curves(
    factory: &ID2D1Factory,
    at: impl Fn(f32, f32) -> Vector2,
    start: (f32, f32),
    segments: &[[(f32, f32); 3]],
    closed: bool,
) -> Result<ID2D1PathGeometry> {
    // SAFETY: The sink is closed before the geometry is used.
    unsafe {
        let shape = factory.CreatePathGeometry()?;
        let sink = shape.Open()?;
        let (begin, end) = if closed {
            (D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED)
        } else {
            (D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN)
        };
        sink.BeginFigure(at(start.0, start.1), begin);
        for [a, b, c] in segments {
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: at(a.0, a.1),
                point2: at(b.0, b.1),
                point3: at(c.0, c.1),
            });
        }
        sink.EndFigure(end);
        sink.Close()?;
        Ok(shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
        D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_MAP_OPTIONS_READ,
    };

    const COLUMNS: u32 = 4;

    /// The four symbols side by side, `cell` pixels each, on their own bar:
    /// on and off over dark, then over light. BGRA.
    fn draw(cell: u32) -> Result<Vec<u8>> {
        let (_queue, gfx) = lock_clock::private_gfx()?;
        let size = D2D_SIZE_U {
            width: cell * COLUMNS,
            height: cell,
        };
        let bitmap = |options| D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: options,
            ..Default::default()
        };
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
            for (index, (on, ink, back)) in [
                (true, Ink::Light, rgb(0.13, 0.14, 0.18, 1.0)),
                (false, Ink::Light, rgb(0.13, 0.14, 0.18, 1.0)),
                (true, Ink::Dark, rgb(0.9, 0.92, 0.95, 1.0)),
                (false, Ink::Dark, rgb(0.9, 0.92, 0.95, 1.0)),
            ]
            .into_iter()
            .enumerate()
            {
                let left = (index as u32 * cell) as f32;
                let back = dc.CreateSolidColorBrush(&back, None)?;
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left,
                        top: 0.0,
                        right: left + cell as f32,
                        bottom: cell as f32,
                    },
                    &back,
                );
                paint(&dc, (left, 0.0), cell as f32 / SIDE, on, ink)?;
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
            let row_bytes = (size.width * 4) as usize;
            let pixels = std::slice::from_raw_parts(map.bits, (map.pitch * size.height) as usize)
                .chunks(map.pitch as usize)
                .flat_map(|row| row[..row_bytes].iter().copied())
                .collect();
            read.Unmap()?;
            Ok(pixels)
        }
    }

    #[test]
    fn coffee_should_show_only_while_it_is_on() -> Result<()> {
        for cell in [18, 27, 36] {
            let pixels = draw(cell)?;
            let orange = |column: u32| {
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(index, [blue, _, red, _])| {
                        *index as u32 % (cell * COLUMNS) / cell == column
                            && *red > 200
                            && *blue < 110
                    })
                    .count() as f32
                    / (cell * cell) as f32
            };
            for (on, off) in [(0, 1), (2, 3)] {
                assert!(orange(on) > 0.12, "{cell}: {}", orange(on));
                assert_eq!(orange(off), 0.0, "{cell}");
            }
        }
        Ok(())
    }

    /// Writes them (BGRA) to `MUELLE_CARAFE_PREVIEW`, `MUELLE_CARAFE_CELL`
    /// pixels each.
    #[test]
    #[ignore = "writes a preview of the Caffeine symbol"]
    fn preview_carafe() -> Result<()> {
        if let Some(out) = std::env::var_os("MUELLE_CARAFE_PREVIEW") {
            let cell = std::env::var("MUELLE_CARAFE_CELL").map_or(Ok(180), |cell| cell.parse())?;
            std::fs::write(out, draw(cell)?)?;
        }
        Ok(())
    }
}
