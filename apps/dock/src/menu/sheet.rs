//! One menu on the screen: its glass, the picture of its rows, and the
//! highlight under the pointer.
use super::{
    MenuItem, Picture,
    plan::{Kind, MORE, Need, Plan, plan},
    strip_mnemonic,
    style::{Inks, Line, Measures, MenuStyle, SignPlace},
};
use crate::{
    appearance::Look,
    gfx::{
        Gfx,
        menu::{Mark, Sign, Words},
    },
    scene::Theme,
};
use anyhow::Result;
use muelle_shell::icons::IconImage;
use windows::{
    UI::Composition::{ContainerVisual, InsetClip, ShapeVisual, SpriteVisual},
    Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
    core::h,
};
use windows_numerics::{Vector2, Vector3};

/// Room for the shadow around a menu, in logical pixels: at the sides, above
/// and under it.
pub const ROOM: (f32, f32, f32) = (36.0, 24.0, 46.0);
/// The gray that white glyphs take on a light menu, near the text's.
const DARK_GLYPH: u8 = 0x1F;
/// How long a phone menu takes to come up to its size.
const GROW_MS: u64 = 110;

pub struct Row {
    pub command: Option<u32>,
    /// It opens another menu.
    pub more: bool,
    pub enabled: bool,
    pub mnemonic: Option<char>,
    pub top: f32,
    pub height: f32,
}

pub struct Sheet {
    pub root: ContainerVisual,
    panel: ContainerVisual,
    /// Everything that scrolls.
    layer: ContainerVisual,
    highlight: ShapeVisual,
    /// The rows as they are over the highlight, showing only the one there.
    over: Option<(SpriteVisual, InsetClip)>,
    pub rows: Vec<Row>,
    hot: Option<usize>,
    /// In pixels: what shows of it, and all of it.
    pub width: f32,
    pub height: f32,
    whole: f32,
    scroll: f32,
    pad: f32,
}

/// A row's texts, laid out.
#[derive(Default)]
struct Texts {
    label: Option<Words>,
    hint: Option<Words>,
}

impl Sheet {
    /// `items` in `style`, at most `most` pixels tall.
    pub fn new(
        gfx: &Gfx,
        items: &[MenuItem],
        style: MenuStyle,
        look: Look,
        scale: f32,
        most: f32,
    ) -> Result<Self> {
        let m = style.measures();
        let inks = style.inks(look.light);
        let texts = items
            .iter()
            .map(|item| write(gfx, item, &m, scale))
            .collect::<Result<Vec<_>>>()?;
        let needs: Vec<Need> = items
            .iter()
            .zip(&texts)
            .map(|(item, texts)| need(item, texts))
            .collect();
        let plan = plan(&needs, &m, scale, most);
        let (width, height) = (plan.width, plan.height.min(most).floor());

        let c = &gfx.compositor;
        let radius = m.radius * scale;
        let size = Vector2::new(width, height);
        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        let panel = c.CreateContainerVisual()?;
        panel.SetSize(size)?;
        let px = |v: f32| (v * scale).round();
        panel.SetOffset(Vector3::new(px(ROOM.0), px(ROOM.1), 0.0))?;
        root.Children()?.InsertAtTop(&panel)?;
        let layers = panel.Children()?;
        layers.InsertAtTop(&crate::scene::shadow(gfx, size, radius, scale, look.light)?)?;
        layers.InsertAtTop(&Theme::menu(gfx, look, inks.glass, size, radius, scale)?)?;

        // The highlight and the texts, in the menu's own shape; within the
        // glass's two hairlines, which go all the way round.
        let edge = (2.0 * scale.max(1.0)).ceil();
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetOffset(Vector2::new(edge, edge))?;
        shape.SetSize(Vector2::new(width - 2.0 * edge, height - 2.0 * edge))?;
        shape.SetCornerRadius(Vector2::new(radius - edge, radius - edge))?;
        let opening = c.CreateContainerVisual()?;
        opening.SetSize(size)?;
        opening.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        layers.InsertAtTop(&opening)?;
        let layer = c.CreateContainerVisual()?;
        opening.Children()?.InsertAtTop(&layer)?;

        let sprite = |ink: Option<D2D1_COLOR_F>| -> Result<SpriteVisual> {
            let mut marks = Vec::new();
            let page = Page {
                items,
                texts: &texts,
                plan: &plan,
                m: &m,
                inks: &inks,
                over: ink,
                light: look.light,
                scale,
            };
            let tinted = page.tinted();
            page.draw(&tinted, &mut marks);
            let sprite = c.CreateSpriteVisual()?;
            sprite.SetBrush(&gfx.menu_sheet(width, plan.height, &marks)?)?;
            sprite.SetSize(Vector2::new(width, plan.height))?;
            Ok(sprite)
        };
        let rows_picture = sprite(None)?;
        let highlight = c.CreateShapeVisual()?;
        let row = plan
            .rows
            .iter()
            .zip(&needs)
            .find(|(_, need)| need.kind == Kind::Row)
            .map_or(0.0, |((_, height), _)| *height);
        let pad = if m.highlight.is_some() {
            px(m.pad)
        } else {
            0.0
        };
        let lit = c.CreateRoundedRectangleGeometry()?;
        lit.SetSize(Vector2::new(width - 2.0 * pad, row))?;
        let corner = m.highlight.unwrap_or(0.0).min(m.row / 2.0) * scale;
        lit.SetCornerRadius(Vector2::new(corner, corner))?;
        let fill = c.CreateSpriteShapeWithGeometry(&lit)?;
        fill.SetFillBrush(&c.CreateColorBrushWithColor(inks.highlight)?)?;
        highlight.Shapes()?.Append(&fill)?;
        highlight.SetSize(Vector2::new(width, row))?;
        highlight.SetIsVisible(false)?;

        let stack = layer.Children()?;
        let over = match inks.over {
            // It hides the texts, and has its own over it.
            Some(ink) => {
                stack.InsertAtTop(&rows_picture)?;
                stack.InsertAtTop(&highlight)?;
                let over = sprite(Some(ink))?;
                over.SetIsVisible(false)?;
                let clip = c.CreateInsetClip()?;
                over.SetClip(&clip)?;
                stack.InsertAtTop(&over)?;
                Some((over, clip))
            }
            None => {
                stack.InsertAtTop(&highlight)?;
                stack.InsertAtTop(&rows_picture)?;
                None
            }
        };
        if style == MenuStyle::Phone && muelle_shell::system::animations_enabled() {
            grow(&panel, size)?;
        }

        let rows = items
            .iter()
            .zip(&plan.rows)
            .map(|(item, &(top, height))| {
                let (command, more, enabled, label) = match item {
                    MenuItem::Action {
                        command,
                        enabled,
                        label,
                        ..
                    } => (Some(*command), false, *enabled, label.as_str()),
                    MenuItem::Submenu { enabled, label, .. } => {
                        (None, true, *enabled, label.as_str())
                    }
                    MenuItem::Header(_) | MenuItem::Separator => (None, false, false, ""),
                };
                Row {
                    command,
                    more,
                    enabled,
                    mnemonic: strip_mnemonic(label).1,
                    top,
                    height,
                }
            })
            .collect();
        Ok(Self {
            root,
            panel,
            layer,
            highlight,
            over,
            rows,
            hot: None,
            width,
            height,
            whole: plan.height,
            scroll: 0.0,
            pad,
        })
    }

    pub fn hot(&self) -> Option<usize> {
        self.hot
    }

    /// The row at a height on the menu that can be chosen.
    pub fn row_at(&self, y: f32) -> Option<usize> {
        let y = y + self.scroll;
        self.rows
            .iter()
            .position(|row| row.enabled && y >= row.top && y < row.top + row.height)
    }

    /// Where a row shows, from the menu's top.
    pub fn shown_at(&self, row: usize) -> f32 {
        self.rows[row].top - self.scroll
    }

    pub fn set_hot(&mut self, hot: Option<usize>) -> Result<()> {
        if hot == self.hot {
            return Ok(());
        }
        self.hot = hot;
        let row = hot.and_then(|index| self.rows.get(index));
        self.highlight.SetIsVisible(row.is_some())?;
        if let Some((over, clip)) = &self.over {
            over.SetIsVisible(row.is_some())?;
            if let Some(row) = row {
                clip.SetTopInset(row.top)?;
                clip.SetBottomInset(self.whole - row.top - row.height)?;
            }
        }
        if let Some(row) = row {
            self.highlight
                .SetOffset(Vector3::new(self.pad, row.top, 0.0))?;
        }
        Ok(())
    }

    /// Moves the rows by so many pixels, as far as there are any.
    pub fn scroll(&mut self, by: f32) -> Result<()> {
        let to = (self.scroll + by)
            .clamp(0.0, self.whole - self.height)
            .round();
        if to != self.scroll {
            self.scroll = to;
            self.layer.SetOffset(Vector3::new(0.0, -to, 0.0))?;
        }
        Ok(())
    }

    /// Scrolls until the highlighted row shows.
    pub fn show_hot(&mut self) -> Result<()> {
        let Some(row) = self.hot.and_then(|index| self.rows.get(index)) else {
            return Ok(());
        };
        let (above, below) = (
            row.top - self.scroll,
            row.top + row.height - self.scroll - self.height,
        );
        if above < 0.0 {
            self.scroll(above)
        } else if below > 0.0 {
            self.scroll(below)
        } else {
            Ok(())
        }
    }

    /// From where it opens, for it to grow out of there.
    pub fn grow_from(&self, x: f32, y: f32) -> Result<()> {
        self.panel.SetCenterPoint(Vector3::new(
            x.clamp(0.0, self.width),
            y.clamp(0.0, self.height),
            0.0,
        ))?;
        Ok(())
    }
}

/// On the compositor, and never in the way of a click: the menu is whole and
/// can be used from the first moment.
fn grow(panel: &ContainerVisual, size: Vector2) -> Result<()> {
    let c = panel.Compositor()?;
    panel.SetCenterPoint(Vector3::new(size.X / 2.0, size.Y, 0.0))?;
    let ease = c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.8), Vector2::new(0.3, 1.0))?;
    let grow = c.CreateVector3KeyFrameAnimation()?;
    grow.SetDuration(std::time::Duration::from_millis(GROW_MS).into())?;
    grow.InsertKeyFrame(0.0, Vector3::new(0.93, 0.93, 1.0))?;
    grow.InsertKeyFrameWithEasingFunction(1.0, Vector3::new(1.0, 1.0, 1.0), &ease)?;
    panel.StartAnimation(h!("Scale"), &grow)?;
    Ok(())
}

/// A label's text, and the keys that do the same, which programs write after
/// a tab.
fn halves(label: &str) -> (&str, Option<&str>) {
    match label.split_once('\t') {
        Some((label, keys)) => (label, Some(keys.trim()).filter(|keys| !keys.is_empty())),
        None => (label, None),
    }
}

fn write(gfx: &Gfx, item: &MenuItem, m: &Measures, scale: f32) -> Result<Texts> {
    let px = |v: f32| (v * scale).round();
    // Rows can be lowered: their texts are laid out one pixel tall, with
    // their middle there, and are placed by it.
    let words = |text: &str, size: f32, weight| gfx.menu_words(text, size * scale, weight, 0.0);
    Ok(match item {
        MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } => {
            let (label, hint) = halves(label);
            Texts {
                label: Some(words(&strip_mnemonic(label).0, m.text, m.weight)?),
                hint: hint.map(|keys| words(keys, m.text, m.weight)).transpose()?,
            }
        }
        MenuItem::Header(title) => Texts {
            label: Some(words(title, m.header_size, 600)?),
            hint: None,
        },
        MenuItem::Separator => {
            debug_assert!(px(m.divider) >= 1.0);
            Texts::default()
        }
    })
}

fn need(item: &MenuItem, texts: &Texts) -> Need {
    let width = |words: &Option<Words>| words.as_ref().map_or(0.0, |words| words.width);
    let (picture, ticked, more) = match item {
        MenuItem::Action { icon, checked, .. } => (icon.is_some(), *checked, false),
        MenuItem::Submenu { .. } => (false, false, true),
        MenuItem::Header(_) | MenuItem::Separator => (false, false, false),
    };
    Need {
        kind: Kind::of(item),
        text: width(&texts.label),
        hint: width(&texts.hint),
        picture,
        ticked,
        more,
    }
}

/// What the picture of a menu is painted from.
struct Page<'a> {
    items: &'a [MenuItem],
    texts: &'a [Texts],
    plan: &'a Plan,
    m: &'a Measures,
    inks: &'a Inks,
    /// Everything in this colour: the rows as they are over the highlight.
    over: Option<D2D1_COLOR_F>,
    light: bool,
    scale: f32,
}

impl<'a> Page<'a> {
    /// White glyphs made for a dark taskbar (Edge's tasks) take the text's
    /// ink on a light menu; over the highlight they stay white.
    fn tinted(&self) -> Vec<Option<IconImage>> {
        self.items
            .iter()
            .map(|item| match item {
                MenuItem::Action {
                    icon: Some(Picture::Image(image)),
                    ..
                } if self.light && self.over.is_none() && is_white_glyph(image) => {
                    Some(tinted(image, DARK_GLYPH))
                }
                _ => None,
            })
            .collect()
    }

    fn draw(&self, tinted: &'a [Option<IconImage>], marks: &mut Vec<Mark<'a>>) {
        let px = |v: f32| (v * self.scale).round();
        let line = self.scale.max(1.0).floor();
        let mut after_row = false;
        for (index, item) in self.items.iter().enumerate() {
            let (top, height) = self.plan.rows[index];
            let middle = top + (height / 2.0).floor();
            let texts = &self.texts[index];
            match item {
                MenuItem::Separator if self.over.is_none() => {
                    let (at, size, ink) = match self.m.divider_line {
                        Line::Thin(inset) => (
                            (px(inset), middle),
                            (self.plan.width - 2.0 * px(inset), line),
                            self.inks.line,
                        ),
                        Line::Whole => ((0.0, top), (self.plan.width, height), self.inks.divider),
                    };
                    marks.push(Mark::Fill { at, size, ink });
                }
                MenuItem::Separator => {}
                MenuItem::Header(_) => {
                    if let (Some(words), None) = (&texts.label, self.over) {
                        marks.push(Mark::Words {
                            words,
                            // Low in its row, near the items it names.
                            at: (px(self.m.left), middle + px(2.0)),
                            ink: self.inks.soft,
                        });
                    }
                }
                MenuItem::Action { .. } | MenuItem::Submenu { .. } => {
                    if self.m.hairlines && after_row && self.over.is_none() {
                        marks.push(Mark::Fill {
                            at: (0.0, top),
                            size: (self.plan.width, line),
                            ink: self.inks.line,
                        });
                    }
                    self.row(item, texts, tinted[index].as_ref(), middle, marks);
                }
            }
            after_row = Kind::of(item) == Kind::Row;
        }
    }

    fn row(
        &self,
        item: &'a MenuItem,
        texts: &'a Texts,
        tinted: Option<&'a IconImage>,
        middle: f32,
        marks: &mut Vec<Mark<'a>>,
    ) {
        let px = |v: f32| (v * self.scale).round();
        let (icon, checked, enabled, more) = match item {
            MenuItem::Action {
                icon,
                checked,
                enabled,
                ..
            } => (icon.as_ref(), *checked, *enabled, false),
            MenuItem::Submenu { enabled, .. } => (None, false, *enabled, true),
            MenuItem::Header(_) | MenuItem::Separator => return,
        };
        let warns = matches!(icon, Some(Picture::Sign(sign)) if sign.warns());
        let ink = match self.over {
            Some(ink) => ink,
            None if !enabled => self.inks.off,
            None if warns => self.inks.warns,
            None => self.inks.text,
        };
        let soft = match self.over {
            Some(ink) => ink,
            None if !enabled => self.inks.off,
            None => self.inks.soft,
        };
        // Whole pixels: a symbol between two of them is blurred.
        let sign = |sign, x: f32, side: f32, ink| Mark::Sign {
            sign,
            at: (x.round(), (middle - side / 2.0).round()),
            side,
            ink,
        };
        let mut end = self.plan.end;
        if more {
            let side = px(MORE);
            marks.push(sign(Sign::More, end - side, side, soft));
            end -= side + px(12.0);
        }
        if let Some(icon) = icon {
            let side = px(self.m.sign);
            let x = match self.m.sign_place {
                SignPlace::Before(column, gap) => {
                    self.plan.text - px(gap) - ((px(column) + side) / 2.0).round()
                }
                SignPlace::After(_) => end - side,
            };
            match icon {
                Picture::Sign(which) => marks.push(sign(*which, x, side, ink)),
                Picture::Image(image) => marks.push(Mark::Image {
                    image: tinted.unwrap_or(image),
                    at: (x, (middle - side / 2.0).round()),
                    side,
                }),
            }
        }
        if checked {
            let side = px(11.0);
            marks.push(sign(Sign::Tick, px(self.m.tick) - side / 2.0, side, ink));
        }
        if let Some(words) = &texts.label {
            marks.push(Mark::Words {
                words,
                at: (self.plan.text, middle),
                ink,
            });
        }
        if let Some(words) = &texts.hint {
            marks.push(Mark::Words {
                words,
                at: (end - words.width, middle),
                ink: soft,
            });
        }
    }
}

/// `true` for an icon drawn in white only: every visible pixel near white.
/// Pixels are premultiplied, so white is each channel close to its alpha.
fn is_white_glyph(icon: &IconImage) -> bool {
    let visible: Vec<&[u8; 4]> = icon
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 32)
        .collect();
    !visible.is_empty()
        && visible.iter().all(|pixel| {
            let alpha = u16::from(pixel[3]);
            pixel[..3]
                .iter()
                .all(|&channel| u16::from(channel) * 255 >= alpha * 215)
        })
}

/// `icon` in one gray `value`, keeping its shape (alpha).
fn tinted(icon: &IconImage, value: u8) -> IconImage {
    let mut bgra = icon.bgra.clone();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        let channel = (u16::from(value) * u16::from(pixel[3]) / 255) as u8;
        pixel[..3].fill(channel);
    }
    IconImage {
        width: icon.width,
        height: icon.height,
        bgra,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(pixels: &[[u8; 4]]) -> IconImage {
        IconImage {
            width: pixels.len() as u32,
            height: 1,
            bgra: pixels.concat(),
        }
    }

    #[test]
    fn only_white_glyphs_are_tinted_and_keep_their_shape() {
        // Premultiplied: half-transparent white is 128 in every channel.
        let glyph = icon(&[[255, 255, 255, 255], [128, 128, 128, 128], [0, 0, 0, 0]]);
        assert!(is_white_glyph(&glyph));
        assert!(!is_white_glyph(&icon(&[
            [255, 255, 255, 255],
            [200, 40, 0, 255]
        ])));
        assert!(!is_white_glyph(&icon(&[[0, 0, 0, 0]])));
        let dark = tinted(&glyph, 0x1F);
        assert_eq!(dark.bgra[..4], [0x1F, 0x1F, 0x1F, 255]);
        assert_eq!(dark.bgra[7], 128);
        assert_eq!(dark.bgra[8..], [0, 0, 0, 0]);
    }

    #[test]
    fn keys_after_a_tab_should_not_be_part_of_the_label() {
        assert_eq!(halves("Quit\tCtrl+Q"), ("Quit", Some("Ctrl+Q")));
        assert_eq!(halves("Quit"), ("Quit", None));
        assert_eq!(halves("Quit\t"), ("Quit", None));
    }
}
