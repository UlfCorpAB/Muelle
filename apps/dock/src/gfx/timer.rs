//! The work timer's symbols, drawn here in the iOS style: an open ring with
//! a mark at twelve and one hand, and the signs of its small round buttons.
use super::*;
use windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerSymbol {
    /// The timer itself, on a square of 18 units.
    Timer,
    /// For a round button, on a square of 16 units.
    Less,
    More,
    Cancel,
    Pause,
    Start,
}

/// Where the ring ends, in degrees clockwise from its start at twelve.
const RING_END: f32 = 303.0;
const RING: f32 = 7.1;
/// The hand points into the ring's opening.
const HAND: (f32, f32) = (315.0, 4.3);

impl Gfx {
    /// A symbol in white, to be used as a mask, `side` pixels square.
    pub fn timer_symbol(&self, symbol: TimerSymbol, side: f32) -> Result<CompositionSurfaceBrush> {
        let side = side.round().max(1.0);
        self.draw(side as u32, side as u32, |dc| {
            paint(dc, (0.0, 0.0), side, symbol, &WHITE)
        })
    }
}

fn paint(
    dc: &ID2D1DeviceContext,
    (left, top): (f32, f32),
    side: f32,
    symbol: TimerSymbol,
    color: &D2D1_COLOR_F,
) -> Result<()> {
    let unit = side
        / if symbol == TimerSymbol::Timer {
            18.0
        } else {
            16.0
        };
    let at = |x: f32, y: f32| Vector2::new(left + x * unit, top + y * unit);
    // SAFETY: The geometries, style and brush live through the calls.
    unsafe {
        let ink = dc.CreateSolidColorBrush(color, None)?;
        let round = dc.GetFactory()?.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            },
            None,
        )?;
        let line = |from: (f32, f32), to: (f32, f32), width: f32| {
            dc.DrawLine(
                at(from.0, from.1),
                at(to.0, to.1),
                &ink,
                (width * unit).max(1.0),
                &round,
            );
        };
        match symbol {
            TimerSymbol::Timer => {
                ring(dc, at, unit, &ink, &round)?;
                line((9.0, 9.0 - RING), (9.0, 4.7), 1.35);
                line((9.0, 9.0), on_circle(HAND.1, HAND.0), 1.85);
            }
            TimerSymbol::Less => line((4.6, 8.0), (11.4, 8.0), 1.6),
            TimerSymbol::More => {
                line((4.6, 8.0), (11.4, 8.0), 1.6);
                line((8.0, 4.6), (8.0, 11.4), 1.6);
            }
            TimerSymbol::Cancel => {
                line((5.4, 5.4), (10.6, 10.6), 1.6);
                line((10.6, 5.4), (5.4, 10.6), 1.6);
            }
            TimerSymbol::Pause => {
                line((6.1, 5.4), (6.1, 10.6), 2.2);
                line((9.9, 5.4), (9.9, 10.6), 2.2);
            }
            TimerSymbol::Start => {
                let shape = dc.GetFactory()?.CreatePathGeometry()?;
                let sink = shape.Open()?;
                sink.BeginFigure(at(6.2, 5.2), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(at(6.2, 10.8));
                sink.AddLine(at(11.0, 8.0));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&shape, &ink, None);
                dc.DrawGeometry(&shape, &ink, 1.1 * unit, &round);
            }
        }
    }
    Ok(())
}

/// The point `degrees` clockwise from twelve around the timer's middle.
fn on_circle(radius: f32, degrees: f32) -> (f32, f32) {
    let (sine, cosine) = degrees.to_radians().sin_cos();
    (9.0 + radius * sine, 9.0 - radius * cosine)
}

fn ring(
    dc: &ID2D1DeviceContext,
    at: impl Fn(f32, f32) -> Vector2,
    unit: f32,
    ink: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    round: &ID2D1StrokeStyle,
) -> Result<()> {
    let (x, y) = on_circle(RING, RING_END);
    // SAFETY: The sink is closed before the geometry is used.
    unsafe {
        let shape = dc.GetFactory()?.CreatePathGeometry()?;
        let sink = shape.Open()?;
        sink.BeginFigure(at(9.0, 9.0 - RING), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: at(x, y),
            size: D2D_SIZE_F {
                width: RING * unit,
                height: RING * unit,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_LARGE,
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        dc.DrawGeometry(&shape, ink, (1.35 * unit).max(1.0), round);
    }
    Ok(())
}
