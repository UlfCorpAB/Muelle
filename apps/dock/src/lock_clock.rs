//! The lock-screen clock: the date and the time in large numerals that stay
//! in their place on the desktop, in one of several styles. This is its
//! window and what moves in it; the artwork is in `crate::gfx::lock_clock`,
//! and its life in the dock in `crate::app::lock_clock`.
//!
//! The window lets every click through to the desktop. It is as wide as the
//! widest time, so that it never moves while the time changes: Windows moves
//! a window a frame before what changed inside of it shows.
use std::time::Duration;

use anyhow::Result;
use chrono::Timelike;
use muelle_config::LockClockStyle;
use windows::{
    UI::Composition::{
        CompositionClip, CompositionSurfaceBrush, ContainerVisual, Desktop::DesktopWindowTarget,
        InsetClip, SpriteVisual,
    },
    Win32::{
        Foundation::{HWND, RECT},
        System::WinRT::Composition::ICompositorDesktopInterop,
        UI::WindowsAndMessaging::{WS_EX_LAYERED, WS_EX_TRANSPARENT},
    },
    core::{Interface, h},
};
use windows_numerics::{Vector2, Vector3};

use crate::{
    clock::{create_window, destroy, fade, move_window, settling},
    gfx::{
        Gfx,
        lock_clock::{
            Design,
            faces::{Align, Block, Part, Piece},
            lock_room, measures,
        },
    },
};

pub mod placement;
use placement::Spot;

/// How long each half of a card takes to turn over.
const FLIP: Duration = Duration::from_millis(230);
/// A brick falling into place.
const DROP: Duration = Duration::from_millis(520);
/// A plain sign comes up from a little below its place, and the one before it
/// goes on up: of their height.
const ROLL: f32 = 0.085;
/// The line in the time that shows how much of the hour has passed.
const PASS: Duration = Duration::from_millis(700);

/// What the clock says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub time: String,
    pub date: String,
    /// Since midnight, for the styles that show how far the day is.
    pub minute: u16,
}

impl Reading {
    /// With the date as a style writes it. It can have two lines.
    pub fn now(style: LockClockStyle) -> Self {
        use muelle_shell::system::{DateForm, date_text};
        let now = chrono::Local::now().time();
        let date = match style {
            LockClockStyle::Hour => [DateForm::Weekday, DateForm::Day].map(date_text).join("\n"),
            LockClockStyle::Stack => date_text(DateForm::ShortWeekday),
            style if style.is_plain() => date_text(DateForm::Long),
            _ => date_text(DateForm::Short),
        };
        Self {
            time: muelle_shell::system::time_digits(),
            date,
            minute: (now.num_seconds_from_midnight() / 60) as u16,
        }
    }
}

/// A part of the time, in its place.
struct Sign {
    piece: Piece,
    /// Of its drawing, in the window.
    at: Vector3,
    shadow: ContainerVisual,
    body: ContainerVisual,
    /// The top of the body, and what is on it.
    face: SpriteVisual,
    art: CompositionSurfaceBrush,
}

/// A card that is turning over: its face, which shows the upper half
/// meanwhile, and the other halves on top of it and below.
struct Turning {
    body: ContainerVisual,
    face: SpriteVisual,
    halves: [SpriteVisual; 3],
}

/// A line of the date, and where in its drawing it starts.
struct Line {
    sprite: SpriteVisual,
    /// Of its drawing, in the window, once it has a place.
    at: Option<Vector3>,
    start: f32,
    wide: f32,
    baseline: f32,
}

/// The ring around the time.
struct Ring {
    passed: SpriteVisual,
    now: SpriteVisual,
}

pub struct LockClock {
    window: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    /// Behind the time, for the style that has one.
    skies: ContainerVisual,
    /// Under every sign: none throws its shadow on the next one.
    shadows: ContainerVisual,
    bodies: ContainerVisual,
    /// Over the signs, and cut off where the hour has not got to yet.
    passed: ContainerVisual,
    until: InsetClip,
    dates: ContainerVisual,
    signs: Vec<Sign>,
    date: Option<ContainerVisual>,
    lines: Vec<Line>,
    ring: Option<Ring>,
    block: Block,
    /// Faded out, or about to be.
    leaving: Vec<(ContainerVisual, ContainerVisual)>,
    turning: Vec<Turning>,
    spot: Spot,
    glass: bool,
    reading: Reading,
}

impl LockClock {
    /// A clock without a time, hidden until `desktop_layer::Keeper` shows its
    /// window.
    pub fn new(gfx: &Gfx, spot: Spot, glass: bool) -> Result<Self> {
        let window = create_window(WS_EX_LAYERED | WS_EX_TRANSPARENT, spot.window)?;
        muelle_shell::system::enable_backdrop(window.0 as isize);
        let make = || -> Result<_> {
            let c = &gfx.compositor;
            // SAFETY: Our own live window, on its owning thread.
            let target = unsafe {
                c.cast::<ICompositorDesktopInterop>()?
                    .CreateDesktopWindowTarget(window, true)?
            };
            let root = c.CreateContainerVisual()?;
            let layer = || -> Result<ContainerVisual> {
                let layer = c.CreateContainerVisual()?;
                root.Children()?.InsertAtTop(&layer)?;
                Ok(layer)
            };
            let layers = (layer()?, layer()?, layer()?, layer()?, layer()?);
            let until = c.CreateInsetClip()?;
            layers.3.SetClip(&until)?;
            target.SetRoot(&root)?;
            Ok((target, root, layers, until))
        };
        match make() {
            Ok((target, root, (skies, shadows, bodies, passed, dates), until)) => Ok(Self {
                window,
                _target: target,
                root,
                skies,
                shadows,
                bodies,
                passed,
                until,
                dates,
                signs: Vec::new(),
                date: None,
                lines: Vec::new(),
                ring: None,
                block: Block::default(),
                leaving: Vec::new(),
                turning: Vec::new(),
                spot,
                glass,
                reading: Reading::default(),
            }),
            Err(error) => {
                destroy(window);
                Err(error)
            }
        }
    }

    pub fn window(&self) -> isize {
        self.window.0 as isize
    }

    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    pub fn spot(&self) -> Spot {
        self.spot
    }

    /// Draws all of it `by` pixels higher. The window stays where it is, and has
    /// the room for it.
    pub fn lift(&self, by: f32) -> Result<()> {
        self.root.SetOffset(Vector3::new(0.0, -by, 0.0))?;
        Ok(())
    }

    /// Where all of it is on screen, when it is not lifted.
    pub fn card(&self) -> RECT {
        let height = self.spot.height as f32;
        let measures = measures(self.spot.design.style);
        let left = self.spot.window.left + self.left() as i32;
        let numerals = self.spot.window.top + self.spot.top;
        RECT {
            left,
            top: numerals - (height * measures.over) as i32,
            right: left + (self.block.width * height) as i32,
            bottom: numerals + (height * (1.0 + measures.under)) as i32,
        }
    }

    fn room(&self) -> f32 {
        lock_room(self.spot.design.style, self.spot.height as f32)
    }

    /// Where the clock starts in the window.
    fn left(&self) -> f32 {
        let room = self.room();
        let width = self.block.width * self.spot.height as f32;
        let whole = (self.spot.window.right - self.spot.window.left) as f32;
        match self.spot.align {
            Align::Left => room,
            Align::Middle => ((whole - width) / 2.0).round(),
            Align::Right => (whole - room - width).round(),
        }
    }

    /// Moves it, and draws it again if it is another size, or of another style
    /// or material, with a `reading` for that style. As in `tell`, says whether
    /// something is still fading out.
    pub fn arrange(
        &mut self,
        gfx: &Gfx,
        spot: Spot,
        glass: bool,
        reading: Reading,
        animate: bool,
    ) -> Result<bool> {
        if spot == self.spot && glass == self.glass {
            return Ok(false);
        }
        // A style that was just chosen shows how it comes in.
        let animate = animate && spot.design.style != self.spot.design.style;
        let redraw = glass != self.glass
            || (spot.height, spot.top, spot.align, spot.design)
                != (
                    self.spot.height,
                    self.spot.top,
                    self.spot.align,
                    self.spot.design,
                );
        if spot.window != self.spot.window {
            move_window(self.window, spot.window);
        }
        (self.spot, self.glass) = (spot, glass);
        if redraw {
            self.reading = Reading::default();
            for layer in [
                &self.skies,
                &self.shadows,
                &self.bodies,
                &self.passed,
                &self.dates,
            ] {
                layer.Children()?.RemoveAll()?;
            }
            self.signs.clear();
            self.leaving.clear();
            self.turning.clear();
            self.date = None;
            self.lines.clear();
            self.ring = None;
            return self.tell(gfx, reading, animate);
        }
        Ok(false)
    }

    /// Shows a time and a date. Only what changed is drawn, and fades in if
    /// `animate`; see [`Self::forget_faded`]. Returns whether something is
    /// fading out.
    pub fn tell(&mut self, gfx: &Gfx, reading: Reading, animate: bool) -> Result<bool> {
        if reading == self.reading {
            return Ok(false);
        }
        self.forget_faded()?;
        if reading.date != self.reading.date {
            self.write_date(gfx, &reading.date, animate)?;
        }
        let height = self.spot.height as f32;
        let widths: Vec<f32> = self.lines.iter().map(|line| line.wide / height).collect();
        let first = self.signs.is_empty();
        self.block = self
            .spot
            .design
            .block(self.spot.align, &reading.time, &widths);
        self.place_date(gfx, animate)?;
        if (&reading.time, reading.minute) != (&self.reading.time, self.reading.minute) {
            self.tell_time(gfx, animate)?;
            self.tell_sky(gfx, &reading)?;
            self.tell_ring(gfx, reading.minute % 60, animate)?;
            self.tell_passed(gfx, reading.minute % 60, animate && !first)?;
        }
        self.reading = reading;
        if !animate {
            self.forget_faded()?;
        }
        Ok(!self.leaving.is_empty() || !self.turning.is_empty())
    }

    /// Shows the time that the clock is laid out for.
    fn tell_time(&mut self, gfx: &Gfx, animate: bool) -> Result<()> {
        let height = self.spot.height as f32;
        let (left, top) = (self.left(), self.spot.top as f32);
        let room = self.room();
        let mut before: Vec<Sign> = std::mem::take(&mut self.signs);
        let mut signs = Vec::with_capacity(self.block.signs.len());
        // From the right: at ten o'clock the minutes are still the minutes.
        let placed: Vec<_> = self.block.signs.iter().rev().copied().collect();
        for placed in placed {
            let piece = placed.piece;
            let at = Vector3::new(
                (left + placed.x * height).round() - room,
                (top + placed.y * height).round() - room,
                0.0,
            );
            let old = before
                .iter()
                .position(|old| old.piece.stands_for(piece))
                .map(|index| before.swap_remove(index));
            signs.push(match old {
                Some(mut same) if same.piece == piece => {
                    if same.at != at {
                        for part in [&same.shadow, &same.body] {
                            slide(gfx, part, at, animate)?;
                        }
                        same.at = at;
                    }
                    same
                }
                old => {
                    let new = self.draw_sign(gfx, piece, at)?;
                    if animate {
                        self.enter(gfx, &new, old)?;
                    } else if let Some(old) = old {
                        self.leaving.push((old.shadow, old.body));
                    }
                    new
                }
            });
        }
        for old in before {
            self.leave(gfx, old, animate)?;
        }
        signs.reverse();
        self.signs = signs;
        Ok(())
    }

    fn draw_sign(&self, gfx: &Gfx, piece: Piece, at: Vector3) -> Result<Sign> {
        let c = &gfx.compositor;
        let design = self.spot.design;
        let height = self.spot.height as f32;
        let mut art = gfx.lock_sign(design, piece, height, self.glass)?;
        let size = Vector2::new(art.width, art.height);
        let body = c.CreateContainerVisual()?;
        body.SetSize(size)?;
        if let Some(mask) = &art.glass {
            match gfx.shaped_backdrop(design.tone(), mask) {
                Some(brush) => {
                    let glass = c.CreateSpriteVisual()?;
                    glass.SetSize(size)?;
                    glass.SetBrush(&brush)?;
                    body.Children()?.InsertAtTop(&glass)?;
                }
                None => art = gfx.lock_sign(design, piece, height, false)?,
            }
        }
        let face = picture(gfx, &art.light, size)?;
        body.Children()?.InsertAtTop(&face)?;
        let shadow: ContainerVisual = match &art.shadow {
            Some(shadow) => picture(gfx, shadow, size)?.cast()?,
            None => c.CreateContainerVisual()?,
        };
        let bodies = match piece.part {
            Part::Passed => &self.passed,
            Part::Whole | Part::Shared(_) => &self.bodies,
        };
        // What two signs share lies over both of them, whichever is drawn first.
        let over = matches!(piece.part, Part::Shared(_));
        for (part, layer) in [(&shadow, &self.shadows), (&body, bodies)] {
            part.SetOffset(at)?;
            if over || !self.spot.design.style.is_plain() {
                layer.Children()?.InsertAtTop(part)?;
            } else {
                layer.Children()?.InsertAtBottom(part)?;
            }
        }
        Ok(Sign {
            piece,
            at,
            shadow,
            body,
            face,
            art: art.light,
        })
    }

    /// Brings a sign in, in the way of its style, for the one that was there.
    fn enter(&mut self, gfx: &Gfx, new: &Sign, old: Option<Sign>) -> Result<()> {
        let digits = old
            .as_ref()
            .is_some_and(|old| old.piece.sign.is_ascii_digit() && new.piece.sign.is_ascii_digit());
        if self.spot.design.style == LockClockStyle::Flip
            && digits
            && let Some(old) = old
        {
            return self.turn_over(gfx, new, old);
        }
        for part in [&new.shadow, &new.body] {
            part.SetOpacity(0.0)?;
            fade(gfx, part, 1.0)?;
        }
        if self.spot.design.style == LockClockStyle::Bricks {
            for part in [&new.shadow, &new.body] {
                fall(gfx, part, new.at, self.spot.height as f32)?;
            }
        }
        if self.rolls() {
            new.body.SetOffset(beside(new, 1.0)?)?;
            slide(gfx, &new.body, new.at, true)?;
        }
        match old {
            Some(old) => {
                if self.rolls() {
                    slide(gfx, &old.body, beside(&old, -1.0)?, true)?;
                }
                self.leave(gfx, old, true)
            }
            None => Ok(()),
        }
    }

    /// Whether the signs move up as they change. Where they lie over each other
    /// they only fade: what they share would not fit meanwhile.
    fn rolls(&self) -> bool {
        let Design { style, .. } = self.spot.design;
        style.is_plain() && style != LockClockStyle::Layers
    }

    fn leave(&mut self, gfx: &Gfx, old: Sign, animate: bool) -> Result<()> {
        if animate {
            fade(gfx, &old.shadow, 0.0)?;
            fade(gfx, &old.body, 0.0)?;
        }
        self.leaving.push((old.shadow, old.body));
        Ok(())
    }

    /// The upper half of the old card falls over the lower one, with the
    /// lower half of the new card on its back.
    fn turn_over(&mut self, gfx: &Gfx, new: &Sign, old: Sign) -> Result<()> {
        let c = &gfx.compositor;
        let size = new.face.Size()?;
        let half = size.Y / 2.0;
        let upper: CompositionClip = c.CreateInsetClipWithInsets(0.0, 0.0, 0.0, half)?.cast()?;
        let lower: CompositionClip = c.CreateInsetClipWithInsets(0.0, half, 0.0, 0.0)?.cast()?;
        let part = |brush: &CompositionSurfaceBrush, clip: &CompositionClip| -> Result<_> {
            let part = picture(gfx, brush, size)?;
            part.SetClip(clip)?;
            part.SetCenterPoint(Vector3::new(size.X / 2.0, half, 0.0))?;
            new.body.Children()?.InsertAtTop(&part)?;
            Ok(part)
        };
        new.face.SetClip(&upper)?;
        let resting = part(&old.art, &lower)?;
        let falling = part(&old.art, &upper)?;
        let landing = part(&new.art, &lower)?;
        landing.SetScale(Vector3::new(1.0, 0.0, 1.0))?;
        let turn = |part: &SpriteVisual, to: f32, wait: Duration, bend: [Vector2; 2]| {
            let turn = c.CreateVector3KeyFrameAnimation()?;
            let easing = c.CreateCubicBezierEasingFunction(bend[0], bend[1])?;
            turn.InsertKeyFrameWithEasingFunction(1.0, Vector3::new(1.0, to, 1.0), &easing)?;
            turn.SetDuration(FLIP.into())?;
            turn.SetDelayTime(wait.into())?;
            part.StartAnimation(h!("Scale"), &turn)
        };
        // Faster and faster down to the middle, and slower from there on.
        let falls = [Vector2::new(0.55, 0.0), Vector2::new(0.9, 0.55)];
        let lands = [Vector2::new(0.1, 0.45), Vector2::new(0.45, 1.0)];
        turn(&falling, 0.0, Duration::ZERO, falls)?;
        turn(&landing, 1.0, FLIP, lands)?;
        for part in [&old.shadow, &old.body] {
            take_out(part)?;
        }
        self.turning.push(Turning {
            body: new.body.clone(),
            face: new.face.clone(),
            halves: [resting, falling, landing],
        });
        Ok(())
    }

    /// Where the sun or the moon is. It moves too little in a minute to be
    /// animated.
    fn tell_sky(&mut self, gfx: &Gfx, reading: &Reading) -> Result<()> {
        let Design { style, .. } = self.spot.design;
        if style != LockClockStyle::Horizon {
            return Ok(());
        }
        let height = self.spot.height as f32;
        let (start, wide) = self.block.time;
        let sky = gfx.lock_sky(style, reading.minute, wide * height, height)?;
        self.skies.Children()?.RemoveAll()?;
        if let Some(sky) = sky {
            let sprite = picture(gfx, &sky.brush, Vector2::new(sky.width, sky.height))?;
            sprite.SetOffset(Vector3::new(
                self.left() + start * height - sky.room,
                (self.spot.top as f32 - sky.over).round(),
                0.0,
            ))?;
            self.skies.Children()?.InsertAtTop(&sprite)?;
        }
        Ok(())
    }

    /// The ring of minutes. The mark of the one that was is already white under
    /// its colour, which fades away; the colour comes in on the next.
    fn tell_ring(&mut self, gfx: &Gfx, minute: u16, animate: bool) -> Result<()> {
        let height = self.spot.height as f32;
        let Some(art) = gfx.lock_ring(self.spot.design, minute, height)? else {
            return Ok(());
        };
        let (left, top) = (
            self.left() - art.room,
            (self.spot.top as f32 - art.over).round(),
        );
        let children = self.skies.Children()?;
        let size = Vector2::new(art.width, art.height);
        let passed = picture(gfx, &art.passed, size)?;
        passed.SetOffset(Vector3::new(left, top, 0.0))?;
        let now = picture(gfx, &art.now, Vector2::new(art.side, art.side))?;
        now.SetOffset(Vector3::new(left + art.at.0, top + art.at.1, 0.0))?;
        let old = self.ring.take();
        let Some(old) = old else {
            let still = picture(gfx, &art.still, size)?;
            still.SetOffset(Vector3::new(left, top, 0.0))?;
            for part in [&still, &passed, &now] {
                children.InsertAtTop(part)?;
                if animate {
                    part.SetOpacity(0.0)?;
                    fade(gfx, &part.cast()?, 1.0)?;
                }
            }
            self.ring = Some(Ring { passed, now });
            return Ok(());
        };
        children.InsertAbove(&passed, &old.passed)?;
        children.InsertAtTop(&now)?;
        if animate {
            now.SetOpacity(0.0)?;
            fade(gfx, &now.cast()?, 1.0)?;
            let gone: ContainerVisual = old.now.cast()?;
            fade(gfx, &gone, 0.0)?;
            self.leaving.push((gone.clone(), gone));
        } else {
            children.Remove(&old.now)?;
        }
        if animate && minute == 0 {
            // A new hour: all of them go together.
            let gone: ContainerVisual = old.passed.cast()?;
            fade(gfx, &gone, 0.0)?;
            self.leaving.push((gone.clone(), gone));
        } else {
            children.Remove(&old.passed)?;
        }
        self.ring = Some(Ring { passed, now });
        Ok(())
    }

    /// How far the time is filled.
    fn tell_passed(&self, gfx: &Gfx, minute: u16, animate: bool) -> Result<()> {
        if self.spot.design.style != LockClockStyle::Passing {
            return Ok(());
        }
        let window = self.spot.window;
        let whole = (window.right - window.left) as f32;
        self.passed
            .SetSize(Vector2::new(whole, (window.bottom - window.top) as f32))?;
        let height = self.spot.height as f32;
        let (start, wide) = self.block.time;
        let part = f32::from(minute) / 60.0;
        let free = whole - (self.left() + (start + wide * part) * height);
        self.until.StopAnimation(h!("RightInset"))?;
        if !animate {
            self.until.SetRightInset(free)?;
            return Ok(());
        }
        let pass = gfx.compositor.CreateScalarKeyFrameAnimation()?;
        pass.InsertKeyFrameWithEasingFunction(1.0, free, &settling(gfx)?)?;
        pass.SetDuration(PASS.into())?;
        self.until.StartAnimation(h!("RightInset"), &pass)?;
        Ok(())
    }

    /// Draws the lines of the date, to be placed.
    fn write_date(&mut self, gfx: &Gfx, date: &str, animate: bool) -> Result<()> {
        let all = gfx.compositor.CreateContainerVisual()?;
        self.lines.clear();
        for art in gfx.lock_date(self.spot.design, date, self.spot.height as f32)? {
            let sprite = picture(gfx, &art.brush, Vector2::new(art.width, art.height))?;
            all.Children()?.InsertAtTop(&sprite)?;
            self.lines.push(Line {
                sprite,
                at: None,
                start: art.start,
                wide: art.wide,
                baseline: art.baseline,
            });
        }
        self.dates.Children()?.InsertAtTop(&all)?;
        if let Some(old) = self.date.replace(all.clone()) {
            if animate {
                fade(gfx, &old, 0.0)?;
            }
            self.leaving.push((old.clone(), old));
        }
        if animate {
            all.SetOpacity(0.0)?;
            fade(gfx, &all, 1.0)?;
        }
        Ok(())
    }

    /// Puts the lines of the date where they belong in the clock as it is laid
    /// out. The time under them may be wider or narrower than it was.
    fn place_date(&mut self, gfx: &Gfx, animate: bool) -> Result<()> {
        let height = self.spot.height as f32;
        let (left, top) = (self.left(), self.spot.top as f32);
        for (line, place) in self.lines.iter_mut().zip(&self.block.lines) {
            let at = Vector3::new(
                (left + place.x * height - line.start).round(),
                (top + place.baseline * height - line.baseline).round(),
                0.0,
            );
            if line.at != Some(at) {
                // There is nothing to slide from if it has just been written.
                let animate = animate && line.at.is_some();
                slide(gfx, &line.sprite.cast()?, at, animate)?;
                line.at = Some(at);
            }
        }
        Ok(())
    }

    /// Lets go of what has faded out, and of the halves of the cards that
    /// have turned over.
    pub fn forget_faded(&mut self) -> Result<()> {
        for (shadow, body) in self.leaving.drain(..) {
            for part in [shadow, body] {
                take_out(&part)?;
            }
        }
        for card in self.turning.drain(..) {
            card.face.SetClip(None::<&CompositionClip>)?;
            for half in card.halves {
                card.body.Children()?.Remove(&half)?;
            }
        }
        Ok(())
    }

    /// The wallpaper changed: the glass takes a new sample of it.
    pub fn refresh_backdrops(&self, gfx: &Gfx) -> Result<()> {
        gfx.refresh_backdrops(&self.root)?;
        Ok(())
    }
}

impl Drop for LockClock {
    fn drop(&mut self) {
        destroy(self.window);
    }
}

fn picture(gfx: &Gfx, brush: &CompositionSurfaceBrush, size: Vector2) -> Result<SpriteVisual> {
    let sprite = gfx.compositor.CreateSpriteVisual()?;
    sprite.SetSize(size)?;
    sprite.SetBrush(brush)?;
    Ok(sprite)
}

fn take_out(part: &ContainerVisual) -> Result<()> {
    if let Ok(parent) = part.Parent() {
        parent.Children()?.Remove(part)?;
    }
    Ok(())
}

/// Down to `to` from a little over it, with a small bounce.
fn fall(gfx: &Gfx, visual: &ContainerVisual, to: Vector3, height: f32) -> Result<()> {
    let c = &gfx.compositor;
    let falls =
        c.CreateCubicBezierEasingFunction(Vector2::new(0.5, 0.0), Vector2::new(0.9, 0.6))?;
    let bounces =
        c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.7), Vector2::new(0.6, 1.0))?;
    let over = |part: f32| Vector3::new(to.X, to.Y - height * part, to.Z);
    let fall = c.CreateVector3KeyFrameAnimation()?;
    fall.InsertKeyFrame(0.0, over(0.30))?;
    fall.InsertKeyFrameWithEasingFunction(0.55, to, &falls)?;
    fall.InsertKeyFrameWithEasingFunction(0.75, over(0.028), &bounces)?;
    fall.InsertKeyFrameWithEasingFunction(1.0, to, &falls)?;
    fall.SetDuration(DROP.into())?;
    visual.StartAnimation(h!("Offset"), &fall)?;
    Ok(())
}

/// A little under a sign's place, or over it.
fn beside(sign: &Sign, way: f32) -> Result<Vector3> {
    let by = sign.face.Size()?.Y * ROLL * way;
    Ok(Vector3::new(sign.at.X, sign.at.Y + by, 0.0))
}

fn slide(gfx: &Gfx, visual: &ContainerVisual, to: Vector3, animate: bool) -> Result<()> {
    if !animate {
        visual.StopAnimation(h!("Offset"))?;
        visual.SetOffset(to)?;
        return Ok(());
    }
    let slide = gfx.compositor.CreateVector3KeyFrameAnimation()?;
    slide.InsertKeyFrameWithEasingFunction(1.0, to, &settling(gfx)?)?;
    slide.SetDuration(crate::clock::FADE.into())?;
    visual.StartAnimation(h!("Offset"), &slide)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::gfx::lock_clock::private_gfx;
    pub(crate) use crate::gfx::trial::{picture_of, pump};
    use muelle_config::{ClockSize, Config, LockClockFont, LockClockPlacement};
    use std::time::Instant;
    use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow};

    /// Changes a digit in every style, in a real window past the edge of the
    /// displays. `MUELLE_LOCK_FRAMES`: a folder for what it looked like.
    #[test]
    #[ignore = "shows a window past the edge of the displays"]
    fn native_lock_clock_changes_in_every_style() -> Result<()> {
        let folder = std::env::var_os("MUELLE_LOCK_FRAMES").map(std::path::PathBuf::from);
        let (_queue, gfx) = private_gfx()?;
        let monitor = muelle_shell::system::Monitor {
            screen: RECT {
                left: 20_000,
                top: 0,
                right: 21_920,
                bottom: 1080,
            },
            work_left: 20_000,
            work_top: 34,
            work_right: 21_920,
            work_bottom: 1010,
            scale: 1.0,
        };
        let spot = |style| {
            placement::spot(
                Design::of(&Config {
                    lock_clock_style: style,
                    ..Default::default()
                }),
                LockClockPlacement::Center,
                ClockSize::Medium,
                &monitor,
            )
        };
        let reading = |style: LockClockStyle, time: &str, minute| Reading {
            time: time.into(),
            date: match style {
                LockClockStyle::Hour => "Thursday\nApril 23",
                style if style.is_plain() => "Thursday, April 23",
                _ => "Thu Apr 23",
            }
            .into(),
            minute,
        };
        let mut clock = LockClock::new(&gfx, spot(LockClockStyle::Glass), true)?;
        // SAFETY: Our own window.
        unsafe {
            let _ = ShowWindow(clock.window, SW_SHOWNOACTIVATE);
        }
        for (name, style) in [
            ("glass", LockClockStyle::Glass),
            ("frosted", LockClockStyle::Frosted),
            ("flip", LockClockStyle::Flip),
            ("horizon", LockClockStyle::Horizon),
            ("bricks", LockClockStyle::Bricks),
            ("hour", LockClockStyle::Hour),
            ("stack", LockClockStyle::Stack),
            ("passing", LockClockStyle::Passing),
            ("ring", LockClockStyle::Ring),
            ("layers", LockClockStyle::Layers),
            ("tall", LockClockStyle::Tall),
        ] {
            let spot = spot(style);
            let (width, height) = (
                spot.window.right - spot.window.left,
                spot.window.bottom - spot.window.top,
            );
            let minute = (reading(style, "12:21", 741), reading(style, "12:22", 742));
            // One sign more, and everything about the hour starts over.
            let hour = (reading(style, "9:59", 599), reading(style, "10:00", 600));
            clock.arrange(&gfx, spot, true, minute.0.clone(), false)?;
            clock.tell(&gfx, minute.0.clone(), false)?;
            let signs = match style {
                LockClockStyle::Hour | LockClockStyle::Stack => 4,
                LockClockStyle::Layers => 4 + 3,
                LockClockStyle::Passing => 5 * 2,
                _ => 5,
            };
            assert_eq!(clock.signs.len(), signs, "{name}");
            for (what, (before, after)) in [("", minute), ("hour_", hour)] {
                if !what.is_empty() && !style.is_plain() {
                    continue;
                }
                clock.tell(&gfx, before, false)?;
                pump(Duration::from_millis(250));
                let keep = |clock: &LockClock, frame: &str| -> Result<Vec<u8>> {
                    let pixels = picture_of(clock.window, width, height)?;
                    if let Some(folder) = &folder {
                        let file = format!("{name}_{what}{frame}_{width}x{height}.bgra");
                        std::fs::write(folder.join(file), &pixels)?;
                    }
                    Ok(pixels)
                };
                let before = keep(&clock, "before")?;
                assert!(clock.tell(&gfx, after, true)?, "{name}");
                let started = Instant::now();
                for frame in 1..=10 {
                    let next = started + Duration::from_millis(frame * 50);
                    pump(next.duration_since(Instant::now()));
                    keep(&clock, &format!("{:03}", frame * 50))?;
                }
                pump(Duration::from_millis(100));
                clock.forget_faded()?;
                pump(Duration::from_millis(100));
                let after = keep(&clock, "after")?;
                assert!(clock.leaving.is_empty() && clock.turning.is_empty());
                assert_ne!(before, after, "{name}: the new time should show");
                assert!(before.iter().any(|&byte| byte != 0), "{name}: blank");
            }
        }
        Ok(())
    }

    /// A clock in a corner, in its place and lifted for a dock: the same picture
    /// higher up, with nothing of it cut off.
    #[test]
    #[ignore = "shows a window past the edge of the displays"]
    fn native_lock_clock_should_be_whole_when_it_is_lifted() -> Result<()> {
        let (_queue, gfx) = private_gfx()?;
        let screen = RECT {
            left: 20_000,
            top: 0,
            right: 22_560,
            bottom: 1440,
        };
        let monitor = muelle_shell::system::Monitor {
            screen,
            work_left: screen.left,
            work_top: 28,
            work_right: screen.right,
            work_bottom: screen.bottom,
            scale: 1.0,
        };
        let spot = placement::spot(
            Design::of(&Config::default()),
            LockClockPlacement::BottomRight,
            ClockSize::Small,
            &monitor,
        );
        let rise = spot.rise_over(RECT {
            left: screen.left,
            top: 1440 - 200,
            right: screen.right,
            bottom: 1428,
        });
        let (width, height) = (
            spot.window.right - spot.window.left,
            spot.window.bottom - spot.window.top,
        );
        // Without glass: what shows through it is not the same higher up.
        let mut clock = LockClock::new(&gfx, spot, false)?;
        // SAFETY: Our own window.
        unsafe {
            let _ = ShowWindow(clock.window, SW_SHOWNOACTIVATE);
        }
        let reading = Reading {
            time: "05:43".into(),
            date: "Sat 2 Jan".into(),
            minute: 343,
        };
        clock.tell(&gfx, reading, false)?;
        pump(Duration::from_millis(300));
        let before = picture_of(clock.window, width, height)?;
        clock.lift(rise as f32)?;
        pump(Duration::from_millis(300));
        let after = picture_of(clock.window, width, height)?;
        let line = (width * 4) as usize;
        let up = rise as usize * line;
        // By its colours: the picture of a window is solid throughout.
        let drawn = |pixels: &[u8]| pixels.chunks(4).any(|pixel| pixel[..3] != [0; 3]);
        assert!(rise > 100, "{rise}");
        assert!(drawn(&before), "blank");
        assert!(!drawn(&before[..up]), "no room over it");
        assert!(before[up..] == after[..after.len() - up], "not the same");
        Ok(())
    }

    /// A slider in Settings moves: the window stays where it is, and each step is
    /// drawn well within a frame or two. Prints how long they take.
    #[test]
    #[ignore = "shows a window past the edge of the displays"]
    fn native_lock_clock_should_keep_up_with_a_slider() -> Result<()> {
        let (_queue, gfx) = private_gfx()?;
        let screen = RECT {
            left: 20_000,
            top: 0,
            right: 22_560,
            bottom: 1440,
        };
        let monitor = muelle_shell::system::Monitor {
            screen,
            work_left: screen.left,
            work_top: 28,
            work_right: screen.right,
            work_bottom: screen.bottom,
            scale: 1.0,
        };
        for font in [
            LockClockFont::Standard,
            LockClockFont::Rounded,
            LockClockFont::Stencil,
            LockClockFont::Serif,
            LockClockFont::Slab,
            LockClockFont::Rails,
        ] {
            let at = |weight, translucency| {
                let config = Config {
                    lock_clock_font: font,
                    lock_clock_weight: weight,
                    lock_clock_translucency: translucency,
                    ..Config::default()
                };
                let place = LockClockPlacement::BottomRight;
                placement::spot(Design::of(&config), place, ClockSize::Small, &monitor)
            };
            let mut clock = LockClock::new(&gfx, at(0, 55), true)?;
            // SAFETY: Our own window.
            unsafe {
                let _ = ShowWindow(clock.window, SW_SHOWNOACTIVATE);
            }
            let reading = Reading {
                time: "06:58".into(),
                date: "Sat 2 Jan".into(),
                minute: 418,
            };
            clock.tell(&gfx, reading.clone(), false)?;
            let mut took = |steps: &mut dyn Iterator<Item = Spot>| -> Result<(f32, f32)> {
                let (mut all, mut longest, mut count) = (0.0, 0.0_f32, 0.0);
                for spot in steps {
                    assert_eq!(spot.window, clock.spot().window, "{font:?}");
                    let start = std::time::Instant::now();
                    clock.arrange(&gfx, spot, true, reading.clone(), true)?;
                    let took = start.elapsed().as_secs_f32() * 1000.0;
                    (all, longest, count) = (all + took, longest.max(took), count + 1.0);
                    pump(Duration::from_millis(4));
                }
                Ok((all / count, longest))
            };
            let thick = took(&mut (1..=50).map(|step| at(step * 2, 55)))?;
            let clear = took(&mut (1..=50).map(|step| at(100, step * 2)))?;
            eprintln!(
                "{font:?}: thickness {:.1} ms (at most {:.1}), translucency {:.1} ms (at most {:.1})",
                thick.0, thick.1, clear.0, clear.1
            );
        }
        Ok(())
    }
}
