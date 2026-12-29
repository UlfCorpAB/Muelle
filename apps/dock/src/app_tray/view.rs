//! What the app tray looks like: one picture with every icon, and a light
//! under the one pointed at.
use super::grid::{CELL, Grid, ICON};
use crate::{
    appearance::Look,
    control_center::view::{fade, span, start},
    gfx::{Gfx, menu::Mark},
    scene::{Theme, shadow},
};
use anyhow::Result;
use muelle_shell::{icons::IconImage, system};
use windows::{
    UI::{
        Color,
        Composition::{Compositor, ContainerVisual, ShapeVisual},
    },
    core::{Interface, h},
};
use windows_numerics::{Vector2, Vector3};

const RADIUS: f32 = 18.0;
/// The light under an icon.
const LIT_RADIUS: f32 = 9.0;
pub const CLOSE_MS: u64 = 150;
const OPEN_MS: u64 = 300;
/// How large it is as it starts to open.
const FROM: f32 = 0.88;

pub struct View {
    c: Compositor,
    root: ContainerVisual,
    panel: ContainerVisual,
    lit: ShapeVisual,
    grid: Grid,
    scale: f32,
}

impl View {
    /// `corner`: where the panel is in its window, in pixels. `from`: what it
    /// opens out of, in pixels from its left end.
    pub fn new(
        gfx: &Gfx,
        look: Look,
        scale: f32,
        icons: &[&IconImage],
        corner: (f32, f32),
        from: f32,
    ) -> Result<Self> {
        let c = gfx.compositor.clone();
        let px = |v: f32| (v * scale).round();
        let grid = Grid::of(icons.len());
        let (width, height) = grid.size();
        let size = Vector2::new(px(width), px(height));
        let radius = RADIUS * scale;

        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        let panel = c.CreateContainerVisual()?;
        panel.SetSize(size)?;
        panel.SetOffset(Vector3::new(corner.0, corner.1, 0.0))?;
        panel.SetCenterPoint(Vector3::new(from, 0.0, 0.0))?;
        root.Children()?.InsertAtTop(&panel)?;
        let layers = panel.Children()?;
        layers.InsertAtTop(&shadow(gfx, size, radius, scale, look.light)?)?;
        let (glass, outlines) = Theme::control_center(gfx, look, size, radius, scale)?;
        for (outline, less) in outlines {
            outline.SetSize(Vector2::new(size.X - less, size.Y - less))?;
        }
        layers.InsertAtTop(&glass)?;

        let side = Vector2::new(px(CELL), px(CELL));
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetSize(side)?;
        shape.SetCornerRadius(Vector2::new(LIT_RADIUS * scale, LIT_RADIUS * scale))?;
        let fill = c.CreateSpriteShapeWithGeometry(&shape)?;
        let light = if look.light { 0 } else { 255 };
        fill.SetFillBrush(&c.CreateColorBrushWithColor(Color {
            A: if look.light { 20 } else { 38 },
            R: light,
            G: light,
            B: light,
        })?)?;
        let lit = c.CreateShapeVisual()?;
        lit.SetSize(side)?;
        lit.Shapes()?.Append(&fill)?;
        lit.SetIsVisible(false)?;
        layers.InsertAtTop(&lit)?;

        let inset = ((px(CELL) - px(ICON)) / 2.0).floor();
        let marks: Vec<Mark> = icons
            .iter()
            .enumerate()
            .map(|(index, &image)| {
                let (x, y) = grid.cell(index);
                Mark::Image {
                    image,
                    at: (px(x) + inset, px(y) + inset),
                    side: px(ICON),
                }
            })
            .collect();
        let picture = c.CreateSpriteVisual()?;
        picture.SetSize(size)?;
        picture.SetBrush(&gfx.menu_sheet(size.X, size.Y, &marks)?)?;
        layers.InsertAtTop(&picture)?;
        Ok(Self {
            c,
            root,
            panel,
            lit,
            grid,
            scale,
        })
    }

    pub fn root(&self) -> &ContainerVisual {
        &self.root
    }

    pub fn light(&self, index: Option<usize>) -> Result<()> {
        if let Some(index) = index {
            let (x, y) = self.grid.cell(index);
            let px = |v: f32| (v * self.scale).round();
            self.lit.SetOffset(Vector3::new(px(x), px(y), 0.0))?;
        }
        self.lit.SetIsVisible(index.is_some())?;
        Ok(())
    }

    pub fn open(&self) -> Result<()> {
        if !system::animations_enabled() {
            return Ok(());
        }
        // Past its size and back, a little.
        self.grow(FROM, 1.0, OPEN_MS, [(0.2, 1.2), (0.4, 1.0)])?;
        fade(&self.c, &self.panel, 0.0, 1.0, 120)
    }

    pub fn close(&self) -> Result<()> {
        self.grow(1.0, FROM, CLOSE_MS, [(0.4, 0.0), (1.0, 0.6)])?;
        fade(&self.c, &self.panel, 1.0, 0.0, CLOSE_MS - 20)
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
