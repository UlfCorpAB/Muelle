//! Where the lock-screen clock goes, and how large it is there. All of it
//! follows the size of the display, as the clock of a lock screen does.

use muelle_config::{ClockSize, LockClockPlacement};
use muelle_shell::system::Monitor;
use windows::Win32::Foundation::RECT;

use crate::gfx::lock_clock::{Design, lock_room, measures, widest};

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

/// Which side of the clock stays in place while its width changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Large enough for any time, with room for the shadow.
    pub window: RECT,
    /// Of the numerals, in pixels, and how far down in the window they are.
    pub height: i32,
    pub top: i32,
    pub align: Align,
    pub design: Design,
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
        .min((work_bottom - work_top) / (1.0 + measures.over) - 1.0)
        .floor();
    let over = height * measures.over;
    let numerals = match placement {
        LockClockPlacement::Top => screen.top as f32 + tall * TOP + over,
        LockClockPlacement::Center => {
            screen.top as f32 + tall * MIDDLE - (height + over) / 2.0 + over
        }
        LockClockPlacement::BottomLeft | LockClockPlacement::BottomRight => {
            work_bottom - margin - height
        }
    }
    // The bar at the top, and the dock at the bottom, if they keep their place.
    .min(work_bottom - height)
    .max(work_top + over);
    let align = match placement {
        LockClockPlacement::Top | LockClockPlacement::Center => Align::Middle,
        LockClockPlacement::BottomLeft => Align::Left,
        LockClockPlacement::BottomRight => Align::Right,
    };
    let room = lock_room(style, height);
    let whole = (widest(design) * height + room * 2.0).ceil();
    let left = match align {
        Align::Left => monitor.work_left as f32 + margin - room,
        Align::Middle => screen.left as f32 + (wide - whole) / 2.0,
        Align::Right => monitor.work_right as f32 - margin + room - whole,
    }
    .round() as i32;
    let top = (over + height * ACCENTS + room).ceil() as i32;
    let numerals = numerals.round() as i32;
    Spot {
        window: RECT {
            left,
            top: numerals - top,
            right: left + whole as i32,
            bottom: numerals + (height + room) as i32,
        },
        height: height as i32,
        top,
        align,
        design,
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

    const STYLES: [LockClockStyle; 7] = [
        LockClockStyle::Glass,
        LockClockStyle::Neon,
        LockClockStyle::Flip,
        LockClockStyle::Stars,
        LockClockStyle::Tide,
        LockClockStyle::Horizon,
        LockClockStyle::Bricks,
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
        (top, top + spot.height)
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
