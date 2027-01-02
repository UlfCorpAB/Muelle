//! Where the lock-screen clock goes, and how large it is there. All of it
//! follows the size of the display, as the clock of a lock screen does.

use muelle_config::{ClockSize, LockClockPlacement};
use muelle_shell::system::Monitor;
use windows::Win32::Foundation::RECT;

use crate::gfx::lock_clock::{
    Design,
    faces::{Align, widest, widest_of_all},
    lock_room, measures,
};

/// Over the date's capitals, for numerals of height one: accents and other
/// scripts reach over them.
const ACCENTS: f32 = 0.20;
/// From the top of the display to the date, when it is at the top.
const TOP: f32 = 0.085;
/// The middle of the clock, when it is in the middle.
const MIDDLE: f32 = 0.44;
/// Left free on both sides, and under a clock in a corner: of the shorter side
/// of the display.
const MARGIN: f32 = 0.055;
/// Left free between a clock in a corner and a dock that comes up under it: of
/// the margin. Near enough to belong together, and clear of it.
const GAP: f32 = 0.3;
/// The most that a clock in a corner can rise, of the height of the display:
/// enough for the largest dock.
const RISE: f32 = 0.16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Large enough for any time, with room for the shadow.
    pub window: RECT,
    /// Of the numerals, in pixels, and how far down in the window they are.
    pub height: i32,
    pub top: i32,
    /// From their top down to the end of all that is under them.
    pub foot: i32,
    pub align: Align,
    pub design: Design,
    /// Kept to a dock that comes up under it, and how far there is room in the
    /// window to rise for one.
    gap: i32,
    headroom: i32,
}

impl Spot {
    /// All that the clock can take at rest, whatever the time.
    pub fn area(&self) -> RECT {
        let over = self.height as f32 * measures(self.design.style).over;
        let numerals = self.window.top + self.top;
        RECT {
            top: numerals - over as i32,
            bottom: numerals + self.foot,
            ..self.window
        }
    }

    /// How far the clock has to rise to stay clear of `dock`, which is up; 0
    /// where the dock does not reach it.
    #[must_use]
    pub fn rise_over(&self, dock: RECT) -> i32 {
        // The widest time, so that it does not depend on what time it is.
        let room = lock_room(self.design.style, self.height as f32) as i32;
        let top = self.window.top + self.top;
        let bottom = top + self.foot;
        let beside = dock.right <= self.window.left + room || dock.left >= self.window.right - room;
        if beside || dock.bottom <= top {
            return 0;
        }
        (bottom + self.gap - dock.top).clamp(0, self.headroom)
    }
}

/// Of the height of the display. Large is as in the picture that this clock
/// was made after, and small as on a Mac.
const fn share(size: ClockSize) -> f32 {
    match size {
        ClockSize::Small => 0.12,
        ClockSize::Medium => 0.18,
        ClockSize::Large => 0.26,
    }
}

#[must_use]
pub fn spot(
    design: Design,
    placement: LockClockPlacement,
    size: ClockSize,
    monitor: &Monitor,
) -> Spot {
    let style = design.style;
    let measures = measures(style);
    let screen = monitor.screen;
    let (wide, tall) = (
        (screen.right - screen.left) as f32,
        (screen.bottom - screen.top) as f32,
    );
    let margin = tall.min(wide) * MARGIN;
    let (work_top, work_bottom) = (monitor.work_top as f32, monitor.work_bottom as f32);
    let height = (tall * share(size) * measures.scale)
        .min((wide - margin * 2.0) / widest(design))
        .min((work_bottom - work_top) / (1.0 + measures.over + measures.under) - 1.0)
        .floor();
    let over = height * measures.over;
    let foot = height * (1.0 + measures.under);
    let numerals = match placement {
        LockClockPlacement::Top => screen.top as f32 + tall * TOP + over,
        LockClockPlacement::Center => {
            screen.top as f32 + tall * MIDDLE - (foot + over) / 2.0 + over
        }
        LockClockPlacement::BottomLeft | LockClockPlacement::BottomRight => {
            work_bottom - margin - foot
        }
    }
    // The bar at the top, and the dock at the bottom, if they keep their place.
    .min(work_bottom - foot)
    .max(work_top + over);
    let align = match placement {
        LockClockPlacement::Top | LockClockPlacement::Center => Align::Middle,
        LockClockPlacement::BottomLeft => Align::Left,
        LockClockPlacement::BottomRight => Align::Right,
    };
    let room = lock_room(style, height);
    let whole = (widest_of_all(design) * height + room * 2.0).ceil();
    let left = match align {
        Align::Left => monitor.work_left as f32 + margin - room,
        Align::Middle => screen.left as f32 + (wide - whole) / 2.0,
        Align::Right => monitor.work_right as f32 - margin + room - whole,
    }
    .round() as i32;
    // Only the corners are near the dock.
    let headroom = if align == Align::Middle {
        0.0
    } else {
        (tall * RISE).min(numerals - over - work_top).max(0.0)
    }
    .floor() as i32;
    let top = (over + height * ACCENTS + room).ceil() as i32 + headroom;
    let numerals = numerals.round() as i32;
    Spot {
        window: RECT {
            left,
            top: numerals - top,
            right: left + whole as i32,
            bottom: numerals + (foot + room) as i32,
        },
        foot: foot as i32,
        height: height as i32,
        top,
        align,
        design,
        gap: (margin * GAP).round() as i32,
        headroom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muelle_config::{Config, LockClockFont, LockClockStyle};

    const fn monitor(left: i32, top: i32, right: i32, bottom: i32, bar: i32, dock: i32) -> Monitor {
        Monitor {
            screen: RECT {
                left,
                top,
                right,
                bottom,
            },
            work_left: left,
            work_top: top + bar,
            work_right: right,
            work_bottom: bottom - dock,
            scale: 1.0,
        }
    }

    const DESK: Monitor = monitor(0, 0, 2560, 1440, 28, 0);
    const PLACEMENTS: [LockClockPlacement; 4] = [
        LockClockPlacement::Top,
        LockClockPlacement::Center,
        LockClockPlacement::BottomLeft,
        LockClockPlacement::BottomRight,
    ];
    const SIZES: [ClockSize; 3] = [ClockSize::Small, ClockSize::Medium, ClockSize::Large];

    const STYLES: [LockClockStyle; 11] = [
        LockClockStyle::Glass,
        LockClockStyle::Frosted,
        LockClockStyle::Flip,
        LockClockStyle::Horizon,
        LockClockStyle::Bricks,
        LockClockStyle::Hour,
        LockClockStyle::Stack,
        LockClockStyle::Passing,
        LockClockStyle::Ring,
        LockClockStyle::Layers,
        LockClockStyle::Tall,
    ];

    fn design(style: LockClockStyle) -> Design {
        Design::of(&Config {
            lock_clock_style: style,
            ..Default::default()
        })
    }

    /// The glass clock when it takes the most room.
    fn heavy() -> Design {
        Design::of(&Config {
            lock_clock_font: LockClockFont::Slab,
            lock_clock_weight: 100,
            ..Default::default()
        })
    }

    fn glass(placement: LockClockPlacement, size: ClockSize, monitor: &Monitor) -> Spot {
        spot(design(LockClockStyle::Glass), placement, size, monitor)
    }

    /// Where the numerals start and end on screen, up and down.
    fn numerals(spot: Spot) -> (i32, i32) {
        let top = spot.window.top + spot.top;
        (top, top + spot.foot)
    }

    #[test]
    fn the_clock_should_keep_clear_of_the_bar_and_the_dock_on_any_display() {
        for monitor in [
            DESK,
            monitor(2560, -200, 4480, 880, 0, 0),
            monitor(0, 0, 1366, 768, 28, 90),
            monitor(-1080, 0, 0, 1920, 28, 70),
            monitor(0, 0, 3440, 1440, 28, 0),
        ] {
            for (placement, size, design) in PLACEMENTS.into_iter().flat_map(|placement| {
                SIZES.into_iter().flat_map(move |size| {
                    STYLES
                        .into_iter()
                        .map(design)
                        .chain([heavy()])
                        .map(move |design| (placement, size, design))
                })
            }) {
                {
                    let style = design.style;
                    let spot = spot(design, placement, size, &monitor);
                    let (top, bottom) = numerals(spot);
                    let over = spot.height as f32 * measures(style).over;
                    let told = format!("{style:?} {placement:?} {size:?} {monitor:?}");
                    assert!(top as f32 - over >= monitor.work_top as f32 - 1.0, "{told}");
                    assert!(bottom <= monitor.work_bottom, "{told}");
                    let room = lock_room(style, spot.height as f32) as i32;
                    assert!(spot.window.left + room >= monitor.screen.left, "{told}");
                    assert!(spot.window.right - room <= monitor.screen.right, "{told}");
                }
            }
        }
    }

    #[test]
    fn the_top_should_be_over_the_middle_and_the_middle_over_the_corners() {
        let top = |placement| numerals(glass(placement, ClockSize::Small, &DESK)).0;
        assert!(top(LockClockPlacement::Top) < top(LockClockPlacement::Center));
        assert!(top(LockClockPlacement::Center) < top(LockClockPlacement::BottomLeft));
        assert_eq!(
            top(LockClockPlacement::BottomLeft),
            top(LockClockPlacement::BottomRight)
        );
    }

    #[test]
    fn the_corners_should_leave_the_same_margin_on_both_sides() {
        let left = glass(LockClockPlacement::BottomLeft, ClockSize::Medium, &DESK);
        let right = glass(LockClockPlacement::BottomRight, ClockSize::Medium, &DESK);
        assert_eq!((left.align, right.align), (Align::Left, Align::Right));
        assert!((left.window.left - (2560 - right.window.right)).abs() <= 1);
    }

    /// A dock at the bottom of `screen`, as it is when it has come up.
    fn dock(screen: RECT, left: i32, right: i32, depth: i32) -> RECT {
        RECT {
            left: screen.left + left,
            top: screen.bottom - 12 - depth,
            right: screen.left + right,
            bottom: screen.bottom - 12,
        }
    }

    #[test]
    fn a_clock_in_a_corner_should_rise_clear_of_a_dock_that_reaches_it() {
        let screen = DESK.screen;
        for (placement, reaching, short) in [
            (
                LockClockPlacement::BottomRight,
                dock(screen, 429, 2131, 79),
                dock(screen, 900, 1600, 79),
            ),
            (
                LockClockPlacement::BottomLeft,
                dock(screen, 429, 2131, 79),
                dock(screen, 900, 1600, 79),
            ),
        ] {
            let spot = glass(placement, ClockSize::Small, &DESK);
            let (_, bottom) = numerals(spot);
            let rise = spot.rise_over(reaching);
            // Nothing of its margin at the screen's edge changes for it.
            assert_eq!(1440 - bottom, 79, "{placement:?}");
            assert_eq!(rise, 36, "{placement:?}");
            assert_eq!(reaching.top - (bottom - rise), 24, "{placement:?}");
            assert_eq!(spot.rise_over(short), 0, "{placement:?}: out of reach");
        }
    }

    #[test]
    fn a_clock_should_stay_where_no_dock_comes_near_it() {
        let whole = |screen: RECT| dock(screen, 0, screen.right - screen.left, 79);
        for placement in [LockClockPlacement::Top, LockClockPlacement::Center] {
            for size in SIZES {
                let spot = glass(placement, size, &DESK);
                assert_eq!(spot.rise_over(whole(DESK.screen)), 0, "{placement:?}");
            }
        }
        let spot = glass(LockClockPlacement::BottomRight, ClockSize::Small, &DESK);
        // On the display beside it, and on the one above it.
        for (left, top, right, bottom) in [(2560, -302, 3640, 1618), (0, -1440, 2560, 0)] {
            let screen = monitor(left, top, right, bottom, 0, 0).screen;
            assert_eq!(spot.rise_over(whole(screen)), 0, "{screen:?}");
        }
        // A dock that keeps its place: the clock already stands over it.
        let kept = monitor(0, 0, 2560, 1440, 28, 91);
        let spot = glass(LockClockPlacement::BottomRight, ClockSize::Small, &kept);
        assert_eq!(spot.rise_over(whole(kept.screen)), 0);
    }

    #[test]
    fn a_risen_clock_should_fit_in_its_window_and_under_the_bar() {
        for monitor in [DESK, monitor(0, 0, 1366, 768, 28, 0)] {
            for (size, design) in SIZES
                .into_iter()
                .flat_map(|size| STYLES.map(|style| (size, design(style))))
            {
                let spot = spot(design, LockClockPlacement::BottomRight, size, &monitor);
                let over = spot.height as f32 * measures(design.style).over;
                // As deep as the largest icons make it.
                let rise = spot.rise_over(dock(monitor.screen, 0, monitor.screen.right, 160));
                let told = format!("{design:?} {size:?} {monitor:?}");
                assert!(rise > 0, "{told}");
                assert!((spot.top - rise) as f32 >= over, "{told}");
                let (top, _) = numerals(spot);
                assert!(
                    (top - rise) as f32 - over >= monitor.work_top as f32 - 1.0,
                    "{told}"
                );
            }
        }
    }

    #[test]
    fn a_large_clock_should_be_a_quarter_of_the_display_and_fit_a_narrow_one() {
        let desk = glass(LockClockPlacement::Center, ClockSize::Large, &DESK);
        assert_eq!(desk.height, 374);
        let upright = monitor(0, 0, 1080, 1920, 0, 0);
        let narrow = glass(LockClockPlacement::Center, ClockSize::Large, &upright);
        assert!(
            narrow.height as f32 * widest(narrow.design) <= 1080.0 * (1.0 - MARGIN * 2.0) + 5.0
        );
    }
}
