#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Icon,
    Separator,
}

/// Dock dimensions in caller-selected logical or physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub icon: f32,
    pub gap: f32,
    pub padding: f32,
    pub separator_width: f32,
    pub separator_margin: f32,
}

impl Metrics {
    pub const DEFAULT: Self = Self {
        icon: 48.0,
        // Windows icons fill their square; unlike macOS icons, they have no
        // built-in margin, so the dock provides the spacing.
        gap: 12.0,
        padding: 9.0,
        separator_width: 1.0,
        separator_margin: 7.0,
    };

    #[must_use]
    pub fn scaled(self, scale: f32) -> Self {
        Self {
            icon: self.icon * scale,
            gap: self.gap * scale,
            padding: self.padding * scale,
            // Keep the divider at least one pixel wide so it remains visible.
            separator_width: (self.separator_width * scale).max(1.0),
            separator_margin: self.separator_margin * scale,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub kind: ItemKind,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: f32,
    /// End of the elastic app strip. A fixed trailing widget adds to `width`
    /// without stretching its own space during icon magnification.
    pub elastic_width: f32,
    /// Length of the button that is the glass's own trailing end, the last
    /// part of `width`; 0 for none. Like a trailing widget, it never stretches.
    pub end_button: f32,
    /// The drawer the end button slides out of the glass, if it is out.
    pub drawer: Option<Drawer>,
    pub height: f32,
    pub slots: Vec<Slot>,
}

/// The last slots of the dock, between the end button's inner side and its
/// free end: the button stretches out of the glass and they come with it.
/// Shut, the dock is exactly as it is without the drawer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawer {
    /// Index of its first slot.
    pub first: usize,
    /// Where it starts: the dock's end without it, not counting the button.
    pub start: f32,
    /// How far out it is: 0 shut, 1 all the way.
    pub open: f32,
    /// How far the whole dock has moved back toward its start once the
    /// drawer is all the way out, where the display had no room for it.
    pub lean: f32,
}

/// The end button's length as a share of the dock's depth, unless rounder
/// corners need more (see [`end_button_length`]).
const END_BUTTON_LENGTH: f32 = 0.36;

/// How long the end button of a dock `depth` deep is, with corners of
/// `radius`. Never shorter than the corners, so that its inner side is a
/// straight line across the whole dock: with fully round ends it is the half
/// disc that ends a pill.
#[must_use]
pub fn end_button_length(depth: f32, radius: f32) -> f32 {
    (depth * END_BUTTON_LENGTH).max(radius)
}

impl Layout {
    /// Makes the glass `length` longer at its trailing end for a button that
    /// is part of it. Not a slot: the icons and their magnification stay as
    /// they are without it.
    pub fn add_end_button(&mut self, length: f32) {
        self.width += length;
        self.end_button += length;
    }

    /// Adds a drawer with `icons` after everything laid out so far, all the
    /// way out. The end button goes after it (see [`Self::add_end_button`]).
    pub fn add_drawer(&mut self, icons: usize, metrics: &Metrics) {
        if icons == 0 {
            return;
        }
        let (first, start) = (self.slots.len(), self.width);
        let step = metrics.icon + metrics.gap;
        self.slots.extend((0..icons).map(|index| Slot {
            kind: ItemKind::Icon,
            rect: Rect {
                x: start + metrics.padding + index as f32 * step,
                y: metrics.padding,
                width: metrics.icon,
                height: metrics.icon,
            },
        }));
        // Up to where the last icon stops answering the pointer: from there
        // on it is the button.
        self.width = start + metrics.padding + icons as f32 * step - metrics.gap / 2.0;
        self.elastic_width = self.width;
        self.drawer = Some(Drawer {
            first,
            start,
            open: 1.0,
            lean: 0.0,
        });
    }

    /// How long the dock is without its drawer.
    #[must_use]
    pub fn shut_width(&self) -> f32 {
        self.drawer
            .map_or(self.width, |drawer| drawer.start + self.end_button)
    }

    /// Where the icons end along the dock as it is drawn now, before
    /// magnification: past it there is only the end button.
    #[must_use]
    pub fn icons_end(&self) -> f32 {
        self.drawer.map_or(self.elastic_width, |drawer| {
            drawer.start + (self.elastic_width - drawer.start) * drawer.open
                - drawer.lean * drawer.open
        })
    }
}

/// ```
/// use muelle_core::layout::{ItemKind, Metrics, layout};
/// let result = layout(&[ItemKind::Icon, ItemKind::Icon], &Metrics::DEFAULT);
/// assert_eq!(result.width, 9.0 + 48.0 + 12.0 + 48.0 + 9.0);
/// ```
#[must_use]
pub fn layout(items: &[ItemKind], metrics: &Metrics) -> Layout {
    let m = metrics;
    let mut x = m.padding;
    let slots: Vec<Slot> = items
        .iter()
        .map(|&kind| {
            let rect = match kind {
                ItemKind::Icon => Rect {
                    x,
                    y: m.padding,
                    width: m.icon,
                    height: m.icon,
                },
                ItemKind::Separator => Rect {
                    x: x + m.separator_margin,
                    y: m.padding + m.icon * 0.1,
                    width: m.separator_width,
                    height: m.icon * 0.8,
                },
            };
            x += match kind {
                ItemKind::Icon => m.icon,
                ItemKind::Separator => m.separator_width + 2.0 * m.separator_margin,
            } + m.gap;
            Slot { kind, rect }
        })
        .collect();

    let content_end = if slots.is_empty() { x } else { x - m.gap };
    Layout {
        width: content_end + m.padding,
        elastic_width: content_end + m.padding,
        end_button: 0.0,
        drawer: None,
        height: m.icon + 2.0 * m.padding,
        slots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Metrics = Metrics::DEFAULT;

    #[test]
    fn layout_should_be_only_padding_when_empty() {
        let result = layout(&[], &M);
        assert_eq!(
            (result.width, result.height),
            (2.0 * M.padding, M.icon + 2.0 * M.padding)
        );
    }

    #[test]
    fn layout_should_not_add_trailing_gap_after_last_icon() {
        let result = layout(&[ItemKind::Icon; 3], &M);
        assert_eq!(result.width, 3.0 * M.icon + 2.0 * M.gap + 2.0 * M.padding);
    }

    #[test]
    fn layout_should_space_icons_by_icon_plus_gap() {
        let result = layout(&[ItemKind::Icon; 2], &M);
        assert_eq!(
            result.slots[1].rect.x - result.slots[0].rect.x,
            M.icon + M.gap
        );
    }

    #[test]
    fn layout_should_center_separator_line_in_its_slot() {
        let result = layout(&[ItemKind::Icon, ItemKind::Separator, ItemKind::Icon], &M);
        let (left, line, right) = (
            result.slots[0].rect,
            result.slots[1].rect,
            result.slots[2].rect,
        );
        assert_eq!(
            line.x - (left.x + left.width),
            right.x - (line.x + line.width)
        );
    }

    #[test]
    fn layout_should_keep_icons_inside_dock_height() {
        let result = layout(&[ItemKind::Icon], &M);
        let rect = result.slots[0].rect;
        assert_eq!(rect.y + rect.height + M.padding, result.height);
    }

    #[test]
    fn an_end_button_should_only_lengthen_the_glass() {
        let plain = layout(&[ItemKind::Icon; 3], &M);
        let mut result = plain.clone();
        result.add_end_button(24.0);
        assert_eq!(result.width, plain.width + 24.0);
        assert_eq!(result.end_button, 24.0);
        assert_eq!(
            (result.elastic_width, result.height, &result.slots),
            (plain.elastic_width, plain.height, &plain.slots)
        );
    }

    #[test]
    fn the_end_button_should_be_narrow_and_reach_past_the_round_corners() {
        for depth in [40.0, 66.0, 146.0] {
            // From square corners to fully round ends.
            for share in [0.0, 0.15, 0.3, 0.4, 0.5] {
                let radius = depth * share;
                let length = end_button_length(depth, radius);
                assert!(length >= radius && length > depth * 0.3);
                assert!(length <= depth * 0.5 + 1e-3);
            }
            assert_eq!(end_button_length(depth, depth * 0.5), depth * 0.5);
        }
    }

    #[test]
    fn a_drawer_should_leave_the_rest_of_the_dock_where_it_was() {
        let plain = layout(&[ItemKind::Icon, ItemKind::Separator, ItemKind::Icon], &M);
        let mut result = plain.clone();
        result.add_drawer(2, &M);
        result.add_end_button(24.0);
        assert_eq!(result.slots[..3], plain.slots[..]);
        assert_eq!(
            result.drawer.map(|drawer| (drawer.first, drawer.start)),
            Some((3, plain.width))
        );
        // Its icons are spaced as the others, as far from the seam as the
        // dock's own icons are from its edge.
        assert_eq!(result.slots[3].rect.x, plain.width + M.padding);
        assert_eq!(
            result.slots[4].rect.x - result.slots[3].rect.x,
            M.icon + M.gap
        );
        // The button's free end follows, past the last icon's half gap.
        let last = result.slots[4].rect;
        assert_eq!(result.elastic_width, last.x + last.width + M.gap / 2.0);
        assert_eq!(result.width, result.elastic_width + 24.0);
    }

    #[test]
    fn a_drawer_without_icons_should_not_be_there() {
        let mut result = layout(&[ItemKind::Icon; 2], &M);
        let plain = result.clone();
        result.add_drawer(0, &M);
        assert_eq!(result, plain);
    }

    #[test]
    fn the_icons_end_should_follow_the_drawer() {
        let mut result = layout(&[ItemKind::Icon; 2], &M);
        let shut = result.icons_end();
        assert_eq!(shut, result.width);
        result.add_drawer(3, &M);
        assert_eq!(result.icons_end(), result.elastic_width);
        if let Some(drawer) = &mut result.drawer {
            (drawer.open, drawer.lean) = (0.0, 40.0);
        }
        assert_eq!(result.icons_end(), shut);
        if let Some(drawer) = &mut result.drawer {
            drawer.open = 1.0;
        }
        assert_eq!(result.icons_end(), result.elastic_width - 40.0);
    }

    #[test]
    fn scaled_should_keep_separator_at_least_one_pixel() {
        assert_eq!(M.scaled(0.5).separator_width, 1.0);
    }
}
