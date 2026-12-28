//! Draws the panel: its glass, and the parts of `layout` on it. A part that
//! did not change stays as it is, so a second on the timer redraws one text.
//! All movement runs on the compositor.
use super::{
    controls::{Control, Controls},
    controls_layout,
    face::{Face, Page},
    field::{Field, stops},
    layout::{
        AFTER, Align, Button, CUT, Fill, InRow, Key, Label, Layout, Part, Piece, RADIUS, SHELVES,
        TAB_BAR, TAB_NAME, TAB_SIGN, TILE, TILE_RADIUS, WIDTH, When, Words, contains, lay_out,
        row_of,
    },
    live::{self, Live, Outlines},
    tile::{Counts, Hit},
};
use crate::{
    appearance::Look,
    gfx::{
        Gfx,
        control_center::{Block, DOT_ROOM, PanelSymbol},
    },
    scene::Theme,
};
use anyhow::Result;
use muelle_core::layout::Rect;
use std::time::{Duration, Instant};
use windows::{
    Foundation::TimeSpan,
    UI::{
        Color,
        Composition::{
            AnimationIterationBehavior, CompositionAnimation, CompositionBrush,
            CompositionColorBrush, CompositionColorSpace, CompositionObject,
            CompositionSurfaceBrush, Compositor, ContainerVisual, ShapeVisual, SpriteVisual,
            Visual, VisualCollection,
        },
    },
    Win32::UI::WindowsAndMessaging::GetCaretBlinkTime,
    core::{HSTRING, Interface, h},
};
use windows_numerics::{Vector2, Vector3};

/// Room for the shadow around the panel, in logical pixels: at the sides and
/// under it. Above it is the gap to the menu bar.
pub const SIDE: f32 = 36.0;
pub const BELOW: f32 = 46.0;
pub const GAP: f32 = 6.0;

pub const CLOSE_MS: u64 = 220;
const OPEN_MS: u64 = 460;
/// How small it starts out, at its icon.
const FROM: (f32, f32) = (0.55, 0.2);
/// Inside the text field, before and after the text.
const FIELD_PAD: f32 = 10.0;
const FIELD_SIZE: f32 = 13.0;

/// The panel's colours on dark or on light glass.
#[derive(Clone, Copy)]
pub struct Palette {
    is_light: bool,
    ink: Color,
    soft: Color,
    tile: Color,
    lit: Color,
    brightest: Color,
    pub track: Color,
    edge: Color,
    /// Over the tile: the outer shelves, and the one between them.
    outer: Color,
    middle: Color,
    /// A cut: its dark upper line, and the light on the lower one.
    groove: Color,
    ridge: Color,
    selection: Color,
    red: Color,
}

const GREEN: Color = color(48, 209, 88, 255);
const ON_GREEN: Color = color(4, 36, 13, 255);
const ON_DOT: Color = color(11, 98, 36, 255);
pub const ORANGE: Color = color(255, 159, 10, 255);
const ON_ORANGE: Color = color(31, 19, 0, 255);
const BLUE: Color = color(10, 132, 255, 255);
const WHITE: Color = color(255, 255, 255, 255);

const fn color(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

impl Palette {
    fn new(light: bool) -> Self {
        let selection = color(10, 132, 255, 150);
        if light {
            Self {
                is_light: true,
                ink: color(23, 23, 26, 255),
                soft: color(20, 20, 24, 168),
                tile: color(255, 255, 255, 128),
                lit: color(255, 255, 255, 184),
                brightest: color(255, 255, 255, 230),
                track: color(0, 0, 0, 33),
                edge: color(255, 255, 255, 178),
                outer: color(0, 0, 0, 34),
                middle: color(255, 255, 255, 38),
                groove: color(0, 0, 0, 44),
                ridge: color(255, 255, 255, 150),
                selection,
                red: color(215, 0, 21, 255),
            }
        } else {
            Self {
                is_light: false,
                ink: color(255, 255, 255, 255),
                soft: color(255, 255, 255, 168),
                tile: color(255, 255, 255, 33),
                lit: color(255, 255, 255, 51),
                brightest: color(255, 255, 255, 77),
                track: color(255, 255, 255, 41),
                edge: color(255, 255, 255, 56),
                outer: color(0, 0, 0, 72),
                middle: color(255, 255, 255, 13),
                groove: color(0, 0, 0, 107),
                ridge: color(255, 255, 255, 43),
                selection,
                red: color(255, 69, 58, 255),
            }
        }
    }

    /// A tab at rest.
    fn tab(&self, chosen: bool) -> Color {
        if chosen { self.ink } else { self.soft }
    }

    /// A fill at rest and under the pointer.
    fn fill(&self, fill: Fill) -> (Color, Color) {
        match fill {
            Fill::Clear => (Color { A: 0, ..self.tile }, self.tile),
            Fill::Button => (self.tile, self.lit),
            Fill::Bright => (self.lit, self.brightest),
            Fill::Green => (GREEN, GREEN),
            Fill::Orange => (ORANGE, ORANGE),
            Fill::Switch(true) => (BLUE, BLUE),
            Fill::Switch(false) => (self.tile, self.lit),
        }
    }
}

/// A symbol's side, a pixel larger if it takes that to lie right in the middle
/// of something `room` pixels wide: half pixels blur it or push it aside.
fn middling(side: f32, room: f32) -> f32 {
    side + (room - side).abs() % 2.0
}

/// What is behind a button, or what a tab is drawn with, and its colours: at
/// rest and under the pointer.
type FillOf = Option<(CompositionColorBrush, Color, Color)>;

/// A part as it was drawn.
struct Built {
    part: Part,
    visual: ContainerVisual,
    fill: FillOf,
    /// On its way from another colour.
    turning: bool,
    live: Live,
    /// In logical pixels; text can be taller than its place.
    height: f32,
}

/// The line being written.
struct Line {
    rect: Rect,
    text: SpriteVisual,
    selection: SpriteVisual,
    caret: SpriteVisual,
    shown: Option<(Field, String)>,
    /// Where the caret goes at each of the text's stops, in pixels.
    places: Vec<(usize, f32)>,
    /// How far the text is pushed to the left, in pixels.
    shift: f32,
}

pub struct View {
    c: Compositor,
    /// The whole window.
    root: ContainerVisual,
    /// The panel with its shadow: what grows out of the icon.
    panel: ContainerVisual,
    /// Session Desk's tile, for it to shake, and everything on it, which
    /// ends where the tile does.
    body: ContainerVisual,
    inside: ContainerVisual,
    /// Below it: the tiles, what unfolds in one of them, and the rest.
    tiles: ContainerVisual,
    fold: ContainerVisual,
    controls: ContainerVisual,
    /// What grows with the panel, and with the tile that unfolds.
    shadow: SpriteVisual,
    glass: Outlines,
    folds: Outlines,
    /// Folded away, and all but out of sight.
    folded: Vec<(ContainerVisual, Instant)>,
    /// The tallest it may be, and how tall it is, in logical pixels.
    most: f32,
    tall: f32,
    /// What shows of the list, and the list.
    opening: ContainerVisual,
    list: ContainerVisual,
    built: Vec<Built>,
    line: Option<Line>,
    list_rect: Option<Rect>,
    scroll: f32,
    palette: Palette,
    scale: f32,
    hovered: Option<Hit>,
    pressed: Option<Hit>,
    /// What the page was about, to tell a new one from a changed one.
    about: Option<About>,
    counts: Counts,
}

#[derive(Clone, PartialEq)]
enum About {
    Card(super::tile::Id),
    Words,
    Songs(String),
    Happened,
    Notes,
    Note(String),
}

impl About {
    fn of(face: &Face) -> Self {
        let search = || {
            face.field
                .as_ref()
                .map(|(field, _)| field.text().to_owned())
        };
        match &face.page {
            Page::Card(card) => Self::Card(card.id.clone()),
            Page::Words(_) => Self::Words,
            Page::Songs(_) => Self::Songs(search().unwrap_or_default()),
            Page::Happened(_) => Self::Happened,
            Page::Notes(_) => Self::Notes,
            Page::Note { song, .. } => Self::Note(song.clone()),
        }
    }

    fn same_page(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// How a part that was not there before comes in.
#[derive(Clone, Copy, PartialEq)]
enum Enter {
    Still,
    Fade,
    Rise,
    /// Out from under the line that it unfolds from.
    Drop,
}

impl View {
    /// An empty panel, to grow out of a point `from` logical pixels along its
    /// top edge; at most `most` tall.
    pub fn new(
        gfx: &Gfx,
        look: Look,
        scale: f32,
        from: f32,
        counts: Counts,
        most: f32,
    ) -> Result<Self> {
        let c = gfx.compositor.clone();
        let palette = Palette::new(look.light);
        let px = |v: f32| (v * scale).round();
        let size = Vector2::new(px(WIDTH), px(most));
        let radius = RADIUS * scale;

        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        let panel = c.CreateContainerVisual()?;
        panel.SetSize(size)?;
        panel.SetOffset(Vector3::new(px(SIDE), px(GAP), 0.0))?;
        panel.SetCenterPoint(Vector3::new(from * scale, 0.0, 0.0))?;
        root.Children()?.InsertAtTop(&panel)?;
        let layers = panel.Children()?;

        let shadow = c.CreateDropShadow()?;
        let mask = c.CreateNineGridBrush()?;
        mask.SetSource(&gfx.rounded_mask(radius)?)?;
        mask.SetInsets(radius.ceil() + 1.0)?;
        shadow.SetMask(&mask)?;
        shadow.SetBlurRadius(30.0 * scale)?;
        shadow.SetOffset(Vector3::new(0.0, 12.0 * scale, 0.0))?;
        shadow.SetColor(color(0, 0, 0, if look.light { 82 } else { 115 }))?;
        let host = c.CreateSpriteVisual()?;
        host.SetSize(size)?;
        host.SetShadow(&shadow)?;
        layers.InsertAtTop(&host)?;
        let (pane, glass) = Theme::control_center(gfx, look, size, radius, scale)?;
        layers.InsertAtTop(&pane)?;

        let container = || -> Result<ContainerVisual> {
            let container = c.CreateContainerVisual()?;
            container.SetSize(size)?;
            layers.InsertAtTop(&container)?;
            Ok(container)
        };
        let (tiles, fold, controls) = (container()?, container()?, container()?);
        let opening_shape = c.CreateRoundedRectangleGeometry()?;
        opening_shape.SetCornerRadius(Vector2::new(TILE_RADIUS * scale, TILE_RADIUS * scale))?;
        fold.SetClip(&c.CreateGeometricClipWithGeometry(&opening_shape)?)?;

        let body = c.CreateContainerVisual()?;
        body.SetSize(size)?;
        layers.InsertAtTop(&body)?;
        // In the tile's shape, whatever is on it.
        let in_tile = || -> Result<ContainerVisual> {
            let shape = c.CreateRoundedRectangleGeometry()?;
            shape.SetOffset(Vector2::new(px(TILE.x), px(TILE.y)))?;
            shape.SetSize(Vector2::new(px(TILE.width), px(TILE.height)))?;
            shape.SetCornerRadius(Vector2::new(TILE_RADIUS * scale, TILE_RADIUS * scale))?;
            let layer = c.CreateContainerVisual()?;
            layer.SetSize(size)?;
            layer.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
            Ok(layer)
        };
        let (shelves, inside) = (in_tile()?, in_tile()?);
        let opening = c.CreateContainerVisual()?;
        opening.SetClip(&c.CreateInsetClip()?)?;
        let list = c.CreateContainerVisual()?;
        opening.Children()?.InsertAtTop(&list)?;
        let view = Self {
            c,
            root,
            panel,
            body,
            inside,
            tiles,
            fold,
            controls,
            shadow: host,
            glass,
            folds: vec![(opening_shape, 0.0)],
            folded: Vec::new(),
            most,
            tall: 0.0,
            opening,
            list,
            built: Vec::new(),
            line: None,
            list_rect: None,
            scroll: 0.0,
            palette,
            scale,
            hovered: None,
            pressed: None,
            about: None,
            counts,
        };
        let (back, _, _) = view.rounded(TILE, TILE_RADIUS, palette.tile, Some(palette.edge))?;
        let layers = view.body.Children()?;
        layers.InsertAtTop(&shelves)?;
        layers.InsertAtTop(&back)?;
        layers.InsertAtTop(&view.inside)?;
        for (at, shelf) in SHELVES.into_iter().enumerate() {
            let shade = if at == 1 {
                palette.middle
            } else {
                palette.outer
            };
            view.band(&shelves, shade, px(shelf.y), px(shelf.y + shelf.height))?;
            if at > 0 {
                let (top, line) = (px(shelf.y - CUT), px(1.0).max(1.0));
                view.band(&view.inside, palette.groove, top, top + line)?;
                view.band(&view.inside, palette.ridge, top + line, px(shelf.y))?;
            }
        }
        Ok(view)
    }

    pub fn root(&self) -> &ContainerVisual {
        &self.root
    }

    fn px(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }

    /// Colours the tile from `top` to `bottom`, in pixels.
    fn band(&self, on: &ContainerVisual, ink: Color, top: f32, bottom: f32) -> Result<()> {
        let band = self.c.CreateSpriteVisual()?;
        band.SetBrush(&self.c.CreateColorBrushWithColor(ink)?)?;
        band.SetSize(Vector2::new(self.px(TILE.width), bottom - top))?;
        band.SetOffset(Vector3::new(self.px(TILE.x), top, 0.0))?;
        on.Children()?.InsertAtTop(&band)?;
        Ok(())
    }

    /// From a point in the window to one on the panel.
    pub fn on_panel(&self, x: f32, y: f32) -> (f32, f32) {
        (
            (x - self.px(SIDE)) / self.scale,
            (y - self.px(GAP)) / self.scale,
        )
    }

    /// How tall the panel is, in logical pixels.
    pub fn tall(&self) -> f32 {
        self.tall
    }

    /// How tall a window it takes, in pixels.
    pub fn room(&self) -> i32 {
        (self.px(GAP) + self.px(self.tall) + self.px(BELOW)) as i32
    }

    /// Draws what changed since the last face.
    pub fn show(
        &mut self,
        gfx: &Gfx,
        face: &Face,
        controls: &Controls,
        words: &Words<'_>,
        counts: Counts,
    ) -> Result<()> {
        let scale = self.scale;
        let measure = |text: &str, size: f32, bold: bool| {
            gfx.text_width(text, size * scale, bold)
                .map_or(0.0, |width| width / scale)
        };
        let Layout { mut parts, list } = lay_out(face, words, &measure);
        let (below, tall) = controls_layout::lay_out(controls, words, &measure, self.most);
        parts.extend(below);
        let first = self.about.is_none();
        self.grow(tall, first)?;
        self.sweep()?;
        let about = About::of(face);
        let enter = match &self.about {
            None => Enter::Still,
            Some(old) if *old == about => Enter::Still,
            Some(old) if old.same_page(&about) && !matches!(about, About::Songs(_)) => Enter::Rise,
            Some(old) if old.same_page(&about) => Enter::Still,
            Some(_) => Enter::Fade,
        };
        if self.about.as_ref() != Some(&about) {
            self.scroll = 0.0;
        }
        self.about = Some(about);
        self.place_list(list)?;

        let mut old = std::mem::take(&mut self.built);
        for part in parts {
            let before = old.iter().position(|built| built.part.key == part.key);
            let before = before.map(|at| old.swap_remove(at));
            let enter = match &before {
                _ if !is_control(part.key) => enter,
                None if !first && part.folded => Enter::Drop,
                None if !first => Enter::Fade,
                _ => Enter::Still,
            };
            let built = match before {
                Some(mut built) if self.update(&built, &part)? => {
                    if let (Piece::Tab { chosen, .. }, Some((_, rest, _))) =
                        (&part.piece, &mut built.fill)
                    {
                        let ink = self.palette.tab(*chosen);
                        built.turning = *rest != ink;
                        *rest = ink;
                    }
                    Built { part, ..built }
                }
                Some(built) => {
                    self.forget(&built)?;
                    let switched = matches!(
                        &part.piece,
                        Piece::Button(Button {
                            fill: Fill::Switch(_),
                            ..
                        })
                    );
                    let mut new = self.build(gfx, part, enter)?;
                    if let (true, Some((_, was, _)), Some((brush, ..))) =
                        (switched, &built.fill, &new.fill)
                    {
                        brush.SetColor(*was)?;
                        new.turning = true;
                    }
                    new
                }
                None => self.build(gfx, part, enter)?,
            };
            self.built.push(built);
        }
        for gone in old {
            if gone.part.folded {
                live::vanish(&self.c, &gone.visual)?;
                self.folded.push((gone.visual, Instant::now()));
            } else {
                self.forget(&gone)?;
            }
        }
        if !self.built.iter().any(|built| built.part.key == Key::Line) {
            self.line = None;
        }
        self.write(gfx, face)?;
        self.scroll_to(self.scroll, false)?;
        let before = std::mem::replace(&mut self.counts, counts);
        if counts.refused != before.refused {
            self.shake()?;
        } else if counts.added != before.added {
            for built in &self.built {
                if let Live::Dot { .. } = &built.live {
                    live::swell(&self.c, &built.visual)?;
                }
            }
        }
        self.light_up(false)
    }

    fn place_list(&mut self, list: Option<Rect>) -> Result<()> {
        if self.list_rect == list {
            return Ok(());
        }
        let layers = self.inside.Children()?;
        if self.list_rect.is_some() {
            layers.Remove(&self.opening)?;
        }
        if let Some(rect) = list {
            let offset = Vector3::new(self.px(rect.x), self.px(rect.y), 0.0);
            self.opening.SetOffset(offset)?;
            let size = Vector2::new(self.px(rect.width), self.px(rect.height));
            self.opening.SetSize(size)?;
            layers.InsertAtTop(&self.opening)?;
        }
        self.list_rect = list;
        Ok(())
    }

    fn offset(&self, part: &Part) -> Vector3 {
        let (mut x, mut y) = (self.px(part.rect.x), self.px(part.rect.y));
        if let (true, Some(list)) = (part.listed, self.list_rect) {
            (x, y) = (x - self.px(list.x), y - self.px(list.y));
        }
        Vector3::new(x, y, 0.0)
    }

    fn move_to(&self, built: &Built, part: &Part) -> Result<()> {
        if (built.part.rect.x, built.part.rect.y) == (part.rect.x, part.rect.y) {
            return Ok(());
        }
        let to = self.offset(part);
        if is_control(part.key) && built.part.rect.x == part.rect.x {
            let motion = live::unfolding(&self.c, to.Y)?;
            return start(&built.visual, h!("Offset.Y"), &motion);
        }
        built.visual.SetOffset(to)?;
        Ok(())
    }

    /// Makes the panel so tall, all of it as one.
    fn grow(&mut self, tall: f32, first: bool) -> Result<()> {
        if self.tall == tall {
            return Ok(());
        }
        self.tall = tall;
        let to = self.px(tall);
        live::grow(&self.c, &self.glass, to, !first)?;
        if first {
            let width = self.shadow.Size()?.X;
            self.shadow.SetSize(Vector2::new(width, to))?;
            Ok(())
        } else {
            let motion = live::unfolding(&self.c, to)?;
            start(&self.shadow, h!("Size.Y"), &motion)
        }
    }

    /// Takes away what has faded.
    fn sweep(&mut self) -> Result<()> {
        let fold = self.fold.Children()?;
        let mut done = Ok(());
        self.folded.retain(|(visual, since)| {
            let there = since.elapsed() < Duration::from_millis(150);
            if !there && done.is_ok() {
                done = fold.Remove(visual);
            }
            there
        });
        Ok(done?)
    }

    /// Whether a part could be brought up to date as it is.
    fn update(&self, built: &Built, part: &Part) -> Result<bool> {
        let (c, old) = (&self.c, &built.part);
        let size = |part: &Part| (part.rect.width, part.rect.height);
        let alike = size(old) == size(part)
            && (old.listed, old.when, old.old) == (part.listed, part.when, part.old);
        match (&built.live, &old.piece, &part.piece) {
            _ if alike && old.piece == part.piece => {}
            (
                Live::Tab { bar, .. },
                Piece::Tab { name: was, .. },
                Piece::Tab { name, chosen, .. },
            ) if alike && was == name => live::turn(c, bar, live::bar(*chosen), 200)?,
            (Live::Dot { lit, dark }, _, Piece::Dot { on }) if alike => {
                live::light(c, (lit, dark), *on)?;
            }
            (Live::Tile(outlines), Piece::Tile(_), Piece::Tile(_))
                if old.rect.width == part.rect.width =>
            {
                let tall = self.px(part.rect.height);
                live::grow(c, outlines, tall, true)?;
                if part.key == Key::Tile(controls_layout::FOLDS) {
                    live::grow(c, &self.folds, tall, true)?;
                }
            }
            (Live::Ring { arc, outline }, _, Piece::Ring { part, faint }) if alike => {
                live::turn_ring(c, (arc, outline), *part, *faint, true)?;
            }
            (
                Live::Slider { fill, width },
                Piece::Slider {
                    percent: was,
                    quiet: still,
                },
                Piece::Slider { percent, quiet },
            ) if alike => {
                if was != percent {
                    live::fill_slider(c, fill, *width, *percent, true)?;
                }
                if still != quiet {
                    live::quieten(c, &built.visual, *quiet)?;
                }
            }
            (Live::Sign(sign), Piece::Button(was), Piece::Button(now))
                if alike
                    && *now
                        == (Button {
                            turned: now.turned,
                            ..was.clone()
                        }) =>
            {
                live::turn_over(c, sign, now.turned, true)?;
            }
            _ => return Ok(false),
        }
        self.move_to(built, part)?;
        Ok(true)
    }

    /// Follows the pointer: drawn at once, and taken as shown.
    pub fn drag(&mut self, slider: Control, to: u8) -> Result<()> {
        let hit = Some(Hit::Control(slider));
        for built in &mut self.built {
            if let (true, Live::Slider { fill, width }, Piece::Slider { percent, .. }) =
                (built.part.hit == hit, &built.live, &mut built.part.piece)
            {
                live::fill_slider(&self.c, fill, *width, to, false)?;
                *percent = to;
            }
        }
        Ok(())
    }

    /// How far along a slider a point on the panel is.
    pub fn percent_at(&self, slider: Control, x: f32) -> Option<u8> {
        let hit = Some(Hit::Control(slider));
        let built = self.built.iter().find(|built| built.part.hit == hit)?;
        let rect = built.part.rect;
        Some((((x - rect.x) / rect.width).clamp(0.0, 1.0) * 100.0).round() as u8)
    }

    fn forget(&self, built: &Built) -> Result<()> {
        if let Ok(parent) = built.visual.Parent() {
            parent.Children()?.Remove(&built.visual)?;
        }
        Ok(())
    }

    fn build(&mut self, gfx: &Gfx, part: Part, enter: Enter) -> Result<Built> {
        let visual = self.c.CreateContainerVisual()?;
        let size = Vector2::new(self.px(part.rect.width), self.px(part.rect.height));
        visual.SetSize(size)?;
        visual.SetCenterPoint(Vector3::new(size.X / 2.0, size.Y / 2.0, 0.0))?;
        visual.SetOffset(self.offset(&part))?;
        let layers = visual.Children()?;
        let (mut fill, mut live, mut height) = (None, Live::Nothing, part.rect.height);
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            ..part.rect
        };
        match &part.piece {
            Piece::Cover(cover) => {
                let brush = gfx.song_cover(&cover.initials, cover.shade, size.X, self.scale)?;
                layers.InsertAtTop(&self.sprite(&brush, size)?)?;
            }
            Piece::Tab {
                symbol,
                name,
                chosen,
            } => (fill, live) = self.tab(gfx, &layers, (*symbol, name, *chosen), size)?,
            Piece::Dot { on } => {
                (fill, live) = self.dot(gfx, &layers, *on, size.X)?;
            }
            Piece::Track => {
                let (track, _, _) = self.rounded(whole, 9.0, self.palette.track, None)?;
                layers.InsertAtTop(&track)?;
            }
            Piece::Label(label) => height = self.label(gfx, &layers, label, &part)?,
            Piece::Button(button) => (fill, live) = self.button(gfx, &layers, button, &part)?,
            Piece::Tile(radius) => {
                let edge = Some(self.palette.edge);
                let (back, _, outlines) = self.rounded(whole, *radius, self.palette.tile, edge)?;
                // As tall as it may ever get: only its outlines grow.
                back.SetSize(Vector2::new(size.X, self.px(self.most)))?;
                layers.InsertAtTop(&back)?;
                if part.key == Key::Tile(controls_layout::FOLDS) {
                    for (outline, _) in &self.folds {
                        let at = self.offset(&part);
                        outline.SetOffset(Vector2::new(at.X, at.Y))?;
                        outline.SetSize(size)?;
                    }
                }
                live = Live::Tile(outlines);
            }
            Piece::Ring { part, faint } => {
                let line = 5.0 * self.scale;
                let (track, arc, outline) = live::ring(&self.c, &self.palette, size.X, line)?;
                layers.InsertAtTop(&track)?;
                layers.InsertAtTop(&arc)?;
                live::turn_ring(&self.c, (&arc, &outline), *part, *faint, false)?;
                live = Live::Ring { arc, outline };
            }
            Piece::Slider { percent, quiet } => {
                let inside = self.c.CreateContainerVisual()?;
                inside.SetSize(size)?;
                let outline = self.c.CreateRoundedRectangleGeometry()?;
                outline.SetSize(size)?;
                outline.SetCornerRadius(Vector2::new(size.Y / 2.0, size.Y / 2.0))?;
                inside.SetClip(&self.c.CreateGeometricClipWithGeometry(&outline)?)?;
                let track = self.c.CreateSpriteVisual()?;
                track.SetSize(size)?;
                track.SetBrush(&self.c.CreateColorBrushWithColor(self.palette.track)?)?;
                let fill = self.c.CreateSpriteVisual()?;
                fill.SetSize(size)?;
                fill.SetBrush(&self.c.CreateColorBrushWithColor(WHITE)?)?;
                inside.Children()?.InsertAtTop(&track)?;
                inside.Children()?.InsertAtTop(&fill)?;
                layers.InsertAtTop(&inside)?;
                live::fill_slider(&self.c, &fill, size.X, *percent, false)?;
                visual.SetOpacity(if *quiet { 0.4 } else { 1.0 })?;
                live = Live::Slider {
                    fill,
                    width: size.X,
                };
            }
            Piece::Icon(Some(icon)) => {
                let brush = gfx.icon_brush(icon, size.X as u32)?;
                layers.InsertAtTop(&self.sprite(&brush, size)?)?;
            }
            Piece::Icon(None) => {
                let (place, _, _) = self.rounded(whole, 6.0, self.palette.track, None)?;
                layers.InsertAtTop(&place)?;
            }
            Piece::Line => {
                let (track, _, _) = self.rounded(whole, 9.0, self.palette.track, None)?;
                layers.InsertAtTop(&track)?;
                self.line = Some(self.empty_line(&visual, part.rect)?);
            }
        }
        if part.old {
            visual.SetOpacity(0.45)?;
        }
        if matches!(part.when, When::Over(_)) {
            visual.SetOpacity(0.0)?;
        }
        let parent = match part.key {
            _ if part.listed => &self.list,
            Key::Tile(_) => &self.tiles,
            _ if part.folded => &self.fold,
            key if is_control(key) => &self.controls,
            _ => &self.inside,
        };
        parent.Children()?.InsertAtTop(&visual)?;
        self.enter(&visual, &part, enter)?;
        Ok(Built {
            part,
            visual,
            fill,
            turning: false,
            live,
            height,
        })
    }

    fn enter(&self, visual: &ContainerVisual, part: &Part, enter: Enter) -> Result<()> {
        let still = matches!(
            part.key,
            Key::Tab(_) | Key::Line | Key::Add | Key::AddCover | Key::Track | Key::Closed
        ) || part.when != When::Always;
        let content = matches!(
            part.key,
            Key::Cover | Key::Song | Key::About | Key::Place | Key::Title
        );
        let to = if part.old { 0.45 } else { 1.0 };
        match enter {
            _ if still => {}
            Enter::Still => {}
            Enter::Rise if !content => {}
            Enter::Rise => {
                fade(&self.c, visual, 0.0, to, 200)?;
                let end = self.offset(part);
                let gone = self.px(10.0);
                let rise = sampled(&self.c, 400, |t| {
                    end.Y + gone * (1.0 - spring(t, 0.68, 17.0))
                })?;
                start(visual, h!("Offset.Y"), &rise)?;
            }
            Enter::Drop => {
                let to = match part.piece {
                    Piece::Slider { quiet: true, .. } => 0.4,
                    _ => to,
                };
                fade(&self.c, visual, 0.0, to, 220)?;
                let end = self.offset(part);
                visual.SetOffset(Vector3::new(end.X, end.Y - self.px(8.0), 0.0))?;
                let drop = live::unfolding(&self.c, end.Y)?;
                start(visual, h!("Offset.Y"), &drop)?;
            }
            Enter::Fade => fade(&self.c, visual, 0.0, to, 180)?,
        }
        Ok(())
    }

    fn label(
        &self,
        gfx: &Gfx,
        layers: &VisualCollection,
        label: &Label,
        part: &Part,
    ) -> Result<f32> {
        if label.text.is_empty() {
            return Ok(part.rect.height);
        }
        let block = Block {
            text: &label.text,
            size: label.size,
            bold: label.bold,
            struck: label.struck,
            width: part.rect.width,
            lines: label.lines,
        };
        let text = if label.even {
            gfx.counting_brush(&label.text, self.scale, label.size)?
        } else {
            gfx.text_block(block, self.scale)?
        };
        let ink = if label.soft {
            self.palette.soft
        } else {
            self.palette.ink
        };
        let sprite = self.tinted(&text.brush, ink, (text.width, text.height))?;
        let (width, height) = (self.px(part.rect.width), self.px(part.rect.height));
        let x = match label.align {
            Align::Start => 0.0,
            Align::Middle => ((width - text.width) / 2.0).round(),
            Align::End => width - text.width,
        };
        // A place without a height takes the text's.
        let y = if part.rect.height > 0.0 {
            ((height - text.height) / 2.0).round()
        } else {
            0.0
        };
        sprite.SetOffset(Vector3::new(x, y, 0.0))?;
        layers.InsertAtTop(&sprite)?;
        Ok(part.rect.height.max(text.height / self.scale))
    }

    /// A symbol with its name under it, and a bar that is lit for the chosen
    /// one. All of it lights up under the pointer.
    fn tab(
        &self,
        gfx: &Gfx,
        layers: &VisualCollection,
        (symbol, name, chosen): (PanelSymbol, &str, bool),
        size: Vector2,
    ) -> Result<(FillOf, Live)> {
        let c = &self.c;
        let rest = self.palette.tab(chosen);
        let ink = c.CreateColorBrushWithColor(rest)?;
        let place = |(width, height): (f32, f32), y: f32| -> Result<SpriteVisual> {
            let sprite = c.CreateSpriteVisual()?;
            sprite.SetSize(Vector2::new(width, height))?;
            let x = ((size.X - width) / 2.0).round();
            sprite.SetOffset(Vector3::new(x, y, 0.0))?;
            layers.InsertAtTop(&sprite)?;
            Ok(sprite)
        };
        let side = self.px(TAB_SIGN.1);
        let sign = place((side, side), self.px(TAB_SIGN.0))?;
        sign.SetBrush(&self.inked(&gfx.panel_symbol(symbol, side)?, &ink)?)?;
        sign.SetCenterPoint(Vector3::new(side / 2.0, side / 2.0, 0.0))?;
        let block = Block {
            text: name,
            size: 12.0,
            bold: true,
            struck: false,
            width: size.X / self.scale - 6.0,
            lines: 1,
        };
        let text = gfx.text_block(block, self.scale)?;
        let below = ((self.px(TAB_NAME.1) - text.height) / 2.0).round();
        let words = place((text.width, text.height), self.px(TAB_NAME.0) + below)?;
        words.SetBrush(&self.inked(&text.brush, &ink)?)?;
        let width = size.X / self.scale;
        let under = Rect {
            x: (width - TAB_BAR.width) / 2.0,
            ..TAB_BAR
        };
        let (bar, _, _) = self.rounded(under, TAB_BAR.height / 2.0, self.palette.ink, None)?;
        bar.SetOpacity(live::bar(chosen))?;
        layers.InsertAtTop(&bar)?;
        let bar = bar.cast()?;
        Ok((Some((ink, rest, self.palette.ink)), Live::Tab { sign, bar }))
    }

    /// The round light, `side` pixels across: lit or dark, one over the
    /// other, with a "+" on each.
    fn dot(
        &self,
        gfx: &Gfx,
        layers: &VisualCollection,
        on: bool,
        side: f32,
    ) -> Result<(FillOf, Live)> {
        let (c, scale, is_light) = (&self.c, self.scale, self.palette.is_light);
        let middle = side / 2.0;
        let around =
            |on: &VisualCollection, brush: &CompositionBrush, wide: f32| -> Result<Visual> {
                let sprite = c.CreateSpriteVisual()?;
                sprite.SetBrush(brush)?;
                sprite.SetSize(Vector2::new(wide, wide))?;
                let at = (middle - wide / 2.0).round();
                sprite.SetOffset(Vector3::new(at, at, 0.0))?;
                on.InsertAtTop(&sprite)?;
                Ok(sprite.cast()?)
            };
        let layer = || -> Result<(Visual, VisualCollection)> {
            let layer = c.CreateContainerVisual()?;
            layers.InsertAtTop(&layer)?;
            Ok((layer.cast()?, layer.Children()?))
        };
        let whole = side + 2.0 * self.px(DOT_ROOM);
        let sign = middling(self.px(15.0), side);
        let plus = gfx.panel_symbol(PanelSymbol::Add, sign)?;

        let (dark, on_dark) = layer()?;
        let off = gfx.dot(false, is_light, side, scale)?;
        around(&on_dark, &off.cast()?, whole)?;
        around(&on_dark, &self.ink(&plus, self.palette.soft)?, sign)?;

        let (lit, on_lit) = layer()?;
        around(
            &on_lit,
            &gfx.dot(true, is_light, side, scale)?.cast()?,
            whole,
        )?;
        around(&on_lit, &self.ink(&plus, ON_DOT)?, sign)?;
        let seen = |on: bool| if on { 1.0 } else { 0.0 };
        lit.SetOpacity(seen(on))?;
        dark.SetOpacity(seen(!on))?;

        // Lighter under the pointer.
        let clear = Color { A: 0, ..WHITE };
        let all = Rect {
            x: 0.0,
            y: 0.0,
            width: side / scale,
            height: side / scale,
        };
        let (shine, brush, _) = self.rounded(all, side, clear, None)?;
        layers.InsertAtTop(&shine)?;
        let over = Color { A: 38, ..WHITE };
        Ok((Some((brush, clear, over)), Live::Dot { lit, dark }))
    }

    fn button(
        &self,
        gfx: &Gfx,
        layers: &VisualCollection,
        button: &Button,
        part: &Part,
    ) -> Result<(FillOf, Live)> {
        let (rest, over) = self.palette.fill(button.fill);
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            ..part.rect
        };
        let edge = matches!(button.fill, Fill::Switch(_)).then_some(self.palette.edge);
        let (shape, brush, _) = self.rounded(whole, button.radius, rest, edge)?;
        layers.InsertAtTop(&shape)?;
        let fill = Some((brush, rest, over));
        let ink = match button.fill {
            Fill::Green => ON_GREEN,
            Fill::Orange => ON_ORANGE,
            Fill::Switch(true) => WHITE,
            _ if button.red => self.palette.red,
            _ if button.soft => self.palette.soft,
            _ => self.palette.ink,
        };
        let (width, height) = (self.px(part.rect.width), self.px(part.rect.height));
        let side = button.symbol.map_or(0.0, |(_, side)| self.px(side));
        let side = match button.text.is_empty() {
            true if side > 0.0 => middling(side, width),
            _ => side,
        };
        let gap = if side > 0.0 && !button.text.is_empty() {
            self.px(4.0)
        } else {
            0.0
        };
        let room = (width - side - gap) / self.scale - 8.0;
        let text = if button.text.is_empty() {
            None
        } else if button.counting {
            Some(gfx.counting_brush(&button.text, self.scale, 12.5)?)
        } else {
            let block = Block {
                text: &button.text,
                size: 12.5,
                bold: true,
                struck: false,
                width: room,
                lines: 1,
            };
            Some(gfx.text_block(block, self.scale)?)
        };
        let wide = side + gap + text.as_ref().map_or(0.0, |text| text.width);
        let x = ((width - wide) / 2.0).round();
        let mut live = Live::Nothing;
        if let Some((symbol, _)) = button.symbol {
            let brush = gfx.panel_symbol(symbol, side)?;
            let sprite = self.tinted(&brush, ink, (side, side))?;
            sprite.SetOffset(Vector3::new(x, ((height - side) / 2.0).round(), 0.0))?;
            sprite.SetCenterPoint(Vector3::new(side / 2.0, side / 2.0, 0.0))?;
            live::turn_over(&self.c, &sprite, button.turned, false)?;
            layers.InsertAtTop(&sprite)?;
            live = Live::Sign(sprite);
        }
        if let Some(text) = text {
            let sprite = self.tinted(&text.brush, ink, (text.width, text.height))?;
            let y = ((height - text.height) / 2.0).round();
            sprite.SetOffset(Vector3::new(x + side + gap, y, 0.0))?;
            layers.InsertAtTop(&sprite)?;
        }
        Ok((fill, live))
    }

    /// And its outlines, to make it grow.
    fn rounded(
        &self,
        rect: Rect,
        radius: f32,
        fill: Color,
        edge: Option<Color>,
    ) -> Result<(ShapeVisual, CompositionColorBrush, Outlines)> {
        let c = &self.c;
        let size = Vector2::new(self.px(rect.width), self.px(rect.height));
        let radius = (radius * self.scale).min(size.Y / 2.0).min(size.X / 2.0);
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(size)?;
        visual.SetOffset(Vector3::new(self.px(rect.x), self.px(rect.y), 0.0))?;
        let brush = c.CreateColorBrushWithColor(fill)?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetSize(size)?;
        shape.SetCornerRadius(Vector2::new(radius, radius))?;
        let mut outlines = vec![(shape.clone(), 0.0)];
        let shape = c.CreateSpriteShapeWithGeometry(&shape)?;
        shape.SetFillBrush(&brush)?;
        visual.Shapes()?.Append(&shape)?;
        if let Some(edge) = edge {
            // Half a pixel as macOS has it: a whole one, half as strong,
            // where there are no halves.
            let wide = (self.scale * 0.5).max(1.0);
            let faint = (self.scale * 0.5 / wide).clamp(0.5, 1.0);
            let edge = Color {
                A: (f32::from(edge.A) * faint) as u8,
                ..edge
            };
            let line = c.CreateRoundedRectangleGeometry()?;
            line.SetOffset(Vector2::new(wide / 2.0, wide / 2.0))?;
            line.SetSize(Vector2::new(size.X - wide, size.Y - wide))?;
            let corner = radius - wide / 2.0;
            line.SetCornerRadius(Vector2::new(corner, corner))?;
            outlines.push((line.clone(), wide));
            let line = c.CreateSpriteShapeWithGeometry(&line)?;
            line.SetStrokeBrush(&c.CreateColorBrushWithColor(edge)?)?;
            line.SetStrokeThickness(wide)?;
            visual.Shapes()?.Append(&line)?;
        }
        Ok((visual, brush, outlines))
    }

    fn sprite(&self, brush: &CompositionSurfaceBrush, size: Vector2) -> Result<SpriteVisual> {
        let sprite = self.c.CreateSpriteVisual()?;
        sprite.SetBrush(brush)?;
        sprite.SetSize(size)?;
        Ok(sprite)
    }

    fn tinted(
        &self,
        mask: &CompositionSurfaceBrush,
        ink: Color,
        (width, height): (f32, f32),
    ) -> Result<SpriteVisual> {
        let sprite = self.c.CreateSpriteVisual()?;
        sprite.SetBrush(&self.ink(mask, ink)?)?;
        sprite.SetSize(Vector2::new(width, height))?;
        Ok(sprite)
    }

    fn ink(&self, mask: &CompositionSurfaceBrush, ink: Color) -> Result<CompositionBrush> {
        self.inked(mask, &self.c.CreateColorBrushWithColor(ink)?)
    }

    fn inked(
        &self,
        mask: &CompositionSurfaceBrush,
        ink: &CompositionColorBrush,
    ) -> Result<CompositionBrush> {
        let brush = self.c.CreateMaskBrush()?;
        brush.SetSource(ink)?;
        brush.SetMask(mask)?;
        Ok(brush.cast()?)
    }

    fn empty_line(&self, visual: &ContainerVisual, rect: Rect) -> Result<Line> {
        let inside = self.c.CreateContainerVisual()?;
        let (pad, height) = (self.px(FIELD_PAD), self.px(rect.height));
        // A pixel more on each side, for the caret at either end.
        inside.SetOffset(Vector3::new(pad - 1.0, 0.0, 0.0))?;
        inside.SetSize(Vector2::new(self.opening_of(rect) + 3.0, height))?;
        inside.SetClip(&self.c.CreateInsetClip()?)?;
        visual.Children()?.InsertAtTop(&inside)?;
        let layers = inside.Children()?;
        let sprite = |ink: Color| -> Result<SpriteVisual> {
            let sprite = self.c.CreateSpriteVisual()?;
            sprite.SetBrush(&self.c.CreateColorBrushWithColor(ink)?)?;
            layers.InsertAtTop(&sprite)?;
            Ok(sprite)
        };
        let selection = sprite(self.palette.selection)?;
        let text = sprite(self.palette.ink)?;
        let caret = sprite(self.palette.ink)?;
        Ok(Line {
            rect,
            text,
            selection,
            caret,
            shown: None,
            places: Vec::new(),
            shift: 0.0,
        })
    }

    /// How much of the text shows at once, in pixels.
    fn opening_of(&self, rect: Rect) -> f32 {
        self.px(rect.width) - 2.0 * self.px(FIELD_PAD)
    }

    fn write(&mut self, gfx: &Gfx, face: &Face) -> Result<()> {
        let Some(mut line) = self.line.take() else {
            return Ok(());
        };
        let done = self.write_line(gfx, face, &mut line);
        self.line = Some(line);
        done
    }

    fn write_line(&self, gfx: &Gfx, face: &Face, line: &mut Line) -> Result<()> {
        let Some((field, hint)) = &face.field else {
            return Ok(());
        };
        if line
            .shown
            .as_ref()
            .is_some_and(|old| old.0 == *field && old.1 == *hint)
        {
            return Ok(());
        }
        let (scale, height) = (self.scale, self.px(line.rect.height));
        let opening = self.opening_of(line.rect);
        let at = stops(field.text());
        let places = gfx.caret_places(field.text(), FIELD_SIZE, scale, &at)?;
        line.places = at.into_iter().zip(places).collect();
        let place = |at: usize| {
            let found = line.places.iter().find(|(stop, _)| *stop == at);
            found.map_or(0.0, |(_, x)| *x)
        };
        let (caret, end) = (place(field.caret()), place(field.text().len()));
        // Moved as little as needed for the caret to be in view.
        let most = (end - opening).max(0.0);
        line.shift = line
            .shift
            .clamp((caret - opening).max(0.0), caret)
            .min(most)
            .round();
        let shift = line.shift;

        let (text, ink) = if field.is_empty() {
            (hint.as_str(), self.palette.soft)
        } else {
            (field.text(), self.palette.ink)
        };
        let brush = gfx.line_through(text, FIELD_SIZE, scale, (opening, height), shift)?;
        line.text.SetBrush(&self.ink(&brush, ink)?)?;
        line.text.SetSize(Vector2::new(opening, height))?;
        line.text.SetOffset(Vector3::new(1.0, 0.0, 0.0))?;

        let (tall, wide) = (self.px(17.0), scale.round().max(1.0));
        let top = ((height - tall) / 2.0).round();
        let chosen = field.selection();
        let (from, to) = (place(chosen.start), place(chosen.end));
        let from = (from - shift).max(0.0);
        line.selection
            .SetOffset(Vector3::new(1.0 + from.round(), top, 0.0))?;
        let width = ((to - shift).min(opening) - from).max(0.0);
        line.selection.SetSize(Vector2::new(width.round(), tall))?;
        line.caret.SetSize(Vector2::new(wide, tall))?;
        line.caret
            .SetOffset(Vector3::new((1.0 + caret - shift).round(), top, 0.0))?;
        line.caret.SetIsVisible(chosen.is_empty())?;
        self.blink(&line.caret)?;
        line.shown = Some((field.clone(), hint.clone()));
        Ok(())
    }

    /// Lit for a moment first: it has just been moved.
    fn blink(&self, caret: &SpriteVisual) -> Result<()> {
        // SAFETY: Reads one of the user's settings.
        let each = unsafe { GetCaretBlinkTime() };
        caret.StopAnimation(h!("Opacity"))?;
        caret.SetOpacity(1.0)?;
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
        start(caret, h!("Opacity"), &blink.cast()?)
    }

    /// The place in the text nearest to a point on the panel.
    pub fn text_at(&self, x: f32) -> Option<usize> {
        let line = self.line.as_ref()?;
        if line.shown.as_ref()?.0.is_empty() {
            return Some(0);
        }
        let x = (x - line.rect.x - FIELD_PAD) * self.scale + line.shift;
        let near = |place: &&(usize, f32)| ((place.1 - x).abs() * 16.0) as i64;
        line.places.iter().min_by_key(near).map(|(at, _)| *at)
    }

    /// What is at a point on the panel.
    pub fn hit(&self, point: (f32, f32)) -> Option<Hit> {
        let under = (point.0, point.1 + self.scroll);
        let in_list = self.list_rect.is_some_and(|list| contains(list, point));
        self.built.iter().rev().find_map(|built| {
            let part = &built.part;
            let on = if part.listed {
                in_list && contains(part.rect, under)
            } else {
                contains(part.rect, point)
            };
            part.hit.filter(|_| on)
        })
    }

    /// Where the part for `hit` is in the window, in pixels.
    #[cfg(test)]
    pub fn middle_of(&self, hit: Hit) -> Option<(f32, f32)> {
        let part = self.built.iter().find(|one| one.part.hit == Some(hit))?;
        let rect = part.part.rect;
        let (x, y) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        Some((
            x * self.scale + self.px(SIDE),
            y * self.scale + self.px(GAP),
        ))
    }

    pub fn hover(&mut self, hit: Option<Hit>) -> Result<()> {
        if self.hovered == hit {
            return Ok(());
        }
        self.hovered = hit;
        self.light_up(true)
    }

    /// Colours every button for where the pointer is.
    fn light_up(&mut self, slowly: bool) -> Result<()> {
        let hovered = self.hovered;
        for built in &mut self.built {
            let ms = if slowly || std::mem::take(&mut built.turning) {
                160
            } else {
                0
            };
            if let Some((brush, rest, over)) = &built.fill {
                let to = if is_lit(built.part.hit, hovered) {
                    *over
                } else {
                    *rest
                };
                if ms == 0 {
                    brush.StopAnimation(h!("Color"))?;
                    brush.SetColor(to)?;
                } else {
                    let turn = self.c.CreateColorKeyFrameAnimation()?;
                    // Straight there: the usual way goes round by other hues.
                    turn.SetInterpolationColorSpace(CompositionColorSpace::Rgb)?;
                    turn.SetDuration(span(ms))?;
                    turn.InsertKeyFrame(1.0, to)?;
                    start(brush, h!("Color"), &turn.cast()?)?;
                }
            }
            let shown = match built.part.when {
                When::Always => continue,
                When::Over(row) => row_of(hovered) == Some(row),
                When::NotOver(row) => row_of(hovered) != Some(row),
            };
            let turn = self.c.CreateScalarKeyFrameAnimation()?;
            turn.SetDuration(span(ms.max(1)))?;
            turn.InsertKeyFrame(1.0, if shown { 1.0 } else { 0.0 })?;
            start(&built.visual, h!("Opacity"), &turn.cast()?)?;
        }
        Ok(())
    }

    /// Pushes a button in, and lets the one before it back out.
    pub fn press(&mut self, hit: Option<Hit>) -> Result<()> {
        let old = std::mem::replace(&mut self.pressed, hit);
        if old == hit {
            return Ok(());
        }
        for built in &self.built {
            let part = &built.part;
            let sinks = match (&part.piece, part.key) {
                (_, Key::Row(_, InRow::Back) | Key::On(Control::Output(_))) => false,
                (piece, _) => matches!(
                    piece,
                    Piece::Tab { .. }
                        | Piece::Dot { .. }
                        | Piece::Button(_)
                        | Piece::Cover(_)
                        | Piece::Ring { .. }
                        | Piece::Slider { .. }
                ),
            };
            if part.hit.is_none() || !sinks {
                continue;
            }
            let small = match part.piece {
                // It swells instead, as on iOS.
                Piece::Slider { .. } => 1.025,
                Piece::Tab { .. } => 0.86,
                _ if matches!(part.key, Key::On(_)) && part.rect.width == part.rect.height => {
                    if part.rect.width > 60.0 {
                        0.94
                    } else {
                        0.88
                    }
                }
                _ if part.rect.width > 40.0 => 0.95,
                _ => 0.88,
            };
            let press = if part.hit == hit {
                let press = self.c.CreateVector3KeyFrameAnimation()?;
                press.SetDuration(span(90))?;
                press.InsertKeyFrame(1.0, Vector3::new(small, small, 1.0))?;
                press.cast::<CompositionAnimation>()?
            } else if part.hit == old {
                let from = small;
                scaled(&self.c, 320, |t| {
                    let to = from + (1.0 - from) * spring(t, 0.6, 20.0);
                    (to, to)
                })?
            } else {
                continue;
            };
            match &built.live {
                Live::Tab { sign, .. } => start(sign, h!("Scale"), &press)?,
                _ => start(&built.visual, h!("Scale"), &press)?,
            }
        }
        Ok(())
    }

    /// Scrolls the list by so many logical pixels; whether there was one.
    pub fn scroll(&mut self, by: f32) -> Result<bool> {
        let before = self.scroll;
        self.scroll_to(before + by, true)?;
        Ok(self.scroll != before)
    }

    fn scroll_to(&mut self, to: f32, slowly: bool) -> Result<()> {
        let Some(list) = self.list_rect else {
            self.scroll = 0.0;
            return Ok(());
        };
        let listed = self.built.iter().filter(|built| built.part.listed);
        let end = listed
            .map(|built| built.part.rect.y + built.height)
            .fold(0.0, f32::max);
        let most = (end + AFTER - list.y - list.height).max(0.0);
        self.scroll = to.clamp(0.0, most);
        let to = -self.px(self.scroll);
        if slowly {
            let c = &self.c;
            let ease =
                c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.7), Vector2::new(0.2, 1.0))?;
            let glide = c.CreateScalarKeyFrameAnimation()?;
            glide.SetDuration(span(200))?;
            glide.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
            start(&self.list, h!("Offset.Y"), &glide.cast()?)
        } else {
            let list: CompositionObject = self.list.cast()?;
            list.StopAnimation(h!("Offset.Y"))?;
            self.list.SetOffset(Vector3::new(0.0, to, 0.0))?;
            Ok(())
        }
    }

    /// Something was not done: a shake of the head.
    fn shake(&self) -> Result<()> {
        let c = &self.c;
        let linear = c.CreateLinearEasingFunction()?;
        let shake = c.CreateScalarKeyFrameAnimation()?;
        shake.SetDuration(span(380))?;
        let far = [0.0, -7.0, 6.0, -4.0, 2.0, 0.0];
        for (at, x) in far.into_iter().enumerate() {
            let at = at as f32 / (far.len() - 1) as f32;
            shake.InsertKeyFrameWithEasingFunction(at, x * self.scale, &linear)?;
        }
        start(&self.body, h!("Offset.X"), &shake.cast()?)
    }

    /// Grows out of the icon.
    pub fn open(&self) -> Result<()> {
        let grow = scaled(&self.c, OPEN_MS, |t| {
            let gone = spring(t, 0.68, 15.0);
            let from = |from: f32| from + (1.0 - from) * gone;
            (from(FROM.0), from(FROM.1))
        })?;
        start(&self.panel, h!("Scale"), &grow)?;
        fade(&self.c, &self.panel, 0.0, 1.0, 160)
    }

    /// Back into it, from however large it is, for `CLOSE_MS`.
    pub fn close(&self) -> Result<()> {
        let c = &self.c;
        let ease =
            c.CreateCubicBezierEasingFunction(Vector2::new(0.4, 0.0), Vector2::new(1.0, 0.6))?;
        let shrink = c.CreateVector3KeyFrameAnimation()?;
        shrink.SetDuration(span(CLOSE_MS))?;
        let small = Vector3::new(FROM.0, FROM.1, 1.0);
        shrink.InsertKeyFrameWithEasingFunction(1.0, small, &ease)?;
        start(&self.panel, h!("Scale"), &shrink.cast()?)?;
        let vanish = c.CreateScalarKeyFrameAnimation()?;
        vanish.SetDuration(span(CLOSE_MS - 40))?;
        vanish.InsertKeyFrame(1.0, 0.0)?;
        start(&self.panel, h!("Opacity"), &vanish.cast()?)
    }
}

/// Whether the part for `hit` looks touched.
fn is_lit(hit: Option<Hit>, hovered: Option<Hit>) -> bool {
    let same_row = row_of(hit).is_some() && row_of(hit) == row_of(hovered);
    hit.is_some() && (hit == hovered || same_row && !matches!(hit, Some(Hit::Restore(_))))
}

/// Whether it is below Session Desk's part.
fn is_control(key: Key) -> bool {
    matches!(
        key,
        Key::Tile(_)
            | Key::On(_)
            | Key::Minutes
            | Key::Unit
            | Key::Time
            | Key::Working
            | Key::PlayOn
            | Key::OutputSign(_)
            | Key::OutputName(_)
            | Key::OutputTick(_)
            | Key::NoApps
            | Key::AppIcon(_)
            | Key::AppName(_)
            | Key::Sun
    )
}

pub fn span(ms: u64) -> TimeSpan {
    Duration::from_millis(ms).into()
}

pub fn start(
    target: &impl Interface,
    property: &HSTRING,
    motion: &CompositionAnimation,
) -> Result<()> {
    let object: CompositionObject = target.cast()?;
    object.StartAnimation(property, motion)?;
    Ok(())
}

pub fn fade(c: &Compositor, visual: &ContainerVisual, from: f32, to: f32, ms: u64) -> Result<()> {
    let linear = c.CreateLinearEasingFunction()?;
    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.SetDuration(span(ms))?;
    fade.InsertKeyFrame(0.0, from)?;
    fade.InsertKeyFrameWithEasingFunction(1.0, to, &linear)?;
    start(visual, h!("Opacity"), &fade.cast()?)
}

const STEPS: u32 = 40;

/// `value` at so many moments of a motion, given the seconds gone. The last
/// one has to be where it ends.
fn sampled(c: &Compositor, ms: u64, value: impl Fn(f32) -> f32) -> Result<CompositionAnimation> {
    let linear = c.CreateLinearEasingFunction()?;
    let motion = c.CreateScalarKeyFrameAnimation()?;
    motion.SetDuration(span(ms))?;
    for step in 0..=STEPS {
        let at = step as f32 / STEPS as f32;
        // Long after: at rest.
        let t = if step == STEPS {
            9.0
        } else {
            at * ms as f32 / 1000.0
        };
        motion.InsertKeyFrameWithEasingFunction(at, value(t), &linear)?;
    }
    Ok(motion.cast()?)
}

fn scaled(
    c: &Compositor,
    ms: u64,
    value: impl Fn(f32) -> (f32, f32),
) -> Result<CompositionAnimation> {
    let linear = c.CreateLinearEasingFunction()?;
    let motion = c.CreateVector3KeyFrameAnimation()?;
    motion.SetDuration(span(ms))?;
    for step in 0..=STEPS {
        let at = step as f32 / STEPS as f32;
        let t = if step == STEPS {
            9.0
        } else {
            at * ms as f32 / 1000.0
        };
        let (x, y) = value(t);
        motion.InsertKeyFrameWithEasingFunction(at, Vector3::new(x, y, 1.0), &linear)?;
    }
    Ok(motion.cast()?)
}

/// How much of the way a spring has gone after `t` seconds.
pub fn spring(t: f32, damping: f32, omega: f32) -> f32 {
    let damped = omega * (1.0 - damping * damping).sqrt();
    let decay = (-damping * omega * t).exp();
    1.0 - decay * ((damped * t).cos() + damping * omega / damped * (damped * t).sin())
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
