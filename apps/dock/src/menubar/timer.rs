//! The work timer in the menu bar, just left of Caffeine: an icon that grows
//! to the left into a capsule with the time and its buttons, and shrinks to a
//! countdown once started. It all happens inside the bar; what is in its way
//! moves aside. `timer_strip` says what stands where.
use super::{
    timer_strip::{self as strip, Face, Fit, Key, Piece, Sizes, Strip},
    *,
};
use crate::{gfx::timer::TimerSymbol, work_timer};
use muelle_core::work_timer::{LEAST, MOST, State as Work};
use windows::UI::Composition::VisualCollection;

/// How long it takes to grow and to shrink.
const OPEN_MS: u32 = 560;
const CLOSE_MS: u32 = 400;
/// Where some pieces take the place of others, they fade over this long, the
/// new ones a little after the old ones.
const PIECE_IN_MS: f32 = 170.0;
const PIECE_AFTER_MS: f32 = 38.0;
const PIECE_OUT_MS: f32 = 110.0;
/// The number rolling to the next one, and how far it travels.
const ROLL_MS: u32 = 260;
const ROLL: f32 = 13.0;
const PRESS_MS: u32 = 320;
/// Once the time is up it pulses this slowly.
const PULSE_MS: u32 = 2640;
const PULSE_LOW: f32 = 0.62;
/// The pieces fade over this much as they go behind the icon.
const SOFT: f32 = 8.0;
const FONT: f32 = 13.0;
const START_FONT: f32 = 12.0;
/// How faint minus is at the least time, and plus at the most.
const SPENT: f32 = 0.35;
/// How much of a button's surroundings belongs to it.
const REACH: f32 = 3.5;

/// What a click on the timer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Press {
    Icon,
    /// The capsule between its buttons.
    Capsule,
    Less,
    More,
    Start,
    Pause,
    Cancel,
}

/// What shares the bar with the timer: enough to tell where the island goes.
pub(super) struct Beside {
    pub style: IslandStyle,
    pub scale: f32,
    /// The bar's, and where the app's name and what follows it end.
    pub width: f32,
    pub name_end: f32,
    /// The bubble's song at its widest, if one plays.
    pub music: Option<f32>,
    pub providers: usize,
}

/// Where the timer goes, and where the island's room ends beside it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub fit: Fit,
    pub room_end: f32,
}

impl Beside {
    pub(super) fn new(look: &Look, width: f32, name_end: f32) -> Self {
        Self {
            style: look.widgets.island_style,
            scale: look.scale,
            width,
            name_end,
            music: look
                .track
                .as_ref()
                .map(|_| (BUBBLE_MUSIC_WIDTH * look.scale).round()),
            providers: look.active_providers.count(),
        }
    }

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    /// Where the island goes with room up to `room_end`. `music`: the song's
    /// width, which only the bubble goes by.
    pub(super) fn triggers(
        &self,
        room_end: f32,
        music: Option<f32>,
    ) -> [(Island, Option<Span>); 2] {
        let left = self.name_end + self.px(8.0);
        match self.style {
            IslandStyle::Notch => trigger_layout(
                Span {
                    left,
                    right: room_end - self.px(8.0),
                },
                self.width / 2.0,
                self.scale,
                music.is_some(),
                self.providers,
            ),
            IslandStyle::Bubble => bubble_trigger_layout(
                Span {
                    left,
                    right: room_end,
                },
                self.scale,
                music,
                self.providers,
            ),
        }
    }

    /// The timer with its icon ending at `right`, `full` or `short` wide:
    /// short rather than have the island move or shrink for it.
    pub(super) fn place(&self, face: Face, right: f32, full: f32, short: f32) -> Place {
        let closed_end = right - self.px(strip::ICON) - self.px(ITEM_GAP);
        let ends = |room_end| {
            let [(_, music), (_, usage)] = self.triggers(room_end, self.music);
            music.or(usage).zip(usage.or(music))
        };
        let taken = match self.style {
            IslandStyle::Notch => {
                ends(closed_end).map_or(self.name_end, |(_, last)| last.right + self.px(8.0))
            }
            // It is always beside the timer, and moves with it: what counts
            // is that all of it still fits.
            IslandStyle::Bubble => {
                let wide = ends(100_000.0).map_or(0.0, |(first, last)| last.right - first.left);
                self.name_end + self.px(8.0) + wide
            }
        };
        let gap = self.px(strip::GAP);
        let end = right + self.px(strip::ICON_MARGIN);
        let mut fit = strip::fit(end, taken + gap, self.name_end, full, short);
        if face == Face::Closed {
            fit.over_name = false;
            return Place {
                fit,
                room_end: closed_end,
            };
        }
        Place {
            fit,
            room_end: fit.left - gap,
        }
    }
}

/// The timer as this bar last drew it.
#[derive(Default)]
pub(super) struct TimerView {
    shown: Option<Shown>,
    motion: Option<Motion>,
    /// Where the capsule is in the bar, or the icon alone.
    pub span: Span,
    /// What the wheel has turned short of a whole notch (`wheel_percent`).
    wheel: i32,
}

struct Shown {
    face: Face,
    strip: Strip,
    scale: f32,
    /// The time left, as written.
    time: String,
    since: Instant,
    pieces: Vec<Drawn>,
}

/// A piece on screen, with what of it can change without drawing it again.
struct Drawn {
    key: Key,
    place: ContainerVisual,
    /// The number, the time or a button's sign.
    content: SpriteVisual,
}

/// On its way from one face to the next.
struct Motion {
    since: Instant,
    from: Strip,
    from_face: Face,
    from_width: f32,
    from_time: String,
    /// How far right of its new place the island was.
    island: f32,
}

/// The capsule's colours: the notch's own, with iOS's orange.
#[derive(Clone, Copy)]
struct Paint {
    fill: Color,
    disc: Color,
    ink: Color,
    orange: Color,
    /// Orange letters, dark enough to read on a light capsule.
    time: Color,
    on_orange: Color,
    pause: Color,
}

impl Paint {
    fn new(look: &Look) -> Self {
        let fill = notch_fill(look);
        let on_orange = rgba(27, 16, 0, 255);
        if look.light {
            Self {
                fill,
                disc: rgba(0, 0, 0, 26),
                ink: rgba(0, 0, 0, 219),
                orange: rgba(255, 149, 0, 255),
                time: rgba(196, 82, 0, 255),
                on_orange,
                pause: rgba(255, 149, 0, 56),
            }
        } else {
            Self {
                fill,
                disc: rgba(56, 56, 60, 255),
                ink: rgba(255, 255, 255, 240),
                orange: rgba(255, 159, 10, 255),
                time: rgba(255, 159, 10, 255),
                on_orange,
                pause: rgba(74, 47, 5, 255),
            }
        }
    }

    fn icon(&self, face: Face) -> Color {
        match face {
            Face::Closed | Face::Setting => self.ink,
            Face::Counting { .. } | Face::Controls { .. } => self.time,
            Face::Over => self.on_orange,
        }
    }
}

/// How much of the way a capsule has gone `t` seconds into its motion:
/// growing it overshoots by a hair, shrinking it does not.
fn glide(t: f32, growing: bool) -> f32 {
    if growing {
        spring(t, 0.8, 14.5)
    } else {
        settle(t, 19.0)
    }
}

impl Motion {
    fn growing(&self, to: f32) -> bool {
        to > self.from_width
    }

    fn ms(&self, to: f32) -> u32 {
        if self.growing(to) { OPEN_MS } else { CLOSE_MS }
    }

    /// From 1 to 0: what is left of the way at `now`.
    fn rest(&self, to: f32, now: Instant) -> f32 {
        1.0 - glide(
            now.duration_since(self.since).as_secs_f32(),
            self.growing(to),
        )
    }

    fn width(&self, to: f32, now: Instant) -> f32 {
        to + (self.from_width - to) * self.rest(to, now)
    }
}

/// Whether both faces have this piece, so that it neither goes nor comes.
fn pieces_kept(old: Face, new: Face, key: Key) -> bool {
    let has = |face| {
        matches!(
            (face, key),
            (Face::Counting { .. } | Face::Controls { .. }, Key::Time)
                | (
                    Face::Setting,
                    Key::Less | Key::More | Key::Number | Key::Unit | Key::Start
                )
                | (Face::Controls { .. }, Key::Pause | Key::Cancel)
                | (Face::Over, Key::Words)
        )
    };
    has(old) && has(new)
}

fn keyframes(
    c: &Compositor,
    ms: u32,
    frames: &[(f32, f32)],
) -> Result<windows::UI::Composition::CompositionAnimation> {
    let linear = c.CreateLinearEasingFunction()?;
    let animation = c.CreateScalarKeyFrameAnimation()?;
    animation.SetDuration(duration_ms(ms))?;
    for &(at, value) in frames {
        animation.InsertKeyFrameWithEasingFunction(at.clamp(0.0, 1.0), value, &linear)?;
    }
    Ok(animation.cast()?)
}

/// `value` at 48 moments of a motion.
fn sampled(
    c: &Compositor,
    ms: u32,
    growing: bool,
    value: impl Fn(f32) -> f32,
) -> Result<windows::UI::Composition::CompositionAnimation> {
    const STEPS: u32 = 48;
    let frames: Vec<(f32, f32)> = (0..=STEPS)
        .map(|step| {
            let at = step as f32 / STEPS as f32;
            let gone = if step == STEPS {
                1.0
            } else {
                glide(at * ms as f32 / 1000.0, growing)
            };
            (at, value(gone))
        })
        .collect();
    keyframes(c, ms, &frames)
}

/// `brush` in one colour, `width` by `height`.
fn tinted(
    c: &Compositor,
    brush: &CompositionSurfaceBrush,
    color: Color,
    (width, height): (f32, f32),
) -> Result<SpriteVisual> {
    let mask = c.CreateMaskBrush()?;
    mask.SetSource(&c.CreateColorBrushWithColor(color)?)?;
    mask.SetMask(brush)?;
    let sprite = c.CreateSpriteVisual()?;
    sprite.SetBrush(&mask)?;
    sprite.SetSize(Vector2::new(width, height))?;
    Ok(sprite)
}

/// Everything needed to draw the capsule's pieces.
struct Painter<'a> {
    gfx: &'a Gfx,
    scale: f32,
    height: f32,
    paint: Paint,
    short: bool,
    paused: bool,
    minutes: u32,
}

impl Painter<'_> {
    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    fn label(&self, text: &str, size: f32) -> Result<LabelBrush> {
        if text.starts_with(|sign: char| sign.is_ascii_digit()) {
            return self.gfx.counting_brush(text, self.scale, size);
        }
        self.gfx
            .text_brush_sized(text, self.scale, size, true, Ink::Light)
    }

    fn word(&self, text: &str, size: f32, color: Color) -> Result<(SpriteVisual, f32)> {
        let label = self.label(text, size)?;
        let sprite = tinted(
            &self.gfx.compositor,
            &label.brush,
            color,
            (label.width, label.height),
        )?;
        sprite.SetOffset(Vector3::new(
            0.0,
            ((self.height - label.height) / 2.0).round(),
            0.0,
        ))?;
        Ok((sprite, label.width))
    }

    /// The number of minutes, where it stands in its place: beside the unit,
    /// or in the middle on its own.
    fn number(&self, width: f32) -> Result<SpriteVisual> {
        let (sprite, own) = self.word(&self.minutes.to_string(), FONT, self.paint.ink)?;
        let unit_first = unit_first();
        let left = if self.short {
            ((width - own) / 2.0).round()
        } else if unit_first {
            0.0
        } else {
            width - own
        };
        let top = sprite.Offset()?.Y;
        sprite.SetOffset(Vector3::new(left, top, 0.0))?;
        Ok(sprite)
    }

    /// A piece at its place in a capsule whose right end is at `end`.
    fn piece(&self, piece: Piece, end: f32, time: &str) -> Result<Drawn> {
        let c = &self.gfx.compositor;
        let Piece { key, right, width } = piece;
        let place = c.CreateContainerVisual()?;
        place.SetSize(Vector2::new(width, self.height))?;
        place.SetOffset(Vector3::new(end - right - width, 0.0, 0.0))?;
        place.SetCenterPoint(Vector3::new(width / 2.0, self.height / 2.0, 0.0))?;
        let inside = place.Children()?;
        let button = |fill: Color, symbol: Option<TimerSymbol>, ink: Color| -> Result<_> {
            let side = self.px(strip::BUTTON);
            let top = ((self.height - side) / 2.0).round();
            add_rounded_box(c, &inside, 0.0, top, width, side, side / 2.0, fill, None)?;
            let Some(symbol) = symbol else {
                let (word, own) = self.word(strings::text().timer_start, START_FONT, ink)?;
                let y = word.Offset()?.Y;
                word.SetOffset(Vector3::new(((width - own) / 2.0).round(), y, 0.0))?;
                return Ok(word);
            };
            let sign = tinted(c, &self.gfx.timer_symbol(symbol, side)?, ink, (side, side))?;
            sign.SetOffset(Vector3::new(0.0, top, 0.0))?;
            Ok(sign)
        };
        let paint = self.paint;
        let content = match key {
            Key::Less => button(paint.disc, Some(TimerSymbol::Less), paint.ink)?,
            Key::More => button(paint.disc, Some(TimerSymbol::More), paint.ink)?,
            Key::Cancel => button(paint.disc, Some(TimerSymbol::Cancel), paint.ink)?,
            Key::Pause => {
                let symbol = if self.paused {
                    TimerSymbol::Start
                } else {
                    TimerSymbol::Pause
                };
                button(paint.pause, Some(symbol), paint.time)?
            }
            Key::Start => {
                let symbol = self.short.then_some(TimerSymbol::Start);
                button(paint.orange, symbol, paint.on_orange)?
            }
            Key::Number => self.number(width)?,
            Key::Unit => self.word(strings::text().timer_unit, FONT, paint.ink)?.0,
            Key::Time => {
                let (word, _) = self.word(time, FONT, paint.time)?;
                word.SetOpacity(if self.paused { 0.5 } else { 1.0 })?;
                word
            }
            Key::Words => {
                self.word(strings::text().timer_over, FONT, paint.on_orange)?
                    .0
            }
        };
        inside.InsertAtTop(&content)?;
        Ok(Drawn {
            key,
            place,
            content,
        })
    }
}

/// Whether the unit is read before the number, from left to right.
fn unit_first() -> bool {
    strings::language() == Language::Ar
}

/// A sign goes faint once its button has nothing left to do.
fn dim_signs(pieces: &[Drawn], minutes: u32) -> Result<()> {
    for piece in pieces {
        let spent = match piece.key {
            Key::Less => minutes <= LEAST,
            Key::More => minutes >= MOST,
            _ => continue,
        };
        piece.content.SetOpacity(if spent { SPENT } else { 1.0 })?;
    }
    Ok(())
}

impl MenuBar {
    /// What the timer shows on this bar now.
    pub(super) fn timer_face(&self) -> Face {
        let timer = work_timer::get();
        let digits = timer
            .shown(Instant::now())
            .map_or(0, |time| time.len() as u8);
        let paused = matches!(timer.state(), Work::Paused { .. });
        match timer.state() {
            Work::Over => Face::Over,
            Work::Idle if self.timer_open => Face::Setting,
            Work::Idle => Face::Closed,
            _ if self.timer_open => Face::Controls { digits, paused },
            _ => Face::Counting { digits, paused },
        }
    }

    /// Draws the timer with its icon ending at `right`, and says where the
    /// room left of it ends. `name_end`: where the app's name ends.
    pub(super) fn draw_timer(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        (width, bar_height): (f32, f32),
        name_end: f32,
        right: f32,
    ) -> Result<Place> {
        let c = &gfx.compositor;
        let px = |logical: f32| (logical * look.scale).round();
        let face = look.timer;
        let timer = work_timer::get();
        let inset = px(BUBBLE_VERTICAL_INSET);
        let mut painter = Painter {
            gfx,
            scale: look.scale,
            height: bar_height - 2.0 * inset,
            paint: Paint::new(look),
            short: false,
            paused: matches!(timer.state(), Work::Paused { .. }),
            minutes: timer.minutes(),
        };
        let time = timer.shown(Instant::now()).unwrap_or_default();
        let sizes = self.timer_sizes(&painter, face, &time)?;
        let laid = |short| strip::strip(face, short, unit_first(), &sizes, look.scale);
        let (full, short) = (laid(false), laid(true));
        // The capsule reaches a touch past the icon.
        let end = right + px(strip::ICON_MARGIN);
        // Kept for the control center: drawn all the same, for its capsule to
        // grow out of here once it starts, but out of sight and out of reach.
        let away = face == Face::Closed && !look.widgets.work_timer;
        let mut place =
            Beside::new(look, width, name_end).place(face, right, full.width, short.width);
        if away {
            place.room_end = right;
        }
        let fit = place.fit;
        painter.short = fit.short;
        let strip = if fit.short { short } else { full };
        self.begin_timer_motion(&strip, look.scale);

        let now = Instant::now();
        let motion = self.timer.motion.as_ref();
        let ms = motion.map_or(1, |motion| motion.ms(strip.width));
        let progress = motion.map_or(1.0, |motion| motion_progress(motion.since, now, ms));
        let growing = motion.is_some_and(|motion| motion.growing(strip.width));
        let widest = motion.map_or(strip.width, |motion| motion.from_width.max(strip.width));
        // Room for the overshoot, but never past the bar's own end.
        let room = (widest + px(strip::GAP)).min(end).max(1.0);
        // Closed it is a circle around the icon, there to grow from.
        let circle = |width: f32| width.max(painter.height);
        let to = circle(strip.width);
        let from = motion.map_or(to, |motion| circle(motion.from_width));
        // How wide it is once it has gone so much of the way.
        let wide = |gone: f32| (from + (to - from) * gone).min(room);

        // The capsule: its outline is what grows, so nothing in it is
        // squashed, and nothing shows outside it.
        let capsule = c.CreateContainerVisual()?;
        capsule.SetSize(Vector2::new(room, painter.height))?;
        capsule.SetOffset(Vector3::new(end - room, inset, 0.0))?;
        let radius = painter.height / 2.0;
        let outline = c.CreateRoundedRectangleGeometry()?;
        outline.SetCornerRadius(Vector2::new(radius, radius))?;
        outline.SetSize(Vector2::new(to, painter.height))?;
        outline.SetOffset(Vector2::new(room - to, 0.0))?;
        capsule.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;
        let inside = capsule.Children()?;
        let fill = |color: Color, layers: &VisualCollection| {
            add_visual(
                c,
                layers,
                &c.CreateColorBrushWithColor(color)?.cast()?,
                0.0,
                0.0,
                room,
                painter.height,
            )
        };
        fill(painter.paint.fill, &inside)?;
        capsule.SetOpacity(if face == Face::Closed { 0.0 } else { 1.0 })?;

        let from_face = motion.map(|motion| motion.from_face);
        if face == Face::Over || from_face == Some(Face::Over) {
            let orange = c.CreateContainerVisual()?;
            orange.SetSize(Vector2::new(room, painter.height))?;
            let glow = fill(painter.paint.orange, &orange.Children()?)?;
            inside.InsertAtTop(&orange)?;
            if from_face.is_some_and(|from| from != Face::Over) {
                let fade = keyframes(c, ms, &[(0.0, 0.0), (0.5, 1.0), (1.0, 1.0)])?;
                start_at(&orange, h!("Opacity"), &fade, progress)?;
            }
            if face == Face::Over && system::animations_enabled() {
                self.pulse(c, &glow, now)?;
            }
        }

        // The pieces hang on the capsule's left edge and ride with it: out
        // from behind the icon, and back. A time left that stays on is the
        // exception: it stands still, and its buttons ride from behind it.
        let kept = |key| from_face.is_some_and(|from| pieces_kept(from, face, key));
        let still = strip
            .pieces
            .iter()
            .find(|piece| piece.key == Key::Time && kept(Key::Time));
        let behind = still.map_or(px(strip::ICON_MARGIN) + px(strip::ICON), |time| {
            time.right + time.width
        });
        let stage = c.CreateContainerVisual()?;
        stage.SetSize(Vector2::new((room - behind).max(0.0), painter.height))?;
        stage.SetClip(&c.CreateInsetClip()?)?;
        inside.InsertAtTop(&stage)?;
        let stage = stage.Children()?;
        // What carries the pieces of a strip so wide.
        let ride = |width: f32| -> Result<VisualCollection> {
            let rider = c.CreateContainerVisual()?;
            rider.SetSize(Vector2::new(room, painter.height))?;
            if motion.is_some() {
                let slide = sampled(c, ms, growing, |gone| width - wide(gone))?;
                start_at(&rider, h!("Offset.X"), &slide, progress)?;
            }
            stage.InsertAtTop(&rider)?;
            Ok(rider.Children()?)
        };
        // Out of the icon and back into it they need no fading.
        let fades = face != Face::Closed && from_face.is_some_and(|from| from != Face::Closed);

        // What goes, then what stays or comes.
        if let Some(motion) = motion {
            let old = Painter {
                short: !motion
                    .from
                    .pieces
                    .iter()
                    .any(|piece| piece.key == Key::Unit),
                paused: matches!(
                    motion.from_face,
                    Face::Counting { paused: true, .. } | Face::Controls { paused: true, .. }
                ),
                ..painter
            };
            let rider = ride(motion.from.width)?;
            for &piece in &motion.from.pieces {
                if kept(piece.key) {
                    continue;
                }
                let drawn = old.piece(piece, room, &motion.from_time)?;
                rider.InsertAtTop(&drawn.place)?;
                if fades {
                    let gone = PIECE_OUT_MS / ms as f32;
                    let fade = keyframes(c, ms, &[(0.0, 1.0), (gone, 0.0), (1.0, 0.0)])?;
                    start_at(&drawn.place, h!("Opacity"), &fade, progress)?;
                }
            }
        }
        let rider = ride(strip.width)?;
        let mut pieces = Vec::with_capacity(strip.pieces.len());
        for &piece in &strip.pieces {
            let drawn = painter.piece(piece, room, &time)?;
            if piece.key == Key::Time && kept(Key::Time) {
                inside.InsertAtTop(&drawn.place)?;
            } else {
                rider.InsertAtTop(&drawn.place)?;
            }
            if fades && !kept(piece.key) {
                let start = PIECE_AFTER_MS / ms as f32;
                let fade = keyframes(
                    c,
                    ms,
                    &[
                        (0.0, 0.0),
                        (start, 0.0),
                        (start + PIECE_IN_MS / ms as f32, 1.0),
                        (1.0, 1.0),
                    ],
                )?;
                start_at(&drawn.place, h!("Opacity"), &fade, progress)?;
            }
            pieces.push(drawn);
        }
        dim_signs(&pieces, painter.minutes)?;
        if motion.is_some() && face != Face::Over {
            // In the capsule's own colour: gone once nothing slides under it.
            let soft = if from_face == Some(Face::Over) {
                painter.paint.orange
            } else {
                painter.paint.fill
            };
            let brush = c.CreateLinearGradientBrush()?;
            brush.SetStartPoint(Vector2::new(0.0, 0.0))?;
            brush.SetEndPoint(Vector2::new(1.0, 0.0))?;
            for (at, color) in [(0.0, Color { A: 0, ..soft }), (1.0, soft)] {
                let stop = c.CreateColorGradientStopWithOffsetAndColor(at, color)?;
                brush.ColorStops()?.Append(&stop)?;
            }
            let width = px(SOFT);
            let (left, height) = (room - behind - width, painter.height);
            let edge = add_visual(c, &stage, &brush.cast()?, left, 0.0, width, height)?;
            if face != Face::Closed {
                let fade = keyframes(c, ms, &[(0.0, 1.0), (0.45, 1.0), (0.8, 0.0), (1.0, 0.0)])?;
                start_at(&edge, h!("Opacity"), &fade, progress)?;
            }
        }
        if face != Face::Closed || motion.is_some() {
            layers.InsertAtTop(&capsule)?;
        }

        // The icon stays where it is, over the capsule.
        let side = px(strip::ICON);
        let mask = gfx.timer_symbol(TimerSymbol::Timer, side)?;
        let icon = |color: Color| -> Result<SpriteVisual> {
            let icon = tinted(c, &mask, color, (side, side))?;
            icon.SetOffset(Vector3::new(
                (right - side).round(),
                ((bar_height - side) / 2.0).round(),
                0.0,
            ))?;
            layers.InsertAtTop(&icon)?;
            if !look.widgets.work_timer {
                let was = from_face.unwrap_or(face) != Face::Closed;
                let is = face != Face::Closed;
                icon.SetOpacity(if is { 1.0 } else { 0.0 })?;
                if was != is {
                    // Here well before the capsule, and gone after it.
                    let frames: &[(f32, f32)] = if is {
                        &[(0.0, 0.0), (0.3, 1.0), (1.0, 1.0)]
                    } else {
                        &[(0.0, 1.0), (0.5, 1.0), (0.9, 0.0), (1.0, 0.0)]
                    };
                    start_at(&icon, h!("Opacity"), &keyframes(c, ms, frames)?, progress)?;
                }
            }
            Ok(icon)
        };
        let color = painter.paint.icon(face);
        if let Some(motion) = motion {
            let size = sampled(c, ms, growing, wide)?;
            let offset = sampled(c, ms, growing, |gone| room - wide(gone))?;
            start_at(&outline, h!("Size.X"), &size, progress)?;
            start_at(&outline, h!("Offset.X"), &offset, progress)?;
            // The capsule appears as it leaves the icon, and goes as it
            // reaches it again.
            let show: Option<&[(f32, f32)]> = if motion.from_face == Face::Closed {
                Some(&[(0.0, 0.0), (0.12, 1.0), (1.0, 1.0)])
            } else if face == Face::Closed {
                Some(&[(0.0, 1.0), (0.55, 1.0), (0.9, 0.0), (1.0, 0.0)])
            } else {
                None
            };
            if let Some(frames) = show {
                start_at(
                    &capsule,
                    h!("Opacity"),
                    &keyframes(c, ms, frames)?,
                    progress,
                )?;
            }
            let old = painter.paint.icon(motion.from_face);
            if old != color && look.widgets.work_timer {
                let fade = keyframes(c, ms, &[(0.0, 1.0), (0.25, 1.0), (0.5, 0.0), (1.0, 0.0)])?;
                start_at(&icon(old)?, h!("Opacity"), &fade, progress)?;
                let fade = keyframes(c, ms, &[(0.0, 0.0), (0.35, 1.0), (1.0, 1.0)])?;
                start_at(&icon(color)?, h!("Opacity"), &fade, progress)?;
            } else {
                // The one that is seen: that of the capsule's side of it.
                let coloured = if face == Face::Closed { old } else { color };
                icon(coloured)?;
            }
        } else {
            icon(color)?;
        }

        if away {
            self.timer.span = Span::default();
        } else {
            self.timer_zones(look, right, end, fit.left, &strip);
        }
        let since = self
            .timer
            .shown
            .as_ref()
            .filter(|shown| shown.face == face)
            .map_or(now, |shown| shown.since);
        self.timer.shown = Some(Shown {
            face,
            strip,
            scale: look.scale,
            time,
            since,
            pieces,
        });
        Ok(place)
    }

    fn timer_sizes(&self, painter: &Painter<'_>, face: Face, time: &str) -> Result<Sizes> {
        let width = |text: &str, size: f32| -> Result<f32> { Ok(painter.label(text, size)?.width) };
        let text = strings::text();
        Ok(match face {
            Face::Closed => Sizes::default(),
            Face::Setting => Sizes {
                number: width("000", FONT)?,
                unit: width(text.timer_unit, FONT)?,
                start: width(text.timer_start, START_FONT)?,
                ..Sizes::default()
            },
            Face::Counting { .. } | Face::Controls { .. } => Sizes {
                time: width(time, FONT)?,
                ..Sizes::default()
            },
            Face::Over => Sizes {
                words: width(text.timer_over, FONT)?,
                ..Sizes::default()
            },
        })
    }

    /// Sets off from what was on screen, wherever it had got to.
    fn begin_timer_motion(&mut self, strip: &Strip, scale: f32) {
        let now = Instant::now();
        let view = &mut self.timer;
        if let Some(motion) = &view.motion {
            let to = view.shown.as_ref().map_or(0.0, |shown| shown.strip.width);
            if motion_progress(motion.since, now, motion.ms(to)) >= 1.0 {
                view.motion = None;
            }
        }
        let Some(shown) = &view.shown else {
            return;
        };
        // Pausing changes nothing about where it was going.
        if shown.strip.width == strip.width {
            return;
        }
        let from_width = view.motion.as_ref().map_or(shown.strip.width, |motion| {
            motion.width(shown.strip.width, now)
        });
        let moves = shown.scale == scale
            && self.visible
            && (!self.auto_hide || self.revealed)
            && system::animations_enabled();
        let island = view.motion.as_ref().map_or(0.0, |motion| {
            motion.island * motion.rest(shown.strip.width, now)
        });
        self.timer.motion = moves.then(|| Motion {
            since: now,
            from: shown.strip.clone(),
            from_face: shown.face,
            from_width,
            from_time: shown.time.clone(),
            island,
        });
    }

    /// The island makes room as the capsule grows, and comes back with it.
    /// `before`: its right end, drawn last time. `name_end`: where the app's
    /// name ends.
    pub(super) fn glide_island(
        &mut self,
        c: &Compositor,
        island: &ContainerVisual,
        before: Option<f32>,
        name_end: f32,
    ) -> Result<()> {
        let after = self.triggers_span.right;
        let (Some(motion), Some(shown)) = (&mut self.timer.motion, &self.timer.shown) else {
            return Ok(());
        };
        let (to, now) = (shown.strip.width, Instant::now());
        if let Some(before) = before {
            motion.island += before - after;
        }
        let by = motion.island;
        if by.abs() < 0.5 {
            return Ok(());
        }
        let (ms, growing) = (motion.ms(to), motion.growing(to));
        let progress = motion_progress(motion.since, now, ms);
        let slide = sampled(c, ms, growing, |gone| by * (1.0 - gone))?;
        start_at(island, h!("Offset.X"), &slide, progress)?;
        // Coming back, the lyrics have their whole length again at once:
        // their left end waits at the app's name, round as it always is.
        let (Some(live), Some(look)) = (&self.live_line, &self.look) else {
            return Ok(());
        };
        if by > 0.0 || self.live_span.width() <= 0.0 {
            return Ok(());
        }
        let left = name_end + 2.0 * (LIVE_GAP * look.scale).round();
        let height = live.height;
        let edge = c.CreateRoundedRectangleGeometry()?;
        edge.SetCornerRadius(Vector2::new(height / 2.0, height / 2.0))?;
        // Past the stage's own end, which the island covers.
        edge.SetSize(Vector2::new(live.stage.Size()?.X - by, height))?;
        edge.SetOffset(Vector2::new(
            left,
            (BUBBLE_VERTICAL_INSET * look.scale).round(),
        ))?;
        live.stage
            .SetClip(&c.CreateGeometricClipWithGeometry(&edge)?)?;
        let wait = sampled(c, ms, growing, |gone| left - by * (1.0 - gone))?;
        start_at(&edge, h!("Offset.X"), &wait, progress)
    }

    /// Whether the build under way is the one that set the timer moving.
    pub(super) fn timer_just_moved(&self, before: Option<Instant>) -> bool {
        self.timer_moving_since() != before && self.timer.motion.is_some()
    }

    pub(super) fn timer_moving_since(&self) -> Option<Instant> {
        self.timer.motion.as_ref().map(|motion| motion.since)
    }

    fn pulse(&self, c: &Compositor, glow: &SpriteVisual, now: Instant) -> Result<()> {
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.4, 0.0), Vector2::new(0.6, 1.0))?;
        let pulse = c.CreateScalarKeyFrameAnimation()?;
        pulse.SetDuration(duration_ms(PULSE_MS))?;
        pulse.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        pulse.InsertKeyFrame(0.0, 1.0)?;
        pulse.InsertKeyFrameWithEasingFunction(0.5, PULSE_LOW, &ease)?;
        pulse.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease)?;
        // Drawn again, it goes on from where it was.
        let since = self
            .timer
            .shown
            .as_ref()
            .filter(|shown| shown.face == Face::Over)
            .map_or(now, |shown| shown.since);
        let at = motion_progress(since, now, PULSE_MS).fract();
        start_at(glow, h!("Opacity"), &pulse.cast()?, at)
    }

    /// Its buttons first, then the icon, then the capsule around them.
    fn timer_zones(&mut self, look: &Look, right: f32, end: f32, left: f32, strip: &Strip) {
        let px = |logical: f32| (logical * look.scale).round();
        let slop = px(HIT_SLOP);
        let icon = right - px(strip::ICON);
        for piece in &strip.pieces {
            let press = match piece.key {
                Key::Less => Press::Less,
                Key::More => Press::More,
                Key::Start => Press::Start,
                Key::Pause => Press::Pause,
                Key::Cancel => Press::Cancel,
                Key::Number | Key::Unit | Key::Time | Key::Words => continue,
            };
            let from = (end - piece.right - piece.width).max(left);
            let reach = px(REACH);
            self.zones.push((
                from - reach,
                end - piece.right + reach,
                Action::Timer(press),
            ));
        }
        let closed = look.timer == Face::Closed;
        let before = if closed { slop } else { px(REACH) };
        self.zones
            .push((icon - before, right + slop, Action::Timer(Press::Icon)));
        if closed {
            self.timer.span = Span { left: icon, right };
        } else {
            self.timer.span = Span { left, right: end };
            self.zones
                .push((left, right + slop, Action::Timer(Press::Capsule)));
        }
    }

    pub(super) fn press_timer(&mut self, gfx: &Gfx, press: Press) -> Result<()> {
        self.close_island(gfx, NotchMotion::Close)?;
        let now = Instant::now();
        match (press, self.timer_face()) {
            (Press::Less | Press::More, _) => {
                let more = press == Press::More;
                self.bump_timer(&gfx.compositor, if more { Key::More } else { Key::Less })?;
                return self.step_timer(gfx, more);
            }
            (Press::Start, _) => {
                work_timer::change(|timer| timer.start(now));
                self.timer_open = false;
            }
            (Press::Cancel, _) | (_, Face::Over) => {
                work_timer::change(muelle_core::work_timer::WorkTimer::cancel);
                self.timer_open = false;
            }
            (Press::Pause, _) => {
                work_timer::change(|timer| timer.pause(now));
                self.refresh(gfx)?;
                return self.bump_timer(&gfx.compositor, Key::Pause);
            }
            // Between the buttons, while choosing the time.
            (Press::Capsule, Face::Setting) => return Ok(()),
            (_, Face::Setting | Face::Controls { .. }) => self.timer_open = false,
            (_, Face::Closed) => {
                work_timer::change(muelle_core::work_timer::WorkTimer::open);
                self.timer_open = true;
            }
            (_, Face::Counting { .. }) => self.timer_open = true,
        }
        self.return_to_island();
        self.refresh(gfx)
    }

    /// The wheel at (x, y): five minutes a notch while choosing the time.
    /// Whether it was the timer's.
    pub(super) fn scroll_timer(
        &mut self,
        gfx: &Gfx,
        (x, y): (f32, f32),
        delta: i16,
    ) -> Result<bool> {
        if self.timer_face() != Face::Setting || !self.on_timer(x, y) {
            return Ok(false);
        }
        let notches = wheel_percent(&mut self.timer.wheel, delta, 1);
        for _ in 0..notches.abs() {
            self.step_timer(gfx, notches > 0)?;
        }
        Ok(true)
    }

    /// Five minutes more or less. Only the number changes, in place.
    fn step_timer(&mut self, gfx: &Gfx, more: bool) -> Result<()> {
        let stepped = work_timer::change(|timer| timer.step(more));
        let (Some(look), Some(shown)) = (&self.look, &mut self.timer.shown) else {
            return Ok(());
        };
        let minutes = work_timer::get().minutes();
        dim_signs(&shown.pieces, minutes)?;
        let short = !shown
            .strip
            .pieces
            .iter()
            .any(|piece| piece.key == Key::Unit);
        let place = shown.strip.pieces.iter().find(|p| p.key == Key::Number);
        let drawn = shown.pieces.iter_mut().find(|p| p.key == Key::Number);
        let (true, Some(place), Some(drawn)) = (stepped, place, drawn) else {
            return Ok(());
        };
        let painter = Painter {
            gfx,
            scale: look.scale,
            height: drawn.place.Size()?.Y,
            paint: Paint::new(look),
            short,
            paused: false,
            minutes,
        };
        let new = painter.number(place.width)?;
        let layers = drawn.place.Children()?;
        // One still rolling away goes at once.
        layers.RemoveAll()?;
        let old = std::mem::replace(&mut drawn.content, new.clone());
        layers.InsertAtTop(&new)?;
        if !system::animations_enabled() {
            return Ok(());
        }
        layers.InsertAtTop(&old)?;
        let by = painter.px(ROLL) * if more { 1.0 } else { -1.0 };
        let c = &gfx.compositor;
        let home = new.Offset()?.Y;
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.8), Vector2::new(0.2, 1.0))?;
        for (number, from, to, seen) in [
            (&new, home + by, home, (0.0, 1.0)),
            (&old, home, home - by, (1.0, 0.0)),
        ] {
            let roll = c.CreateScalarKeyFrameAnimation()?;
            roll.SetDuration(duration_ms(ROLL_MS))?;
            roll.InsertKeyFrame(0.0, from)?;
            roll.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
            number.StartAnimation(h!("Offset.Y"), &roll)?;
            let fade = keyframes(c, ROLL_MS, &[(0.0, seen.0), (0.6, seen.1), (1.0, seen.1)])?;
            number.StartAnimation(h!("Opacity"), &fade)?;
        }
        Ok(())
    }

    /// A button gives under a press, as on iOS.
    fn bump_timer(&self, c: &Compositor, key: Key) -> Result<()> {
        let Some(shown) = &self.timer.shown else {
            return Ok(());
        };
        let Some(piece) = shown.pieces.iter().find(|piece| piece.key == key) else {
            return Ok(());
        };
        if !system::animations_enabled() {
            return Ok(());
        }
        const STEPS: u32 = 24;
        let linear = c.CreateLinearEasingFunction()?;
        let bump = c.CreateVector3KeyFrameAnimation()?;
        bump.SetDuration(duration_ms(PRESS_MS))?;
        for step in 0..=STEPS {
            let at = step as f32 / STEPS as f32;
            let size = if step == STEPS {
                1.0
            } else {
                0.8 + 0.2 * spring(at * PRESS_MS as f32 / 1000.0, 0.55, 20.0)
            };
            bump.InsertKeyFrameWithEasingFunction(at, Vector3::new(size, size, 1.0), &linear)?;
        }
        piece.place.StartAnimation(h!("Scale"), &bump)?;
        Ok(())
    }

    /// Shuts the open capsule: a started timer goes on.
    pub(super) fn close_timer(&mut self, gfx: &Gfx) -> Result<()> {
        if std::mem::take(&mut self.timer_open) {
            self.return_to_island();
            self.refresh(gfx)?;
        }
        Ok(())
    }

    /// Whether (x, y) is on the open capsule.
    pub(super) fn on_timer(&self, x: f32, y: f32) -> bool {
        x >= self.timer.span.left
            && x < self.timer.span.right
            && y >= 0.0
            && y < (self.bounds.bottom - self.bounds.top) as f32
    }

    /// The time left has changed: writes it where it is, on every bar, or
    /// draws the bars again if they have something else to show.
    pub fn timer_tick(&mut self, gfx: &Gfx) -> Result<()> {
        let changed = std::iter::once(&*self).chain(&self.mirrors).any(|bar| {
            bar.look
                .as_ref()
                .is_some_and(|look| look.timer != bar.timer_face())
        });
        if changed {
            self.refresh(gfx)?;
        }
        self.write_time(gfx)?;
        self.mirrors
            .iter_mut()
            .try_for_each(|bar| bar.write_time(gfx))
    }

    pub(super) fn write_time(&mut self, gfx: &Gfx) -> Result<()> {
        if !self.shown() {
            return Ok(()); // Written when the bar shows again.
        }
        let (Some(time), Some(shown)) = (
            work_timer::get().shown(Instant::now()),
            &mut self.timer.shown,
        ) else {
            return Ok(());
        };
        if shown.time == time {
            return Ok(());
        }
        let Some(piece) = shown.pieces.iter().find(|piece| piece.key == Key::Time) else {
            return Ok(());
        };
        let label = gfx.counting_brush(&time, shown.scale, FONT)?;
        piece
            .content
            .Brush()?
            .cast::<windows::UI::Composition::CompositionMaskBrush>()?
            .SetMask(&label.brush)?;
        shown.time = time;
        Ok(())
    }
}

#[cfg(test)]
#[path = "timer_tests.rs"]
mod tests;
