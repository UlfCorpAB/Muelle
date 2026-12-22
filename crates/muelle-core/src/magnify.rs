//! Continuous model: the dock behaves like an elastic band stretching around
//! the cursor. Local stretch at distance `d` is `1 + a·f(d/R)`, where `f` is
//! the inverted *smoothstep* curve. Since `f` is a polynomial, accumulated
//! displacement has a closed form, so icons are positioned independently
//! without jumps or overlap.

use crate::layout::{ItemKind, Layout, Rect};

/// Magnification parameters, in the same units as [`Layout`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Magnifier {
    /// Distance from the cursor beyond which an icon no longer grows.
    pub range: f32,
    /// Scale of the icon directly under the cursor (1.0 = no magnification).
    pub max_scale: f32,
}

impl Magnifier {
    #[must_use]
    pub fn max_growth(&self) -> f32 {
        // 2·R·F(1), where F(1) = 1/2.
        (self.max_scale - 1.0) * self.range
    }
}

/// `f(d) = 1 − 3d² + 2d³`: 1 under the cursor, 0 from `d = 1` onward.
fn falloff(d: f32) -> f32 {
    let d = d.abs().min(1.0);
    1.0 - 3.0 * d * d + 2.0 * d * d * d
}

/// Integral of `falloff` from 0 to `u`, odd and clamped at ±1/2.
fn falloff_integral(u: f32) -> f32 {
    let d = u.abs().min(1.0);
    (d - d * d * d + d * d * d * d / 2.0).copysign(u)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Magnified {
    /// Left glass edge; expansion extends outward from zero.
    pub left: f32,
    /// Right glass edge; expansion extends outward from the resting width.
    pub right: f32,
    pub rects: Vec<Rect>,
    /// The first slot of the drawer and where the drawer starts, if there is
    /// one (see [`crate::layout::Drawer`]).
    pub drawer: Option<(usize, f32)>,
}

impl Magnified {
    /// Index of the icon under coordinate `x`, including half of each adjacent gap.
    #[must_use]
    pub fn icon_at(&self, layout: &Layout, x: f32, gap: f32) -> Option<usize> {
        self.rects
            .iter()
            .zip(&layout.slots)
            .position(|(rect, slot)| {
                slot.kind == ItemKind::Icon
                    && x >= rect.x - gap / 2.0
                    && x < rect.x + rect.width + gap / 2.0
            })
    }

    /// Where the button at the glass's trailing end is, if it has one (see
    /// [`Layout::end_button`]). It moves with that end and keeps its size.
    #[must_use]
    pub fn end_button(&self, layout: &Layout) -> Option<Rect> {
        (layout.end_button > 0.0).then_some(Rect {
            x: self.right - layout.end_button,
            y: 0.0,
            width: layout.end_button,
            height: layout.height,
        })
    }

    /// Whether `along` is on the drawer or the button's free end past it.
    #[must_use]
    pub fn in_drawer(&self, along: f32) -> bool {
        self.drawer.is_some_and(|(_, start)| along >= start)
    }

    /// How much of the slot at `index` has come out of the drawer: 1 once
    /// all of it has, and for every slot that is not in it.
    #[must_use]
    pub fn emerged(&self, index: usize) -> f32 {
        match (self.drawer, self.rects.get(index)) {
            (Some((first, start)), Some(rect)) if index >= first && rect.width > 0.0 => {
                let half = rect.width / 2.0;
                ((rect.x + half - start) / half).clamp(0.0, 1.0)
            }
            _ => 1.0,
        }
    }

    /// Whether the point `(along, across)` is on that button. `halo` is how
    /// far past the glass it still counts; toward the screen edge it always
    /// does, as for the icons, so the strip under the dock works too.
    #[must_use]
    pub fn on_end_button(&self, layout: &Layout, (along, across): (f32, f32), halo: f32) -> bool {
        self.end_button(layout).is_some_and(|button| {
            along >= button.x && along < button.x + button.width + halo && across >= -halo
        })
    }
}

/// - `cursor`: horizontal cursor position relative to the resting dock's left edge.
/// - `amount`: 0.0 = resting, 1.0 = full effect (animated on entry and exit).
///
/// Icons grow from their base; dividers only move. Both dock ends expand equally,
/// keeping the dock centered.
///
/// A drawer on its way out slides from behind the end button's inner side with
/// the button, its last icon first; the rest of the dock moves only by its
/// `lean`. Shut, everything is where it is without the drawer.
#[must_use]
pub fn magnify(layout: &Layout, cursor: f32, amount: f32, magnifier: &Magnifier) -> Magnified {
    let strength = if layout.slots.is_empty() {
        0.0
    } else {
        (magnifier.max_scale - 1.0) * amount
    };
    let range = magnifier.range.max(f32::EPSILON);
    let lean = layout
        .drawer
        .map_or(0.0, |drawer| drawer.lean * drawer.open);
    let cursor = cursor + lean;
    let shift_of = |x: f32| strength * range * falloff_integral((x - cursor) / range);

    let (shift_left, shift_right) = (shift_of(0.0), shift_of(layout.elastic_width));
    // The end the dock is centred by goes with the drawer.
    let shift_end = layout.drawer.map_or(shift_right, |drawer| {
        mix(shift_of(drawer.start), shift_right, drawer.open)
    });
    let centering = -(shift_left + shift_end) / 2.0 - lean;

    let mut rects: Vec<Rect> = layout
        .slots
        .iter()
        .map(|slot| {
            let rest = slot.rect;
            let rest_center = rest.x + rest.width / 2.0;
            let center = rest_center + shift_of(rest_center) + centering;
            let scale = match slot.kind {
                ItemKind::Icon => 1.0 + strength * falloff((rest_center - cursor) / range),
                ItemKind::Separator => 1.0,
            };
            let (width, height) = (rest.width * scale, rest.height * scale);
            Rect {
                x: center - width / 2.0,
                y: rest.y + rest.height - height,
                width,
                height,
            }
        })
        .collect();

    let mut right = layout.width + shift_right + centering;
    let drawer = layout.drawer.map(|drawer| {
        let start = drawer.start + shift_of(drawer.start) + centering;
        let shut = start + layout.end_button;
        // What is still inside.
        let inside = (right - shut) * (1.0 - drawer.open);
        right -= inside;
        for rect in rects.iter_mut().skip(drawer.first) {
            rect.x -= inside;
        }
        (drawer.first, start)
    });
    Magnified {
        left: shift_left + centering,
        right,
        rects,
        drawer,
    }
}

/// From `a` at 0 to `b` at 1.
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Metrics, layout};

    const M: Metrics = Metrics::DEFAULT;
    const MAGNIFIER: Magnifier = Magnifier {
        range: 210.0,
        max_scale: 1.6,
    };

    fn dock(icons: usize) -> Layout {
        layout(&vec![ItemKind::Icon; icons], &M)
    }

    fn center(rect: &Rect) -> f32 {
        rect.x + rect.width / 2.0
    }

    #[test]
    fn magnify_should_return_rest_layout_when_amount_is_zero() {
        let rest = dock(8);
        let result = magnify(&rest, 100.0, 0.0, &MAGNIFIER);
        let expected: Vec<Rect> = rest.slots.iter().map(|slot| slot.rect).collect();
        assert_eq!(result.rects, expected);
    }

    #[test]
    fn magnify_should_reach_max_scale_on_icon_under_cursor() {
        let rest = dock(8);
        let cursor = center(&rest.slots[3].rect);
        let result = magnify(&rest, cursor, 1.0, &MAGNIFIER);
        assert!((result.rects[3].width - M.icon * 1.6).abs() < 1e-3);
    }

    #[test]
    fn magnify_should_leave_icons_beyond_range_at_rest_size() {
        let rest = dock(12);
        let result = magnify(&rest, center(&rest.slots[0].rect), 1.0, &MAGNIFIER);
        assert_eq!(result.rects[11].width, M.icon);
    }

    #[test]
    fn magnify_should_keep_icon_bases_on_the_same_line() {
        let rest = dock(8);
        let result = magnify(&rest, 150.0, 1.0, &MAGNIFIER);
        let base = M.padding + M.icon;
        assert!(
            result
                .rects
                .iter()
                .all(|r| (r.y + r.height - base).abs() < 1e-3)
        );
    }

    #[test]
    fn magnify_should_never_overlap_neighbouring_icons() {
        let rest = dock(12);
        let overlaps = (0..=rest.width as usize).step_by(7).any(|cursor| {
            let result = magnify(&rest, cursor as f32, 1.0, &MAGNIFIER);
            result
                .rects
                .windows(2)
                .any(|pair| pair[0].x + pair[0].width > pair[1].x)
        });
        assert!(!overlaps);
    }

    #[test]
    fn magnify_should_grow_both_edges_equally() {
        let rest = dock(12);
        let result = magnify(&rest, 137.0, 1.0, &MAGNIFIER);
        assert!((-result.left - (result.right - rest.width)).abs() < 1e-3);
    }

    #[test]
    fn magnify_should_keep_width_constant_while_cursor_is_far_from_edges() {
        let rest = dock(12);
        let width = |cursor: f32| {
            let result = magnify(&rest, cursor, 1.0, &MAGNIFIER);
            result.right - result.left
        };
        let middle = rest.width / 2.0;
        assert!((width(middle) - width(middle + 40.0)).abs() < 1e-3);
    }

    #[test]
    fn max_growth_should_match_width_gain_with_cursor_in_the_middle() {
        let rest = dock(12);
        let result = magnify(&rest, rest.width / 2.0, 1.0, &MAGNIFIER);
        let gain = result.right - result.left - rest.width;
        assert!((gain - MAGNIFIER.max_growth()).abs() < 1e-3);
    }

    #[test]
    fn icon_at_should_find_the_magnified_icon_under_cursor() {
        let rest = dock(8);
        let cursor = center(&rest.slots[5].rect);
        let result = magnify(&rest, cursor, 1.0, &MAGNIFIER);
        let under = center(&result.rects[5]);
        assert_eq!(result.icon_at(&rest, under, M.gap), Some(5));
    }

    #[test]
    fn icon_at_should_ignore_separators() {
        let rest = layout(&[ItemKind::Icon, ItemKind::Separator, ItemKind::Icon], &M);
        let result = magnify(&rest, 0.0, 0.0, &MAGNIFIER);
        let on_line = center(&result.rects[1]);
        assert_eq!(result.icon_at(&rest, on_line, 0.0), None);
    }

    fn dock_with_button(icons: usize, length: f32) -> Layout {
        let mut dock = dock(icons);
        dock.add_end_button(length);
        dock
    }

    #[test]
    fn the_end_button_should_not_change_the_wave_nor_its_own_size() {
        let (plain, button) = (dock(10), dock_with_button(10, 24.0));
        for cursor in (0..=button.width as usize).step_by(7) {
            for amount in [0.0, 0.4, 1.0] {
                let with = magnify(&button, cursor as f32, amount, &MAGNIFIER);
                let without = magnify(&plain, cursor as f32, amount, &MAGNIFIER);
                assert_eq!(with.rects, without.rects);
                assert_eq!(with.left, without.left);
                let rect = with.end_button(&button).unwrap_or(Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 0.0,
                    height: 0.0,
                });
                assert_eq!((rect.width, rect.height), (24.0, button.height));
                // It is the glass's end, right after the icons' part of it.
                assert!((rect.x - without.right).abs() < 1e-3);
                assert!((rect.x + rect.width - with.right).abs() < 1e-3);
            }
        }
    }

    /// A dock with a button and a drawer of `apps`, `open` of the way out.
    fn dock_with_drawer(icons: usize, apps: usize, open: f32, lean: f32) -> Layout {
        let mut result = dock(icons);
        result.add_drawer(apps, &M);
        result.add_end_button(24.0);
        if let Some(drawer) = &mut result.drawer {
            (drawer.open, drawer.lean) = (open, lean);
        }
        result
    }

    #[test]
    fn a_shut_drawer_should_not_show_nor_move_anything() {
        let plain = dock_with_button(8, 24.0);
        for lean in [0.0, 60.0] {
            let shut = dock_with_drawer(8, 4, 0.0, lean);
            for (cursor, amount) in [(0.0, 0.0), (140.0, 1.0), (plain.elastic_width, 0.6)] {
                let expected = magnify(&plain, cursor, amount, &MAGNIFIER);
                let result = magnify(&shut, cursor, amount, &MAGNIFIER);
                assert!((result.left - expected.left).abs() < 1e-3);
                assert!((result.right - expected.right).abs() < 1e-3);
                assert_eq!(result.rects[..8], expected.rects[..]);
                assert!((8..12).all(|index| result.emerged(index) == 0.0));
                assert_eq!(result.icon_at(&shut, cursor, M.gap), {
                    expected.icon_at(&plain, cursor, M.gap)
                });
            }
        }
    }

    #[test]
    fn an_open_drawer_should_carry_on_the_row_and_its_magnification() {
        let open = dock_with_drawer(8, 4, 1.0, 0.0);
        let rest = magnify(&open, 0.0, 0.0, &MAGNIFIER);
        let slots: Vec<Rect> = open.slots.iter().map(|slot| slot.rect).collect();
        assert_eq!(rest.rects, slots);
        assert_eq!((rest.left, rest.right), (0.0, open.width));
        assert!((0..12).all(|index| rest.emerged(index) == 1.0));
        let cursor = center(&open.slots[9].rect);
        let result = magnify(&open, cursor, 1.0, &MAGNIFIER);
        assert!((result.rects[9].width - M.icon * 1.6).abs() < 1e-3);
        assert!((0..12).all(|index| result.emerged(index) == 1.0));
        assert!((-result.left - (result.right - open.width)).abs() < 1e-3);
    }

    #[test]
    fn a_drawer_should_slide_out_steadily_with_the_button_at_its_end() {
        for amount in [0.0, 1.0] {
            let mut before = f32::MIN;
            for step in 0..=20 {
                let layout = dock_with_drawer(8, 4, step as f32 / 20.0, 0.0);
                let state = magnify(&layout, 300.0, amount, &MAGNIFIER);
                assert!(state.right > before, "step {step}");
                before = state.right;
                let seam = state.drawer.map_or(f32::NAN, |(_, start)| start);
                let button = state.end_button(&layout).map_or(f32::NAN, |rect| rect.x);
                assert!(button >= seam - 1e-3, "{button} {seam}");
                // The last icon leads and none passes the button.
                let last = state.rects[11];
                assert!(last.x + last.width <= button + 1e-3);
                let out: Vec<f32> = (8..12).map(|index| state.emerged(index)).collect();
                assert!(out.windows(2).all(|pair| pair[0] <= pair[1]), "{out:?}");
            }
        }
    }

    #[test]
    fn a_dock_without_room_should_lean_back_by_as_much_as_it_needs() {
        let open = dock_with_drawer(8, 4, 1.0, 70.0);
        let state = magnify(&open, 0.0, 0.0, &MAGNIFIER);
        assert_eq!((state.left, state.right), (-70.0, open.width - 70.0));
        // The wave stays under the pointer on the dock as it is drawn.
        let along = center(&state.rects[3]);
        let result = magnify(&open, along, 1.0, &MAGNIFIER);
        assert!((result.rects[3].width - M.icon * 1.6).abs() < 1e-3);
    }

    #[test]
    fn a_dock_without_an_end_button_should_have_none_to_hit() {
        let rest = dock(4);
        let result = magnify(&rest, 0.0, 0.0, &MAGNIFIER);
        assert_eq!(result.end_button(&rest), None);
        assert!(!result.on_end_button(&rest, (rest.width - 1.0, 10.0), 5.0));
    }

    #[test]
    fn the_end_button_should_be_hit_on_its_glass_and_never_with_an_icon() {
        // Compact, normal and spacious spacing.
        for (gap, padding) in [(8.0, 6.0), (12.0, 9.0), (16.0, 12.0)] {
            let metrics = Metrics { gap, padding, ..M };
            let mut rest = layout(&[ItemKind::Icon; 6], &metrics);
            rest.add_end_button(24.0);
            let middle = rest.height / 2.0;
            for (cursor, amount) in [(0.0, 0.0), (rest.elastic_width, 1.0), (150.0, 0.5)] {
                let state = magnify(&rest, cursor, amount, &MAGNIFIER);
                let start = state.right - 24.0;
                assert!(!state.on_end_button(&rest, (start - 0.5, middle), 5.0));
                assert!(state.on_end_button(&rest, (start + 0.5, middle), 5.0));
                assert!(state.on_end_button(&rest, (state.right + 4.0, middle), 5.0));
                assert!(!state.on_end_button(&rest, (state.right + 6.0, middle), 5.0));
                // Down to the screen edge, but not up where icons grow.
                assert!(state.on_end_button(&rest, (start + 12.0, rest.height + 20.0), 5.0));
                assert!(!state.on_end_button(&rest, (start + 12.0, -6.0), 5.0));
                for step in 0..60 {
                    let along = start - 30.0 + step as f32;
                    assert!(
                        !(state.on_end_button(&rest, (along, middle), 5.0)
                            && state.icon_at(&rest, along, gap).is_some())
                    );
                }
            }
        }
    }
}
