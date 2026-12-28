//! The parts of the panel that change without being drawn again: tiles that
//! grow, the timer's ring, sliders, and signs that turn over.
use super::view::{Palette, fade, span, start};
use anyhow::Result;
use windows::{
    UI::Composition::{
        CompositionAnimation, CompositionEllipseGeometry, CompositionRoundedRectangleGeometry,
        CompositionStrokeCap, Compositor, ContainerVisual, ShapeVisual, SpriteVisual, Visual,
    },
    core::{HSTRING, Interface, h},
};
use windows_numerics::{Vector2, Vector3};

/// How long the panel takes to unfold.
pub const UNFOLD_MS: u64 = 460;
const DAMPING: f32 = 0.86;
const OMEGA: f32 = 16.0;

/// Outlines that grow together, each so many pixels less tall than the whole.
pub type Outlines = Vec<(CompositionRoundedRectangleGeometry, f32)>;

/// What of a part can change while it is shown.
pub enum Live {
    Nothing,
    /// Its symbol, which shrinks under a press, and the bar that lights up.
    Tab {
        sign: SpriteVisual,
        bar: Visual,
    },
    /// The dot lit and dark, one over the other.
    Dot {
        lit: Visual,
        dark: Visual,
    },
    Tile(Outlines),
    Ring {
        arc: ShapeVisual,
        outline: CompositionEllipseGeometry,
    },
    /// The filled part of a slider this wide, in pixels.
    Slider {
        fill: SpriteVisual,
        width: f32,
    },
    /// The sign on a button.
    Sign(SpriteVisual),
}

/// From wherever it is, for everything that unfolds to move as one.
pub fn unfolding(c: &Compositor, to: f32) -> Result<CompositionAnimation> {
    glide(c, UNFOLD_MS, to, |t| super::view::spring(t, DAMPING, OMEGA))
}

/// From wherever it is to `to`; `gone` says how much of the way after so
/// many seconds.
pub fn glide(
    c: &Compositor,
    ms: u64,
    to: f32,
    gone: impl Fn(f32) -> f32,
) -> Result<CompositionAnimation> {
    const STEPS: u32 = 24;
    let linear = c.CreateLinearEasingFunction()?;
    let motion = c.CreateScalarKeyFrameAnimation()?;
    motion.SetDuration(span(ms))?;
    motion.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
    for step in 1..STEPS {
        let at = step as f32 / STEPS as f32;
        let gone = gone(at * ms as f32 / 1000.0);
        let between = format!(
            "this.StartingValue * ({:.5}) + ({:.4})",
            1.0 - gone,
            to * gone
        );
        motion.InsertExpressionKeyFrameWithEasingFunction(at, &HSTRING::from(between), &linear)?;
    }
    motion.InsertKeyFrameWithEasingFunction(1.0, to, &linear)?;
    Ok(motion.cast()?)
}

/// Quickly at first.
pub fn ease_out(ms: u64) -> impl Fn(f32) -> f32 {
    move |t| 1.0 - (1.0 - t * 1000.0 / ms as f32).max(0.0).powi(3)
}

/// Makes outlines so many pixels tall, at once or unfolding.
pub fn grow(c: &Compositor, outlines: &Outlines, tall: f32, slowly: bool) -> Result<()> {
    for (outline, less) in outlines {
        let tall = (tall - less).max(0.0);
        if slowly {
            start(outline, h!("Size.Y"), &unfolding(c, tall)?)?;
        } else {
            outline.StopAnimation(h!("Size.Y"))?;
            outline.SetSize(Vector2::new(outline.Size()?.X, tall))?;
        }
    }
    Ok(())
}

/// The timer's ring, `side` pixels square with a line `line` wide.
pub fn ring(
    c: &Compositor,
    palette: &Palette,
    side: f32,
    line: f32,
) -> Result<(ShapeVisual, ShapeVisual, CompositionEllipseGeometry)> {
    let circle = |ink| -> Result<(ShapeVisual, CompositionEllipseGeometry)> {
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(Vector2::new(side, side))?;
        let outline = c.CreateEllipseGeometry()?;
        let middle = Vector2::new(side / 2.0, side / 2.0);
        outline.SetCenter(middle)?;
        let radius = (side - line) / 2.0;
        outline.SetRadius(Vector2::new(radius, radius))?;
        let shape = c.CreateSpriteShapeWithGeometry(&outline)?;
        shape.SetStrokeBrush(&c.CreateColorBrushWithColor(ink)?)?;
        shape.SetStrokeThickness(line)?;
        shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
        shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
        visual.Shapes()?.Append(&shape)?;
        visual.SetCenterPoint(Vector3::new(middle.X, middle.Y, 0.0))?;
        Ok((visual, outline))
    };
    let (track, _) = circle(palette.track)?;
    let (arc, outline) = circle(super::view::ORANGE)?;
    Ok((track, arc, outline))
}

/// Shows how much of the time is left.
pub fn turn_ring(
    c: &Compositor,
    (arc, outline): (&ShapeVisual, &CompositionEllipseGeometry),
    part: Option<f32>,
    faint: bool,
    slowly: bool,
) -> Result<()> {
    let end = part.unwrap_or(0.0);
    let seen = match part {
        // With nothing left there would still be its round ends.
        Some(part) if part > 0.002 => {
            if faint {
                0.45
            } else {
                1.0
            }
        }
        _ => 0.0,
    };
    if slowly {
        start(outline, h!("TrimEnd"), &glide(c, 500, end, ease_out(500))?)?;
        start(arc, h!("Opacity"), &glide(c, 260, seen, ease_out(260))?)
    } else {
        outline.StopAnimation(h!("TrimEnd"))?;
        outline.SetTrimEnd(end)?;
        arc.StopAnimation(h!("Opacity"))?;
        arc.SetOpacity(seen)?;
        Ok(())
    }
}

/// Fills a slider up to `percent`.
pub fn fill_slider(
    c: &Compositor,
    fill: &SpriteVisual,
    width: f32,
    percent: u8,
    slowly: bool,
) -> Result<()> {
    let to = width * f32::from(percent.min(100)) / 100.0;
    if slowly {
        return start(fill, h!("Size.X"), &glide(c, 180, to, ease_out(180))?);
    }
    fill.StopAnimation(h!("Size.X"))?;
    fill.SetSize(Vector2::new(to, fill.Size()?.Y))?;
    Ok(())
}

/// To an opacity, from whatever it has.
pub fn turn(c: &Compositor, visual: &Visual, to: f32, ms: u64) -> Result<()> {
    start(visual, h!("Opacity"), &glide(c, ms, to, ease_out(ms))?)
}

/// How strong the bar under a tab is.
pub fn bar(chosen: bool) -> f32 {
    if chosen { 1.0 } else { 0.19 }
}

/// Lights the dot, or puts it out.
pub fn light(c: &Compositor, (lit, dark): (&Visual, &Visual), on: bool) -> Result<()> {
    let seen = |on: bool| if on { 1.0 } else { 0.0 };
    turn(c, lit, seen(on), 260)?;
    turn(c, dark, seen(!on), 260)
}

/// Something was added: the dot swells for a moment.
pub fn swell(c: &Compositor, dot: &ContainerVisual) -> Result<()> {
    const MS: u64 = 700;
    let swell = c.CreateVector3KeyFrameAnimation()?;
    swell.SetDuration(span(MS))?;
    let ease = c.CreateCubicBezierEasingFunction(Vector2::new(0.3, 0.0), Vector2::new(0.3, 1.0))?;
    for (at, size) in [(0.25, 1.18), (1.0, 1.0)] {
        swell.InsertKeyFrameWithEasingFunction(at, Vector3::new(size, size, 1.0), &ease)?;
    }
    start(dot, h!("Scale"), &swell.cast()?)
}

pub fn quieten(c: &Compositor, visual: &ContainerVisual, quiet: bool) -> Result<()> {
    let to = if quiet { 0.4 } else { 1.0 };
    start(visual, h!("Opacity"), &glide(c, 220, to, ease_out(220))?)
}

pub fn turn_over(c: &Compositor, sign: &SpriteVisual, over: bool, slowly: bool) -> Result<()> {
    let to = if over { 180.0 } else { 0.0 };
    if slowly {
        let turn = glide(c, 420, to, |t| super::view::spring(t, 0.72, 17.0))?;
        return start(sign, h!("RotationAngleInDegrees"), &turn);
    }
    sign.SetRotationAngleInDegrees(to)?;
    Ok(())
}

/// Out of sight; it is taken away later.
pub fn vanish(c: &Compositor, visual: &ContainerVisual) -> Result<()> {
    fade(c, visual, 1.0, 0.0, 130)
}
