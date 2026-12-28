//! Draws the panel: its glass, and the parts of `layout` on it. A part that
//! did not change stays as it is, so a second on the timer redraws one text.
//! All movement runs on the compositor.
use super::{
    face::{Face, Page},
    field::{Field, stops},
    layout::{
        AFTER, Align, Button, Fill, HEIGHT, InRow, Key, Label, Layout, Part, Piece, RADIUS, TILE,
        TILE_RADIUS, WIDTH, When, Words, contains, lay_out, row_of, thumb,
    },
    tile::Hit,
};
use crate::{
    appearance::Look,
    gfx::{Gfx, control_center::Block},
    scene::Theme,
};
use anyhow::Result;
use muelle_core::layout::Rect;
use std::time::Duration;
use windows::{
    Foundation::TimeSpan,
    UI::{
        Color,
        Composition::{
            AnimationIterationBehavior, CompositionAnimation, CompositionBrush,
            CompositionColorBrush, CompositionObject, CompositionSurfaceBrush, Compositor,
            ContainerVisual, ShapeVisual, SpriteVisual, Visual,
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
struct Palette {
    ink: Color,
    soft: Color,
    tile: Color,
    lit: Color,
    brightest: Color,
    track: Color,
    edge: Color,
    selection: Color,
}

const GREEN: Color = color(48, 209, 88, 255);
const ON_GREEN: Color = color(4, 36, 13, 255);
const ORANGE: Color = color(255, 159, 10, 255);
const ON_ORANGE: Color = color(31, 19, 0, 255);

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
                ink: color(23, 23, 26, 255),
                soft: color(20, 20, 24, 168),
                tile: color(255, 255, 255, 128),
                lit: color(255, 255, 255, 184),
                brightest: color(255, 255, 255, 230),
                track: color(0, 0, 0, 33),
                edge: color(255, 255, 255, 178),
                selection,
            }
        } else {
            Self {
                ink: color(255, 255, 255, 255),
                soft: color(255, 255, 255, 168),
                tile: color(255, 255, 255, 33),
                lit: color(255, 255, 255, 51),
                brightest: color(255, 255, 255, 77),
                track: color(255, 255, 255, 41),
                edge: color(255, 255, 255, 56),
                selection,
            }
        }
    }

    /// A fill at rest and under the pointer.
    fn fill(&self, fill: Fill) -> (Color, Color) {
        match fill {
            Fill::Clear => (Color { A: 0, ..self.tile }, self.tile),
            Fill::Button => (self.tile, self.lit),
            Fill::Bright => (self.lit, self.brightest),
            Fill::Green => (GREEN, GREEN),
            Fill::Orange => (ORANGE, ORANGE),
        }
    }
}

/// A part as it was drawn.
struct Built {
    part: Part,
    visual: ContainerVisual,
    /// What is behind a button, and its colours.
    fill: Option<(CompositionColorBrush, Color, Color)>,
    /// The tabs' chosen place.
    thumb: Option<Visual>,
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
    /// Everything on the tile, for it to shake.
    body: ContainerVisual,
    /// The tile's own shape, what shows of the list in it, and the list.
    tile: ContainerVisual,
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
    refused: u32,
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
}

impl View {
    /// An empty panel in a window of `window_size`, to grow out of a point
    /// `from` logical pixels along its top edge.
    pub fn new(gfx: &Gfx, look: Look, scale: f32, from: f32, refused: u32) -> Result<Self> {
        let c = gfx.compositor.clone();
        let palette = Palette::new(look.light);
        let px = |v: f32| (v * scale).round();
        let size = Vector2::new(px(WIDTH), px(HEIGHT));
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
        layers.InsertAtTop(&Theme::control_center(gfx, look, size, radius, scale)?)?;

        let body = c.CreateContainerVisual()?;
        body.SetSize(size)?;
        layers.InsertAtTop(&body)?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetOffset(Vector2::new(px(TILE.x), px(TILE.y)))?;
        shape.SetSize(Vector2::new(px(TILE.width), px(TILE.height)))?;
        shape.SetCornerRadius(Vector2::new(TILE_RADIUS * scale, TILE_RADIUS * scale))?;
        let tile = c.CreateContainerVisual()?;
        tile.SetSize(size)?;
        tile.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        let opening = c.CreateContainerVisual()?;
        tile.Children()?.InsertAtTop(&opening)?;
        opening.SetClip(&c.CreateInsetClip()?)?;
        let list = c.CreateContainerVisual()?;
        opening.Children()?.InsertAtTop(&list)?;
        let view = Self {
            c,
            root,
            panel,
            body,
            tile,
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
            refused,
        };
        let (back, _) = view.rounded(TILE, TILE_RADIUS, palette.tile, Some(palette.edge))?;
        view.body.Children()?.InsertAtTop(&back)?;
        Ok(view)
    }

    pub fn root(&self) -> &ContainerVisual {
        &self.root
    }

    fn px(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }

    /// From a point in the window to one on the panel.
    pub fn on_panel(&self, x: f32, y: f32) -> (f32, f32) {
        (
            (x - self.px(SIDE)) / self.scale,
            (y - self.px(GAP)) / self.scale,
        )
    }

    /// Draws what changed since the last face.
    pub fn show(&mut self, gfx: &Gfx, face: &Face, words: &Words<'_>, refused: u32) -> Result<()> {
        let scale = self.scale;
        let measure = |text: &str, size: f32, bold: bool| {
            gfx.text_width(text, size * scale, bold)
                .map_or(0.0, |width| width / scale)
        };
        let Layout { parts, list } = lay_out(face, words, &measure);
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
            let built = match before {
                Some(mut built) if is_same(&built.part, &part) => {
                    self.move_to(&built, &part)?;
                    built.part = part;
                    built
                }
                Some(built) => match (&built.thumb, &part.piece) {
                    (Some(_), Piece::Tabs(at)) => {
                        self.slide(&built, *at)?;
                        Built { part, ..built }
                    }
                    _ => {
                        self.forget(&built)?;
                        self.build(gfx, part, enter)?
                    }
                },
                None => self.build(gfx, part, enter)?,
            };
            self.built.push(built);
        }
        for gone in &old {
            self.forget(gone)?;
        }
        if !self.built.iter().any(|built| built.part.key == Key::Line) {
            self.line = None;
        }
        self.write(gfx, face)?;
        self.scroll_to(self.scroll, false)?;
        if refused != self.refused {
            self.refused = refused;
            self.shake()?;
        }
        self.light_up(false)
    }

    fn place_list(&mut self, list: Option<Rect>) -> Result<()> {
        if self.list_rect == list {
            return Ok(());
        }
        let layers = self.body.Children()?;
        if self.list_rect.is_some() {
            layers.Remove(&self.tile)?;
        }
        if let Some(rect) = list {
            let offset = Vector3::new(self.px(rect.x), self.px(rect.y), 0.0);
            self.opening.SetOffset(offset)?;
            let size = Vector2::new(self.px(rect.width), self.px(rect.height));
            self.opening.SetSize(size)?;
            layers.InsertAtTop(&self.tile)?;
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
        if built.part.rect != part.rect {
            built.visual.SetOffset(self.offset(part))?;
        }
        Ok(())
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
        let (mut fill, mut thumb, mut height) = (None, None, part.rect.height);
        match &part.piece {
            Piece::Logo => {
                layers.InsertAtTop(&self.sprite(&gfx.desk_sign(size.X, self.scale)?, size)?)?;
            }
            Piece::Cover(cover) => {
                let brush = gfx.song_cover(&cover.initials, cover.shade, size.X, self.scale)?;
                layers.InsertAtTop(&self.sprite(&brush, size)?)?;
            }
            Piece::Tabs(at) => {
                let whole = Rect {
                    x: 0.0,
                    y: 0.0,
                    ..part.rect
                };
                let (track, _) = self.rounded(whole, 9.0, self.palette.track, None)?;
                layers.InsertAtTop(&track)?;
                let (chosen, _) =
                    self.rounded(self::thumb(whole, *at), 7.0, self.palette.lit, None)?;
                layers.InsertAtTop(&chosen)?;
                thumb = Some(chosen.cast()?);
            }
            Piece::Label(label) => height = self.label(gfx, &layers, label, &part)?,
            Piece::Button(button) => fill = self.button(gfx, &layers, button, &part)?,
            Piece::Line => {
                let whole = Rect {
                    x: 0.0,
                    y: 0.0,
                    ..part.rect
                };
                let (track, _) = self.rounded(whole, 9.0, self.palette.track, None)?;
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
        let parent = if part.listed { &self.list } else { &self.body };
        parent.Children()?.InsertAtTop(&visual)?;
        self.enter(&visual, &part, enter)?;
        Ok(Built {
            part,
            visual,
            fill,
            thumb,
            height,
        })
    }

    fn enter(&self, visual: &ContainerVisual, part: &Part, enter: Enter) -> Result<()> {
        let still = matches!(
            part.key,
            Key::Logo | Key::Tabs | Key::Tab(_) | Key::Line | Key::Add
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
            Enter::Fade => fade(&self.c, visual, 0.0, to, 180)?,
        }
        Ok(())
    }

    fn label(
        &self,
        gfx: &Gfx,
        layers: &windows::UI::Composition::VisualCollection,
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
        let text = gfx.text_block(block, self.scale)?;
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

    #[allow(clippy::type_complexity)]
    fn button(
        &self,
        gfx: &Gfx,
        layers: &windows::UI::Composition::VisualCollection,
        button: &Button,
        part: &Part,
    ) -> Result<Option<(CompositionColorBrush, Color, Color)>> {
        let (rest, over) = self.palette.fill(button.fill);
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            ..part.rect
        };
        // The tabs have their track, and nothing lights up on it.
        let plain = matches!(part.key, Key::Tab(_));
        let mut fill = None;
        if !plain {
            let (shape, brush) = self.rounded(whole, button.radius, rest, None)?;
            layers.InsertAtTop(&shape)?;
            fill = Some((brush, rest, over));
        }
        let ink = match button.fill {
            Fill::Green => ON_GREEN,
            Fill::Orange => ON_ORANGE,
            _ if button.soft => self.palette.soft,
            _ => self.palette.ink,
        };
        let (width, height) = (self.px(part.rect.width), self.px(part.rect.height));
        let side = button.symbol.map_or(0.0, |(_, side)| self.px(side));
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
        if let Some((symbol, _)) = button.symbol {
            let brush = gfx.panel_symbol(symbol, side)?;
            let sprite = self.tinted(&brush, ink, (side, side))?;
            sprite.SetOffset(Vector3::new(x, ((height - side) / 2.0).round(), 0.0))?;
            layers.InsertAtTop(&sprite)?;
        }
        if let Some(text) = text {
            let sprite = self.tinted(&text.brush, ink, (text.width, text.height))?;
            let y = ((height - text.height) / 2.0).round();
            sprite.SetOffset(Vector3::new(x + side + gap, y, 0.0))?;
            layers.InsertAtTop(&sprite)?;
        }
        Ok(fill)
    }

    fn rounded(
        &self,
        rect: Rect,
        radius: f32,
        fill: Color,
        edge: Option<Color>,
    ) -> Result<(ShapeVisual, CompositionColorBrush)> {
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
            let line = c.CreateSpriteShapeWithGeometry(&line)?;
            line.SetStrokeBrush(&c.CreateColorBrushWithColor(edge)?)?;
            line.SetStrokeThickness(wide)?;
            visual.Shapes()?.Append(&line)?;
        }
        Ok((visual, brush))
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
        let brush = self.c.CreateMaskBrush()?;
        brush.SetSource(&self.c.CreateColorBrushWithColor(ink)?)?;
        brush.SetMask(mask)?;
        Ok(brush.cast()?)
    }

    fn slide(&self, tabs: &Built, to: usize) -> Result<()> {
        let Some(visual) = &tabs.thumb else {
            return Ok(());
        };
        let track = Rect {
            x: 0.0,
            ..tabs.part.rect
        };
        let from = visual.Offset()?.X;
        let to = self.px(thumb(track, to).x);
        visual.SetOffset(Vector3::new(to, visual.Offset()?.Y, 0.0))?;
        let slide = sampled(&self.c, 400, |t| from + (to - from) * spring(t, 0.72, 17.0))?;
        start(visual, h!("Offset.X"), &slide)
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

    /// Whether the part for `hit` looks touched.
    fn is_lit(&self, hit: Option<Hit>) -> bool {
        let same_row = row_of(hit).is_some() && row_of(hit) == row_of(self.hovered);
        hit.is_some() && (hit == self.hovered || same_row && !matches!(hit, Some(Hit::Restore(_))))
    }

    /// Colours every button for where the pointer is.
    fn light_up(&self, slowly: bool) -> Result<()> {
        let ms = if slowly { 160 } else { 0 };
        for built in &self.built {
            if let Some((brush, rest, over)) = &built.fill {
                let to = if self.is_lit(built.part.hit) {
                    *over
                } else {
                    *rest
                };
                if ms == 0 {
                    brush.StopAnimation(h!("Color"))?;
                    brush.SetColor(to)?;
                } else {
                    let turn = self.c.CreateColorKeyFrameAnimation()?;
                    turn.SetDuration(span(ms))?;
                    turn.InsertKeyFrame(1.0, to)?;
                    start(brush, h!("Color"), &turn.cast()?)?;
                }
            }
            let shown = match built.part.when {
                When::Always => continue,
                When::Over(row) => row_of(self.hovered) == Some(row),
                When::NotOver(row) => row_of(self.hovered) != Some(row),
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
            let sinks = matches!(part.piece, Piece::Button(_) | Piece::Logo | Piece::Cover(_))
                && !matches!(part.key, Key::Tab(_) | Key::Row(_, InRow::Back));
            if part.hit.is_none() || !sinks {
                continue;
            }
            let small = if part.rect.width > 40.0 { 0.95 } else { 0.88 };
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
            start(&built.visual, h!("Scale"), &press)?;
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

/// Whether a part can stay as it was drawn, if perhaps somewhere else.
fn is_same(old: &Part, new: &Part) -> bool {
    old.piece == new.piece
        && (old.rect.width, old.rect.height) == (new.rect.width, new.rect.height)
        && (old.listed, old.when, old.old) == (new.listed, new.when, new.old)
}

fn span(ms: u64) -> TimeSpan {
    Duration::from_millis(ms).into()
}

fn start(target: &impl Interface, property: &HSTRING, motion: &CompositionAnimation) -> Result<()> {
    let object: CompositionObject = target.cast()?;
    object.StartAnimation(property, motion)?;
    Ok(())
}

fn fade(c: &Compositor, visual: &ContainerVisual, from: f32, to: f32, ms: u64) -> Result<()> {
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
fn spring(t: f32, damping: f32, omega: f32) -> f32 {
    let damped = omega * (1.0 - damping * damping).sqrt();
    let decay = (-damping * omega * t).exp();
    1.0 - decay * ((damped * t).cos() + damping * omega / damped * (damped * t).sin())
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
