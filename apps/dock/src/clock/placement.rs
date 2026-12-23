//! Where the desktop clock goes: as far from the nearest edges of the work
//! area as the user left it, lined up with a grid that starts at those edges.

use muelle_config::{ClockEdge, ClockGap, ClockPlace};

/// Kept free between the clock and the edges, in logical pixels.
const MARGIN: f32 = 24.0;
/// Between two places the clock can be dropped at, in logical pixels.
const STEP: f32 = 32.0;

/// The part of a display that windows may use, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// Physical pixels per logical one.
    pub scale: f32,
}

/// The top right corner of the primary display: Windows fills the desktop
/// with icons from the top left.
#[must_use]
pub fn initial() -> ClockPlace {
    let gap = |from| ClockGap {
        from,
        gap: MARGIN as u32,
    };
    ClockPlace {
        display: None,
        x: gap(ClockEdge::End),
        y: gap(ClockEdge::Start),
    }
}

/// The top left corner of a clock `side` pixels wide left at `x`, `y`.
#[must_use]
pub fn corner(x: ClockGap, y: ClockGap, side: i32, area: Area) -> (i32, i32) {
    let along = |place: ClockGap, start: i32, end: i32| {
        let room = (end - start - side).max(0);
        let gap = (place.gap as f32 * area.scale).round() as i32;
        let offset = match place.from {
            ClockEdge::Start => gap,
            ClockEdge::Center => room / 2,
            ClockEdge::End => room - gap,
        };
        start + offset.clamp(0, room)
    };
    (
        along(x, area.left, area.right),
        along(y, area.top, area.bottom),
    )
}

/// The place in the grid nearest to a clock dropped with its corner at `at`.
#[must_use]
pub fn nearest(at: (i32, i32), side: i32, area: Area) -> (ClockGap, ClockGap) {
    let along = |at: i32, start: i32, end: i32| {
        let room = (end - start - side) as f32 / area.scale;
        let offset = (at - start) as f32 / area.scale;
        let middle = room / 2.0;
        let (from, distance) = if offset <= middle {
            (ClockEdge::Start, offset)
        } else {
            (ClockEdge::End, room - offset)
        };
        let steps = ((distance - MARGIN) / STEP).round().max(0.0);
        let gap = MARGIN + steps * STEP;
        // The centre is a place of its own, wherever the grid falls.
        if gap >= middle || middle - distance < (gap - distance).abs() {
            return ClockGap {
                from: ClockEdge::Center,
                gap: 0,
            };
        }
        ClockGap {
            from,
            gap: gap as u32,
        }
    };
    (
        along(at.0, area.left, area.right),
        along(at.1, area.top, area.bottom),
    )
}

/// The corner of a clock being dragged to `at`, kept whole in `area`.
#[must_use]
pub fn within(at: (i32, i32), side: i32, area: Area) -> (i32, i32) {
    let along = |at: i32, start: i32, end: i32| at.clamp(start, (end - side).max(start));
    (
        along(at.0, area.left, area.right),
        along(at.1, area.top, area.bottom),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: i32 = 160;
    const DESKTOP: Area = Area {
        left: 0,
        top: 30,
        right: 2560,
        bottom: 1440,
        scale: 1.0,
    };
    /// To the left of the first, higher up, at 150 %.
    const OTHER: Area = Area {
        left: -1920,
        top: -302,
        right: 0,
        bottom: 778,
        scale: 1.5,
    };

    fn dropped(at: (i32, i32), side: i32, area: Area) -> (i32, i32) {
        let (x, y) = nearest(at, side, area);
        corner(x, y, side, area)
    }

    #[test]
    fn a_new_clock_should_be_at_the_top_right() {
        let place = initial();
        assert_eq!(place.display, None);
        assert_eq!(
            corner(place.x, place.y, SIDE, DESKTOP),
            (2560 - 160 - 24, 30 + 24)
        );
        assert_eq!(corner(place.x, place.y, 240, OTHER), (-240 - 36, -302 + 36));
    }

    #[test]
    fn a_dropped_clock_should_line_up_with_the_grid_nearby() {
        assert_eq!(dropped((30, 60), SIDE, DESKTOP), (24, 54));
        assert_eq!(dropped((45, 75), SIDE, DESKTOP), (56, 86));
        // From the right and bottom edges, the same distances.
        assert_eq!(
            dropped((2560 - 160 - 45, 1440 - 160 - 30), SIDE, DESKTOP),
            (2560 - 160 - 56, 1440 - 160 - 24)
        );
        for at in (0..2400).step_by(7) {
            let moved = (dropped((at, 200), SIDE, DESKTOP).0 - at).abs();
            assert!(moved <= 24, "from {at} it moved {moved}");
        }
    }

    #[test]
    fn a_clock_pushed_into_a_corner_should_keep_the_margin() {
        assert_eq!(dropped((0, 30), SIDE, DESKTOP), (24, 54));
        assert_eq!(dropped((2400, 1280), SIDE, DESKTOP), (2376, 1256));
        assert_eq!(dropped((-500, -500), SIDE, DESKTOP), (24, 54));
    }

    #[test]
    fn a_clock_dropped_near_the_middle_should_be_centred() {
        let (x, y) = nearest((1195, 660), SIDE, DESKTOP);
        assert_eq!((x.from, y.from), (ClockEdge::Center, ClockEdge::Center));
        assert_eq!(corner(x, y, SIDE, DESKTOP), (1200, 655));
    }

    #[test]
    fn a_clock_should_stay_put_when_dropped_where_it_is() {
        for area in [DESKTOP, OTHER] {
            let side = (SIDE as f32 * area.scale) as i32;
            for at in [(-1900, -290), (300, 500), (-700, 100), (1250, 640)] {
                let once = dropped(at, side, area);
                assert_eq!(dropped(once, side, area), once);
            }
        }
    }

    #[test]
    fn a_place_should_keep_its_corner_at_another_resolution_scale_and_size() {
        let (x, y) = nearest((2560 - 160 - 56, 1440 - 160 - 24), SIDE, DESKTOP);
        let smaller = Area {
            right: 1920,
            bottom: 1080,
            ..DESKTOP
        };
        assert_eq!(
            corner(x, y, SIDE, smaller),
            (1920 - 160 - 56, 1080 - 160 - 24)
        );
        assert_eq!(
            corner(x, y, 240, OTHER),
            (-240 - 84, 778 - 240 - 36),
            "at 150 %"
        );
        assert_eq!(
            corner(x, y, 240, DESKTOP),
            (2560 - 240 - 56, 1440 - 240 - 24),
            "the large clock"
        );
    }

    #[test]
    fn a_place_further_than_the_display_is_wide_should_still_be_on_it() {
        let far = ClockGap {
            from: ClockEdge::Start,
            gap: 5000,
        };
        assert_eq!(corner(far, far, SIDE, DESKTOP), (2400, 1280));
        // A display smaller than the clock: its corner at least.
        let tiny = Area {
            right: 100,
            bottom: 100,
            ..DESKTOP
        };
        assert_eq!(corner(far, far, SIDE, tiny), (0, 30));
        assert_eq!(dropped((50, 50), SIDE, tiny), (0, 30));
        assert_eq!(within((50, 50), SIDE, tiny), (0, 30));
    }

    #[test]
    fn a_clock_being_dragged_should_never_leave_the_display() {
        assert_eq!(within((-40, 2000), SIDE, DESKTOP), (0, 1280));
        assert_eq!(within((700, 500), SIDE, DESKTOP), (700, 500));
        assert_eq!(within((-3000, 0), 240, OTHER), (-1920, 0));
    }
}
