//! A line of text being written: the text, what is selected of it, and the
//! caret. The control center's field and the start menu's are drawn by it.
use super::{
    field::{Field, stops},
    view::{span, start},
};
use crate::gfx::Gfx;
use anyhow::Result;
use windows::{
    UI::{
        Color,
        Composition::{AnimationIterationBehavior, Compositor, ContainerVisual, SpriteVisual},
    },
    Win32::UI::WindowsAndMessaging::GetCaretBlinkTime,
    core::{Interface, h},
};
use windows_numerics::{Vector2, Vector3};

#[derive(Clone, Copy)]
pub struct Inks {
    pub text: Color,
    pub hint: Color,
    pub selection: Color,
}

pub struct TextLine {
    c: Compositor,
    inks: Inks,
    text: SpriteVisual,
    selection: SpriteVisual,
    caret: SpriteVisual,
    /// The opening it shows through, in pixels.
    size: (f32, f32),
    /// Of the letters, in logical pixels.
    letters: f32,
    scale: f32,
    shown: Option<(Field, String)>,
    /// Where the caret goes at each of the text's stops, in pixels.
    places: Vec<(usize, f32)>,
    /// How far the text is pushed to the left, in pixels.
    shift: f32,
}

impl TextLine {
    /// Puts an empty one on `on`, `x` pixels in and `size` pixels large.
    pub fn new(
        c: &Compositor,
        on: &ContainerVisual,
        (x, size): (f32, (f32, f32)),
        (letters, scale): (f32, f32),
        inks: Inks,
    ) -> Result<Self> {
        let inside = c.CreateContainerVisual()?;
        // A pixel more on each side, for the caret at either end.
        inside.SetOffset(Vector3::new(x - 1.0, 0.0, 0.0))?;
        inside.SetSize(Vector2::new(size.0 + 3.0, size.1))?;
        inside.SetClip(&c.CreateInsetClip()?)?;
        on.Children()?.InsertAtTop(&inside)?;
        let layers = inside.Children()?;
        let sprite = |ink: Color| -> Result<SpriteVisual> {
            let sprite = c.CreateSpriteVisual()?;
            sprite.SetBrush(&c.CreateColorBrushWithColor(ink)?)?;
            layers.InsertAtTop(&sprite)?;
            Ok(sprite)
        };
        Ok(Self {
            selection: sprite(inks.selection)?,
            text: sprite(inks.text)?,
            caret: sprite(inks.text)?,
            c: c.clone(),
            inks,
            size,
            letters,
            scale,
            shown: None,
            places: Vec::new(),
            shift: 0.0,
        })
    }

    /// Shows what is in `field`, or `hint` while that is nothing.
    pub fn write(&mut self, gfx: &Gfx, field: &Field, hint: &str) -> Result<()> {
        if self
            .shown
            .as_ref()
            .is_some_and(|old| old.0 == *field && old.1 == hint)
        {
            return Ok(());
        }
        let (scale, (opening, height)) = (self.scale, self.size);
        let at = stops(field.text());
        let places = gfx.caret_places(field.text(), self.letters, scale, &at)?;
        self.places = at.into_iter().zip(places).collect();
        let place = |at: usize| {
            let found = self.places.iter().find(|(stop, _)| *stop == at);
            found.map_or(0.0, |(_, x)| *x)
        };
        let (caret, end) = (place(field.caret()), place(field.text().len()));
        let chosen = field.selection();
        let (from, to) = (place(chosen.start), place(chosen.end));
        // Moved as little as needed for the caret to be in view.
        let most = (end - opening).max(0.0);
        self.shift = self
            .shift
            .clamp((caret - opening).max(0.0), caret)
            .min(most)
            .round();
        let shift = self.shift;

        let (text, ink) = if field.is_empty() {
            (hint, self.inks.hint)
        } else {
            (field.text(), self.inks.text)
        };
        let mask = gfx.line_through(text, self.letters, scale, (opening, height), shift)?;
        let brush = self.c.CreateMaskBrush()?;
        brush.SetSource(&self.c.CreateColorBrushWithColor(ink)?)?;
        brush.SetMask(&mask)?;
        self.text.SetBrush(&brush)?;
        self.text.SetSize(Vector2::new(opening, height))?;
        self.text.SetOffset(Vector3::new(1.0, 0.0, 0.0))?;

        let tall = ((self.letters + 4.0) * scale).round();
        let wide = scale.round().max(1.0);
        let top = ((height - tall) / 2.0).round();
        let from = (from - shift).max(0.0);
        self.selection
            .SetOffset(Vector3::new(1.0 + from.round(), top, 0.0))?;
        let width = ((to - shift).min(opening) - from).max(0.0);
        self.selection.SetSize(Vector2::new(width.round(), tall))?;
        self.caret.SetSize(Vector2::new(wide, tall))?;
        self.caret
            .SetOffset(Vector3::new((1.0 + caret - shift).round(), top, 0.0))?;
        self.caret.SetIsVisible(chosen.is_empty())?;
        self.blink()?;
        self.shown = Some((field.clone(), hint.to_owned()));
        Ok(())
    }

    /// Lit for a moment first: it has just been moved.
    fn blink(&self) -> Result<()> {
        // SAFETY: Reads one of the user's settings.
        let each = unsafe { GetCaretBlinkTime() };
        self.caret.StopAnimation(h!("Opacity"))?;
        self.caret.SetOpacity(1.0)?;
        if each == 0 || each > 10_000 {
            return Ok(()); // They chose one that does not blink.
        }
        let c = &self.c;
        let blink = c.CreateScalarKeyFrameAnimation()?;
        blink.SetDuration(span(u64::from(each) * 2))?;
        let step = c.CreateStepEasingFunctionWithStepCount(1)?;
        blink.InsertKeyFrame(0.0, 1.0)?;
        blink.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        blink.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        blink.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        start(&self.caret, h!("Opacity"), &blink.cast()?)
    }

    /// The place in the text nearest to `x`, in pixels from where the text
    /// begins.
    pub fn at(&self, x: f32) -> Option<usize> {
        if self.shown.as_ref()?.0.is_empty() {
            return Some(0);
        }
        let x = x + self.shift;
        let near = |place: &&(usize, f32)| ((place.1 - x).abs() * 16.0) as i64;
        self.places.iter().min_by_key(near).map(|(at, _)| *at)
    }
}
