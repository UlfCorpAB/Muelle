//! Draws the start menu: its glass, the search field and the tabs, and the
//! page under them, of which only what is near the opening is there. All
//! movement runs on the compositor.
use super::{
    catalog::{Catalog, Shelf},
    layout::{
        BIG, FIELD, ICON, ICON_TOP, NAME, NAME_TOP, PAD, PAGE, RADIUS, ROW_ICON, SMALL, SMALL_GAP,
        Spot, What, contains, end, field, power, tabs,
    },
    pictures::{Pictures, Wanted},
};
use crate::{
    appearance::Look,
    control_center::{
        field::Field,
        text_line::{Inks, TextLine},
        view::{fade, span, start},
    },
    gfx::{
        Gfx,
        menu::{Mark, Sign, paint},
        start_panel::{Caption, Plate},
    },
    scene::{Theme, shadow},
};
use anyhow::Result;
use muelle_core::layout::Rect;
use muelle_shell::system;
use std::{collections::HashMap, path::PathBuf};
use windows::{
    UI::{
        Color,
        Composition::{
            CompositionRoundedRectangleGeometry, CompositionSurfaceBrush, Compositor,
            ContainerVisual, ShapeVisual, SpriteVisual, Visual,
        },
    },
    Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
    core::{Interface, h},
};
use windows_numerics::{Vector2, Vector3};

pub const CLOSE_MS: u64 = 200;
const OPEN_MS: u64 = 420;
/// How small it starts out, at the Start icon.
const FROM: f32 = 0.35;
const PAGE_MS: u64 = 200;
const SCROLL_MS: u64 = 220;
/// How far past the opening a page is drawn already.
const AHEAD: f32 = 240.0;
const PRESSED: f32 = 0.88;
/// In the search field, up to its text.
const TEXT_AT: f32 = 15.0 + 17.0 + 10.0;

/// The colours on dark or on light glass.
#[derive(Clone, Copy)]
struct Palette {
    ink: D2D1_COLOR_F,
    soft: D2D1_COLOR_F,
    /// Behind the field, the tiles and the power button, and their edges.
    fill: D2D1_COLOR_F,
    edge: D2D1_COLOR_F,
    /// Under what is pointed at.
    lit: Color,
    /// The lit tab, and what is written on it.
    pill: Color,
    on_pill: D2D1_COLOR_F,
    line: Inks,
}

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
                ink: paint(23, 23, 26, 1.0),
                soft: paint(20, 20, 24, 0.68),
                fill: paint(255, 255, 255, 0.5),
                edge: paint(255, 255, 255, 0.7),
                lit: color(0, 0, 0, 24),
                pill: color(27, 27, 31, 232),
                on_pill: paint(255, 255, 255, 1.0),
                line: Inks {
                    text: color(23, 23, 26, 255),
                    hint: color(20, 20, 24, 150),
                    selection,
                },
            }
        } else {
            Self {
                ink: paint(255, 255, 255, 1.0),
                soft: paint(255, 255, 255, 0.72),
                fill: paint(255, 255, 255, 0.13),
                edge: paint(255, 255, 255, 0.22),
                lit: color(255, 255, 255, 38),
                pill: color(255, 255, 255, 235),
                on_pill: paint(27, 27, 31, 1.0),
                line: Inks {
                    text: color(255, 255, 255, 255),
                    hint: color(255, 255, 255, 148),
                    selection,
                },
            }
        }
    }
}

/// An app as it looks on a page.
#[derive(Clone, Debug)]
pub struct Face {
    pub name: String,
    /// What its icon is read from, and the picture chosen instead.
    pub id: String,
    pub chosen: Option<PathBuf>,
}

/// What a page is made of.
pub struct Sheet {
    pub spots: Vec<Spot>,
    pub faces: HashMap<usize, Face>,
    pub shelf_names: fn(Shelf) -> &'static str,
}

impl Sheet {
    pub fn of(
        spots: Vec<Spot>,
        catalog: &Catalog,
        chosen: impl Fn(&super::catalog::App) -> Option<PathBuf>,
        shelf_names: fn(Shelf) -> &'static str,
    ) -> Self {
        let apps = spots.iter().flat_map(|spot| match &spot.what {
            What::Few(_, few) => few.clone(),
            what => what.app().into_iter().collect(),
        });
        let faces = apps
            .filter_map(|index| {
                let app = catalog.get(index)?;
                let face = Face {
                    name: app.about.name.clone(),
                    id: app.about.id.clone(),
                    chosen: chosen(app),
                };
                Some((index, face))
            })
            .collect();
        Self {
            spots,
            faces,
            shelf_names,
        }
    }
}

impl Face {
    /// Its icon, `size` logical pixels large.
    fn wanted(&self, size: f32, scale: f32) -> Wanted {
        Wanted {
            id: self.id.clone(),
            chosen: self.chosen.clone(),
            side: (size * scale).round() as u32,
        }
    }
}

impl Sheet {
    /// Every icon on it.
    pub fn wanted(&self, scale: f32) -> Vec<Wanted> {
        let of = |app: &usize, size| Some(self.faces.get(app)?.wanted(size, scale));
        let icons = self.spots.iter().flat_map(|spot| match &spot.what {
            What::App(app) => vec![of(app, ICON)],
            What::Big(app) => vec![of(app, BIG)],
            What::Found(app) => vec![of(app, ROW_ICON)],
            What::Few(_, few) => few.iter().map(|app| of(app, SMALL)).collect(),
            _ => Vec::new(),
        });
        icons.flatten().collect()
    }
}

/// A place on the page as it was drawn.
struct Built {
    /// What gives in when it is pressed.
    body: ContainerVisual,
    /// The icons that have not come yet.
    missing: Vec<(Wanted, String, SpriteVisual)>,
}

struct Tab {
    rect: Rect,
    /// Its word in the usual colour and in that of the lit one.
    words: [SpriteVisual; 2],
}

/// Light on something: a rounded area, from the page's or the panel's corner.
struct Glow {
    visual: ShapeVisual,
    shape: CompositionRoundedRectangleGeometry,
}

pub struct View {
    c: Compositor,
    root: ContainerVisual,
    panel: ContainerVisual,
    palette: Palette,
    scale: f32,
    /// In logical pixels.
    size: (f32, f32),
    line: TextLine,
    tabs: Vec<Tab>,
    pill: CompositionRoundedRectangleGeometry,
    lit_tab: usize,
    power: Glow,
    /// What a page shows through, down to the panel's rounded end.
    opening: ContainerVisual,
    page: ContainerVisual,
    glow: Glow,
    sheet: Sheet,
    built: HashMap<usize, Built>,
    /// Icons already on the compositor's side.
    brushes: HashMap<Wanted, CompositionSurfaceBrush>,
    scroll: f32,
    lit: Option<usize>,
    pressed: Option<usize>,
}

/// Where the panel is in its window, and what it opens out of, in pixels from
/// its own corner.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub corner: (f32, f32),
    pub from: (f32, f32),
}

impl View {
    pub fn new(
        gfx: &Gfx,
        look: Look,
        scale: f32,
        size: (f32, f32),
        place: Place,
        tab_words: &[&str],
    ) -> Result<Self> {
        let c = gfx.compositor.clone();
        let palette = Palette::new(look.light);
        let px = |v: f32| (v * scale).round();
        let whole = Vector2::new(px(size.0), px(size.1));
        let radius = RADIUS * scale;

        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        let panel = c.CreateContainerVisual()?;
        panel.SetSize(whole)?;
        panel.SetOffset(Vector3::new(place.corner.0, place.corner.1, 0.0))?;
        panel.SetCenterPoint(Vector3::new(place.from.0, place.from.1, 0.0))?;
        root.Children()?.InsertAtTop(&panel)?;
        let layers = panel.Children()?;
        layers.InsertAtTop(&shadow(gfx, whole, radius, scale, look.light)?)?;
        let (glass, outlines) = Theme::control_center(gfx, look, whole, radius, scale)?;
        for (outline, less) in outlines {
            outline.SetSize(Vector2::new(whole.X - less, whole.Y - less))?;
        }
        layers.InsertAtTop(&glass)?;

        // Cut at the tabs, and round at the panel's end.
        let cut = c.CreateContainerVisual()?;
        cut.SetOffset(Vector3::new(0.0, px(PAGE), 0.0))?;
        cut.SetSize(Vector2::new(whole.X, whole.Y - px(PAGE)))?;
        cut.SetClip(&c.CreateInsetClip()?)?;
        layers.InsertAtTop(&cut)?;
        let opening = c.CreateContainerVisual()?;
        opening.SetSize(cut.Size()?)?;
        let round = c.CreateRoundedRectangleGeometry()?;
        round.SetOffset(Vector2::new(0.0, -px(PAGE)))?;
        round.SetSize(whole)?;
        round.SetCornerRadius(Vector2::new(radius, radius))?;
        opening.SetClip(&c.CreateGeometricClipWithGeometry(&round)?)?;
        cut.Children()?.InsertAtTop(&opening)?;

        let sprite = |brush: &CompositionSurfaceBrush, at: (f32, f32), size: (f32, f32)| {
            let sprite = c.CreateSpriteVisual()?;
            sprite.SetBrush(brush)?;
            sprite.SetSize(Vector2::new(size.0, size.1))?;
            sprite.SetOffset(Vector3::new(at.0, at.1, 0.0))?;
            layers.InsertAtTop(&sprite)?;
            anyhow::Ok(sprite)
        };
        let hairline = (0.5 * scale).max(1.0);
        let plate = |rect: Rect| Plate {
            size: (px(rect.width), px(rect.height)),
            radius: px(rect.height) / 2.0,
            fill: palette.fill,
            edge: palette.edge,
            line: hairline,
        };
        let sign = |sign, rect: Rect, at: f32, side: f32, ink| {
            let top = ((px(rect.height) - px(side)) / 2.0).floor();
            let marks = [Mark::Sign {
                sign,
                at: (px(at), top),
                side: px(side),
                ink,
            }];
            gfx.menu_sheet(px(rect.width), px(rect.height), &marks)
        };
        let search = field(size.0);
        let (at, large) = (
            (px(search.x), px(search.y)),
            (px(search.width), px(search.height)),
        );
        sprite(&gfx.plate(plate(search))?, at, large)?;
        let glass = sign(Sign::Search, search, 15.0, 17.0, palette.soft)?;
        sprite(&glass, at, large)?;
        let written = c.CreateContainerVisual()?;
        written.SetOffset(Vector3::new(at.0, at.1, 0.0))?;
        written.SetSize(Vector2::new(large.0, large.1))?;
        layers.InsertAtTop(&written)?;
        let room = (px(search.width - TEXT_AT - 16.0), large.1);
        let line = TextLine::new(
            &c,
            &written,
            (px(TEXT_AT), room),
            (16.0, scale),
            palette.line,
        )?;

        let button = power(size.0);
        let (at, large) = (
            (px(button.x), px(button.y)),
            (px(button.width), px(button.height)),
        );
        sprite(&gfx.plate(plate(button))?, at, large)?;
        let power = Glow::new(&c, palette.lit)?;
        layers.InsertAtTop(&power.visual)?;
        let side = 18.0;
        let symbol = sign(Sign::Power, button, (FIELD - side) / 2.0, side, palette.ink)?;
        sprite(&symbol, at, large)?;

        let caption = |text| Caption {
            text,
            size: 13.0 * scale,
            weight: 500,
            room: (px(200.0), px(32.0)),
            centred: true,
        };
        let widths: Result<Vec<f32>> = tab_words
            .iter()
            .map(|word| Ok(gfx.caption_width(caption(word))? / scale))
            .collect();
        let places = tabs(size.0, &widths?);
        let row = c.CreateShapeVisual()?;
        row.SetSize(Vector2::new(whole.X, px(PAGE)))?;
        layers.InsertAtTop(&row)?;
        let pill = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&pill)?;
        shape.SetFillBrush(&c.CreateColorBrushWithColor(palette.pill)?)?;
        row.Shapes()?.Append(&shape)?;
        let mut built_tabs = Vec::new();
        for (rect, word) in places.iter().zip(tab_words) {
            let (at, room) = ((px(rect.x), px(rect.y)), (px(rect.width), px(rect.height)));
            let written = Caption {
                room,
                ..caption(word)
            };
            let word = |ink| sprite(&gfx.caption(written, ink)?, at, room);
            built_tabs.push(Tab {
                rect: *rect,
                words: [word(palette.ink)?, word(palette.on_pill)?],
            });
        }

        let page = c.CreateContainerVisual()?;
        let glow = Glow::new(&c, palette.lit)?;
        let mut view = Self {
            c: c.clone(),
            root,
            panel,
            palette,
            scale,
            size,
            line,
            tabs: built_tabs,
            pill,
            lit_tab: 0,
            power,
            opening,
            page,
            glow,
            sheet: Sheet {
                spots: Vec::new(),
                faces: HashMap::new(),
                shelf_names: |_| "",
            },
            built: HashMap::new(),
            brushes: HashMap::new(),
            scroll: 0.0,
            lit: None,
            pressed: None,
        };
        view.place_pill(0, false)?;
        Ok(view)
    }

    pub fn root(&self) -> &ContainerVisual {
        &self.root
    }

    pub fn spots(&self) -> &[Spot] {
        &self.sheet.spots
    }

    pub fn lit(&self) -> Option<usize> {
        self.lit
    }

    fn px(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }

    /// How much of a page shows, in logical pixels.
    fn tall(&self) -> f32 {
        self.size.1 - PAGE
    }

    pub fn write(&mut self, gfx: &Gfx, field: &Field, hint: &str) -> Result<()> {
        self.line.write(gfx, field, hint)
    }

    /// The place in the text nearest to a point on the panel.
    pub fn text_at(&self, x: f32) -> Option<usize> {
        self.line.at((x - PAD - TEXT_AT) * self.scale)
    }

    /// Shows another page, from its top. `slowly`: it comes in.
    pub fn turn(&mut self, gfx: &Gfx, sheet: Sheet, slowly: bool) -> Result<()> {
        let page = self.c.CreateContainerVisual()?;
        page.SetSize(Vector2::new(self.px(self.size.0), self.px(self.tall())))?;
        let glow = Glow::new(&self.c, self.palette.lit)?;
        page.Children()?.InsertAtBottom(&glow.visual)?;
        let layers = self.opening.Children()?;
        layers.RemoveAll()?;
        layers.InsertAtTop(&page)?;
        (self.page, self.glow, self.sheet) = (page, glow, sheet);
        self.built.clear();
        (self.scroll, self.lit, self.pressed) = (0.0, None, None);
        self.build(gfx)?;
        if slowly && system::animations_enabled() {
            // The page's own offset is where it is scrolled to.
            fade(&self.c, &self.opening, 0.0, 1.0, PAGE_MS)?;
            let ease = self.ease_out()?;
            let rise = self.c.CreateScalarKeyFrameAnimation()?;
            rise.SetDuration(span(PAGE_MS))?;
            rise.InsertKeyFrame(0.0, self.px(6.0))?;
            rise.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
            start(&self.page, h!("Offset.Y"), &rise.cast()?)?;
        }
        Ok(())
    }

    /// The same page with other things on it, as when an app was added.
    pub fn renew(&mut self, gfx: &Gfx, sheet: Sheet) -> Result<()> {
        let (scroll, lit) = (self.scroll, self.lit);
        self.turn(gfx, sheet, false)?;
        self.scroll_to(gfx, scroll, false)?;
        self.light(lit.filter(|&at| at < self.sheet.spots.len()))
    }

    fn ease_out(&self) -> Result<windows::UI::Composition::CubicBezierEasingFunction> {
        let (one, two) = (Vector2::new(0.2, 0.7), Vector2::new(0.3, 1.0));
        Ok(self.c.CreateCubicBezierEasingFunction(one, two)?)
    }

    /// Draws what is near the opening and is not there yet.
    fn build(&mut self, gfx: &Gfx) -> Result<()> {
        let near = self.scroll - AHEAD..self.scroll + self.tall() + AHEAD;
        for at in 0..self.sheet.spots.len() {
            let rect = self.sheet.spots[at].rect;
            let is_near = rect.y < near.end && rect.y + rect.height > near.start;
            if is_near && !self.built.contains_key(&at) {
                let built = self.build_spot(gfx, at)?;
                self.built.insert(at, built);
            }
        }
        Ok(())
    }

    fn build_spot(&self, gfx: &Gfx, at: usize) -> Result<Built> {
        let Spot { rect, what } = &self.sheet.spots[at];
        let size = (self.px(rect.width), self.px(rect.height));
        let body = self.c.CreateContainerVisual()?;
        body.SetOffset(Vector3::new(self.px(rect.x), self.px(rect.y), 0.0))?;
        body.SetSize(Vector2::new(size.0, size.1))?;
        self.page.Children()?.InsertAtTop(&body)?;
        let mut built = Built {
            body: body.clone(),
            missing: Vec::new(),
        };
        let add = |visual: &SpriteVisual, on: &ContainerVisual| -> Result<()> {
            Ok(on.Children()?.InsertAtTop(visual)?)
        };
        let words = |text: &str, size: f32, weight, room: Rect, centred, ink| {
            let brush = gfx.caption(
                Caption {
                    text,
                    size: size * self.scale,
                    weight,
                    room: (self.px(room.width), self.px(room.height)),
                    centred,
                },
                ink,
            )?;
            self.sprite(&brush, room)
        };
        let place = |x: f32, y: f32, width: f32, height: f32| Rect {
            x,
            y,
            width,
            height,
        };
        let whole = place(0.0, 0.0, rect.width, rect.height);
        let Palette { ink, soft, .. } = self.palette;
        match what {
            What::Heading(text) => add(&words(text, 13.0, 600, whole, false, soft)?, &body)?,
            What::Nothing(text) => add(&words(text, 14.0, 400, whole, true, soft)?, &body)?,
            What::Name(shelf) => {
                let text = (self.sheet.shelf_names)(*shelf);
                add(&words(text, 12.5, 500, whole, true, ink)?, &body)?;
            }
            What::Tile => {
                let brush = gfx.plate(Plate {
                    size,
                    radius: 24.0 * self.scale,
                    fill: self.palette.fill,
                    edge: self.palette.edge,
                    line: (0.5 * self.scale).max(1.0),
                })?;
                add(&self.sprite(&brush, whole)?, &body)?;
            }
            What::App(app) => {
                // Only the icon gives in: its name stays where it is.
                let icon = self.c.CreateContainerVisual()?;
                body.Children()?.InsertAtTop(&icon)?;
                let x = (rect.width - ICON) / 2.0;
                self.icon(&mut built, &icon, *app, place(x, ICON_TOP, ICON, ICON))?;
                icon.SetSize(body.Size()?)?;
                built.body = icon;
                let name = self.name_of(*app);
                let room = place(2.0, NAME_TOP, rect.width - 4.0, NAME);
                add(&words(name, 12.0, 500, room, true, ink)?, &body)?;
            }
            What::Big(app) => self.icon(&mut built, &body, *app, place(0.0, 0.0, BIG, BIG))?,
            What::Few(_, few) => {
                let start = (BIG - 2.0 * SMALL - SMALL_GAP) / 2.0;
                for (index, app) in few.iter().enumerate() {
                    let x = start + (index % 2) as f32 * (SMALL + SMALL_GAP);
                    let y = start + (index / 2) as f32 * (SMALL + SMALL_GAP);
                    self.icon(&mut built, &body, *app, place(x, y, SMALL, SMALL))?;
                }
            }
            What::Found(app) => {
                let y = (rect.height - ROW_ICON) / 2.0;
                let at = place(12.0, y, ROW_ICON, ROW_ICON);
                self.icon(&mut built, &body, *app, at)?;
                let x = 12.0 + ROW_ICON + 12.0;
                let room = place(x, 0.0, rect.width - x - 12.0, rect.height);
                let name = self.name_of(*app);
                add(&words(name, 14.0, 500, room, false, ink)?, &body)?;
            }
        }
        // It gives in towards the middle of its icon.
        let middle = match what {
            What::App(_) => (rect.width / 2.0, ICON_TOP + ICON / 2.0),
            _ => (rect.width / 2.0, rect.height / 2.0),
        };
        let middle = Vector3::new(middle.0 * self.scale, middle.1 * self.scale, 0.0);
        built.body.SetCenterPoint(middle)?;
        Ok(built)
    }

    fn name_of(&self, app: usize) -> &str {
        let face = self.sheet.faces.get(&app);
        face.map_or("", |face| face.name.as_str())
    }

    /// Room for an app's icon, which `fill` puts there.
    fn icon(&self, built: &mut Built, on: &ContainerVisual, app: usize, rect: Rect) -> Result<()> {
        let Some(face) = self.sheet.faces.get(&app) else {
            return Ok(());
        };
        let wanted = face.wanted(rect.width, self.scale);
        let sprite = self.c.CreateSpriteVisual()?;
        sprite.SetSize(Vector2::new(self.px(rect.width), self.px(rect.height)))?;
        sprite.SetOffset(Vector3::new(self.px(rect.x), self.px(rect.y), 0.0))?;
        on.Children()?.InsertAtTop(&sprite)?;
        match self.brushes.get(&wanted) {
            Some(brush) => sprite.SetBrush(brush)?,
            None => built.missing.push((wanted, face.name.clone(), sprite)),
        }
        Ok(())
    }

    fn sprite(&self, brush: &CompositionSurfaceBrush, rect: Rect) -> Result<SpriteVisual> {
        let sprite = self.c.CreateSpriteVisual()?;
        sprite.SetBrush(brush)?;
        sprite.SetSize(Vector2::new(self.px(rect.width), self.px(rect.height)))?;
        sprite.SetOffset(Vector3::new(self.px(rect.x), self.px(rect.y), 0.0))?;
        Ok(sprite)
    }

    /// Puts in the icons that have been read, and says which are still
    /// missing, those in view first.
    pub fn fill(&mut self, gfx: &Gfx, pictures: &Pictures) -> Result<Vec<Wanted>> {
        let mut missing = Vec::new();
        let Palette { ink, fill, .. } = self.palette;
        for (at, built) in &mut self.built {
            let mut left = Vec::new();
            for (wanted, name, sprite) in built.missing.drain(..) {
                let brush = match (self.brushes.get(&wanted), pictures.get(&wanted)) {
                    (Some(brush), _) => brush.clone(),
                    (None, None) => {
                        left.push((wanted, name, sprite));
                        continue;
                    }
                    (None, Some(Some(image))) => gfx.icon_brush(&image, wanted.side)?,
                    (None, Some(None)) => gfx.letter_icon(&name, wanted.side as f32, fill, ink)?,
                };
                sprite.SetBrush(&brush)?;
                self.brushes.insert(wanted, brush);
            }
            built.missing = left;
            missing.extend(
                built
                    .missing
                    .iter()
                    .map(|(wanted, ..)| (*at, wanted.clone())),
            );
        }
        missing.sort_by_key(|(at, _)| *at);
        Ok(missing.into_iter().map(|(_, wanted)| wanted).collect())
    }

    /// The place that acts at a point on the panel.
    pub fn hit(&self, (x, y): (f32, f32)) -> Option<usize> {
        let inside = (0.0..self.size.0).contains(&x) && (PAGE..self.size.1).contains(&y);
        let point = (x, y - PAGE + self.scroll);
        inside
            .then(|| super::layout::hit(&self.sheet.spots, point))
            .flatten()
    }

    pub fn tab_at(&self, point: (f32, f32)) -> Option<usize> {
        self.tabs.iter().position(|tab| contains(tab.rect, point))
    }

    pub fn is_on_power(&self, point: (f32, f32)) -> bool {
        contains(power(self.size.0), point)
    }

    pub fn is_on_field(&self, point: (f32, f32)) -> bool {
        contains(field(self.size.0), point)
    }

    /// Where a place is on the panel now, in logical pixels.
    #[cfg(test)]
    pub fn rect_of(&self, at: usize) -> Option<Rect> {
        let rect = self.sheet.spots.get(at)?.rect;
        Some(Rect {
            y: rect.y + PAGE - self.scroll,
            ..rect
        })
    }

    pub fn light(&mut self, at: Option<usize>) -> Result<()> {
        if at == self.lit {
            return Ok(());
        }
        self.lit = at;
        let place = at.and_then(|at| self.sheet.spots.get(at)).map(|spot| {
            let grown = |by: f32, down: f32| Rect {
                x: spot.rect.x - by,
                y: spot.rect.y - down,
                width: spot.rect.width + 2.0 * by,
                height: spot.rect.height + 2.0 * down,
            };
            match spot.what {
                What::Big(_) | What::Few(..) => (grown(5.0, 5.0), 16.0),
                What::Name(_) => (grown(-24.0, 3.0), 10.0),
                _ => (spot.rect, 14.0),
            }
        });
        self.glow.show(place, self.scale)
    }

    pub fn light_power(&self, lit: bool) -> Result<()> {
        let place = lit.then(|| (power(self.size.0), FIELD / 2.0));
        self.power.show(place, self.scale)
    }

    /// What is being pressed gives in, and comes back.
    pub fn press(&mut self, at: Option<usize>) -> Result<()> {
        let before = std::mem::replace(&mut self.pressed, at);
        if before == at || !system::animations_enabled() {
            return Ok(());
        }
        for (place, to, ms) in [(before, 1.0, 180), (at, PRESSED, 90)] {
            let Some(built) = place.and_then(|at| self.built.get(&at)) else {
                continue;
            };
            let give = self.c.CreateVector3KeyFrameAnimation()?;
            give.SetDuration(span(ms))?;
            let to = Vector3::new(to, to, 1.0);
            give.InsertKeyFrameWithEasingFunction(1.0, to, &self.ease_out()?)?;
            start(&built.body, h!("Scale"), &give.cast()?)?;
        }
        Ok(())
    }

    /// Lights a tab. `None`: none of them, while something is typed.
    pub fn choose_tab(&mut self, tab: usize) -> Result<()> {
        if tab == self.lit_tab {
            return Ok(());
        }
        self.place_pill(tab, system::animations_enabled())
    }

    fn place_pill(&mut self, tab: usize, slowly: bool) -> Result<()> {
        let Some(rect) = self.tabs.get(tab).map(|tab| tab.rect) else {
            return Ok(());
        };
        let before = std::mem::replace(&mut self.lit_tab, tab);
        let at = Vector2::new(self.px(rect.x), self.px(rect.y));
        let size = Vector2::new(self.px(rect.width), self.px(rect.height));
        let radius = size.Y / 2.0;
        self.pill.SetCornerRadius(Vector2::new(radius, radius))?;
        for (index, tab) in self.tabs.iter().enumerate() {
            let lit = index == self.lit_tab;
            for (word, shows) in tab.words.iter().zip([!lit, lit]) {
                let to = if shows { 1.0 } else { 0.0 };
                let changes = index == before || lit;
                if slowly && changes {
                    fade(&self.c, &word.cast::<ContainerVisual>()?, 1.0 - to, to, 160)?;
                } else {
                    word.SetOpacity(to)?;
                }
            }
        }
        if !slowly {
            self.pill.SetOffset(at)?;
            self.pill.SetSize(size)?;
            return Ok(());
        }
        let (one, two) = (Vector2::new(0.2, 1.12), Vector2::new(0.35, 1.0));
        let ease = self.c.CreateCubicBezierEasingFunction(one, two)?;
        for (property, to) in [(h!("Offset"), at), (h!("Size"), size)] {
            let slide = self.c.CreateVector2KeyFrameAnimation()?;
            slide.SetDuration(span(320))?;
            slide.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
            start(&self.pill, property, &slide.cast()?)?;
        }
        Ok(())
    }

    /// Moves the page by so much, in logical pixels; whether it moved.
    pub fn scroll(&mut self, gfx: &Gfx, by: f32) -> Result<bool> {
        let before = self.scroll;
        self.scroll_to(gfx, before + by, true)?;
        Ok(self.scroll != before)
    }

    /// Moves the page just so far that a place is in view.
    pub fn reveal(&mut self, gfx: &Gfx, at: usize) -> Result<()> {
        let Some(rect) = self.sheet.spots.get(at).map(|spot| spot.rect) else {
            return Ok(());
        };
        const MARGIN: f32 = 14.0;
        let least = rect.y + rect.height + MARGIN - self.tall();
        // The first row brings its heading along.
        let most = if rect.y < 60.0 { 0.0 } else { rect.y - MARGIN };
        self.scroll_to(gfx, self.scroll.max(least).min(most.max(0.0)), true)
    }

    fn scroll_to(&mut self, gfx: &Gfx, to: f32, slowly: bool) -> Result<()> {
        let most = (end(&self.sheet.spots) - self.tall()).max(0.0);
        let to = to.clamp(0.0, most);
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.build(gfx)?;
        let y = -self.px(to);
        if slowly && system::animations_enabled() {
            let ease = self.ease_out()?;
            let glide = self.c.CreateScalarKeyFrameAnimation()?;
            glide.SetDuration(span(SCROLL_MS))?;
            glide.InsertKeyFrameWithEasingFunction(1.0, y, &ease)?;
            start(&self.page, h!("Offset.Y"), &glide.cast()?)
        } else {
            let page: Visual = self.page.cast()?;
            page.StopAnimation(h!("Offset.Y"))?;
            Ok(page.SetOffset(Vector3::new(0.0, y, 0.0))?)
        }
    }

    /// Grows out of the Start icon.
    pub fn open(&self) -> Result<()> {
        if !system::animations_enabled() {
            return Ok(());
        }
        let ease = [(0.2, 1.12), (0.35, 1.0)];
        self.grow(FROM, 1.0, OPEN_MS, ease)?;
        fade(&self.c, &self.panel, 0.0, 1.0, 170)
    }

    /// Back into it.
    pub fn close(&self) -> Result<()> {
        self.grow(1.0, FROM, CLOSE_MS, [(0.4, 0.0), (1.0, 0.7)])?;
        fade(&self.c, &self.panel, 1.0, 0.0, CLOSE_MS - 30)
    }

    fn grow(&self, from: f32, to: f32, ms: u64, curve: [(f32, f32); 2]) -> Result<()> {
        let [one, two] = curve.map(|(x, y)| Vector2::new(x, y));
        let ease = self.c.CreateCubicBezierEasingFunction(one, two)?;
        let grow = self.c.CreateVector3KeyFrameAnimation()?;
        grow.SetDuration(span(ms))?;
        grow.InsertKeyFrame(0.0, Vector3::new(from, from, 1.0))?;
        grow.InsertKeyFrameWithEasingFunction(1.0, Vector3::new(to, to, 1.0), &ease)?;
        start(&self.panel, h!("Scale"), &grow.cast()?)
    }
}

impl Glow {
    fn new(c: &Compositor, ink: Color) -> Result<Self> {
        let visual = c.CreateShapeVisual()?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        let brush = c.CreateColorBrushWithColor(ink)?;
        let fill = c.CreateSpriteShapeWithGeometry(&shape)?;
        fill.SetFillBrush(&brush)?;
        visual.Shapes()?.Append(&fill)?;
        visual.SetIsVisible(false)?;
        Ok(Self { visual, shape })
    }

    /// At a place in logical pixels, or nowhere.
    fn show(&self, place: Option<(Rect, f32)>, scale: f32) -> Result<()> {
        if let Some((rect, radius)) = place {
            let px = |v: f32| (v * scale).round();
            let size = Vector2::new(px(rect.width), px(rect.height));
            self.visual.SetSize(size)?;
            self.shape.SetSize(size)?;
            let radius = radius * scale;
            self.shape.SetCornerRadius(Vector2::new(radius, radius))?;
            let at = Vector3::new(px(rect.x), px(rect.y), 0.0);
            self.visual.SetOffset(at)?;
        }
        self.visual.SetIsVisible(place.is_some())?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
