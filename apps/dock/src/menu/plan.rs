//! Where everything in a menu goes, without drawing any of it.
use super::style::{Measures, SignPlace};
use super::{MenuItem, Placement};
use windows::Win32::Foundation::{POINT, RECT};

/// What an item needs to be placed. Widths are in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Need {
    pub kind: Kind,
    pub text: f32,
    /// The keys that do the same.
    pub hint: f32,
    pub picture: bool,
    pub ticked: bool,
    /// It opens another menu.
    pub more: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Row,
    Header,
    Divider,
}

impl Kind {
    pub fn of(item: &MenuItem) -> Self {
        match item {
            MenuItem::Action { .. } | MenuItem::Submenu { .. } => Self::Row,
            MenuItem::Header(_) => Self::Header,
            MenuItem::Separator => Self::Divider,
        }
    }
}

/// A menu in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub width: f32,
    /// Of everything, also what does not fit on the display.
    pub height: f32,
    /// The top and the height of each item.
    pub rows: Vec<(f32, f32)>,
    /// Where texts start, and where rows end.
    pub text: f32,
    pub end: f32,
}

/// The arrow of a row that opens another menu, and what is before it and
/// before the keys, in logical pixels.
pub const MORE: f32 = 9.0;
const BEFORE_END: f32 = 22.0;

/// Places items that need `needs` in a menu that is at most `most` tall if
/// it can be. A hidden display edge is worse than low rows.
pub fn plan(needs: &[Need], m: &Measures, scale: f32, most: f32) -> Plan {
    let px = |v: f32| (v * scale).round();
    let rows = needs.iter().filter(|need| need.kind == Kind::Row).count() as f32;
    let others: f32 = needs
        .iter()
        .map(|need| match need.kind {
            Kind::Row => 0.0,
            Kind::Header => px(m.header),
            Kind::Divider => px(m.divider),
        })
        .sum();
    let fits = ((most - others - 2.0 * px(m.pad)) / rows.max(1.0)).floor();
    let row = px(m.row).min(fits).max(px(m.least_row));

    let ticks = needs.iter().any(|need| need.ticked);
    let pictures = needs.iter().any(|need| need.picture);
    let mut text = px(m.left) + if ticks { px(m.ticked) } else { 0.0 };
    if let (true, SignPlace::Before(column, gap)) = (pictures, m.sign_place) {
        text += px(column) + px(gap);
    }
    let end_of = |need: &Need| {
        let mut end = need.text;
        if need.hint > 0.0 {
            end += px(BEFORE_END) + need.hint;
        }
        if need.more {
            end += px(BEFORE_END) + px(MORE);
        } else if let (true, SignPlace::After(gap)) = (need.picture, m.sign_place) {
            end += px(gap) + px(m.sign);
        }
        end
    };
    let widest = needs.iter().map(end_of).fold(0.0, f32::max);
    let width = (text + widest + px(m.right)).max(px(m.least_width));

    let mut top = px(m.pad);
    let rows = needs
        .iter()
        .map(|need| {
            let height = match need.kind {
                Kind::Row => row,
                Kind::Header => px(m.header),
                Kind::Divider => px(m.divider),
            };
            let at = (top, height);
            top += height;
            at
        })
        .collect();
    Plan {
        width,
        height: top + px(m.pad),
        rows,
        text,
        end: width - px(m.right),
    }
}

/// Keeps a menu `size` large on `screen`, `margin` from its edges.
fn keep_on(screen: RECT, margin: i32, size: (i32, i32), at: (i32, i32)) -> (i32, i32) {
    let within = |at: i32, size: i32, from: i32, to: i32| {
        at.clamp(from + margin, (to - margin - size).max(from + margin))
    };
    (
        within(at.0, size.0, screen.left, screen.right),
        within(at.1, size.1, screen.top, screen.bottom),
    )
}

/// The top left corner of a menu opened from `anchor`.
pub fn place(
    placement: Placement,
    anchor: POINT,
    size: (i32, i32),
    screen: RECT,
    margin: i32,
) -> (i32, i32) {
    let (w, h) = size;
    let at = match placement {
        Placement::Above => (anchor.x - w / 2, anchor.y - h),
        Placement::Below => (anchor.x - w / 2, anchor.y),
        Placement::Right => (anchor.x, anchor.y - h / 2),
        Placement::Left => (anchor.x - w, anchor.y - h / 2),
        // Off to the other side where there is no room for it.
        Placement::Pointer => (
            if anchor.x + w > screen.right - margin {
                anchor.x - w
            } else {
                anchor.x
            },
            if anchor.y + h > screen.bottom - margin {
                anchor.y - h
            } else {
                anchor.y
            },
        ),
    };
    keep_on(screen, margin, size, at)
}

/// The top left corner of a menu that opens from a row of `parent`, whose
/// top is at `row`; `lap` of it lies over the parent.
pub fn beside(
    parent: RECT,
    row: i32,
    size: (i32, i32),
    lap: i32,
    screen: RECT,
    margin: i32,
) -> (i32, i32) {
    let right = parent.right - lap;
    let left = if right + size.0 > screen.right - margin {
        parent.left + lap - size.0
    } else {
        right
    };
    keep_on(screen, margin, size, (left, row))
}

#[cfg(test)]
mod tests {
    use super::super::style::MenuStyle;
    use super::*;

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    fn row(text: f32) -> Need {
        Need {
            text,
            ..Need::default()
        }
    }

    fn divider() -> Need {
        Need {
            kind: Kind::Divider,
            ..Need::default()
        }
    }

    #[test]
    fn rows_should_follow_each_other_without_gaps() {
        for style in [MenuStyle::Mac, MenuStyle::Phone] {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let m = style.measures();
                let plan = plan(&[row(80.0), divider(), row(120.0)], &m, scale, 4000.0);
                let mut top = (m.pad * scale).round();
                for &(at, height) in &plan.rows {
                    assert_eq!(at, top);
                    assert_eq!(height, height.round());
                    top += height;
                }
                assert_eq!(plan.height, top + (m.pad * scale).round());
            }
        }
    }

    #[test]
    fn a_menu_should_be_as_wide_as_its_widest_row_needs() {
        let m = MenuStyle::Phone.measures();
        let wide = Need {
            picture: true,
            ..row(300.0)
        };
        let plan = plan(&[row(20.0), wide], &m, 1.0, 4000.0);
        // Both sides, the symbol and the gap before it.
        assert_eq!(plan.width, 14.0 + 300.0 + 20.0 + 18.0 + 14.0);
        assert_eq!(plan.text, 14.0);
        let narrow = super::plan(&[row(20.0)], &m, 1.0, 4000.0);
        assert_eq!(narrow.width, m.least_width);
    }

    #[test]
    fn ticks_and_symbols_should_move_the_text_in() {
        let m = MenuStyle::Mac.measures();
        let starts = |need| plan(&[row(50.0), need], &m, 1.0, 4000.0).text;
        let ticked = Need {
            ticked: true,
            ..row(50.0)
        };
        let pictured = Need {
            picture: true,
            ..row(50.0)
        };
        assert_eq!(starts(row(50.0)), 17.0);
        assert_eq!(starts(ticked), 34.0);
        assert_eq!(starts(pictured), 47.0);
    }

    #[test]
    fn rows_should_get_lower_before_a_menu_leaves_the_display() {
        let m = MenuStyle::Phone.measures();
        let many = [row(50.0); 24];
        assert_eq!(plan(&many, &m, 1.0, 4000.0).height, 24.0 * 38.0);
        assert_eq!(plan(&many, &m, 1.0, 730.0).height, 24.0 * 30.0);
        // No lower than what can still be read and hit: it scrolls then.
        assert_eq!(plan(&many, &m, 1.0, 300.0).height, 24.0 * m.least_row);
    }

    #[test]
    fn a_menu_should_open_where_it_is_asked_to_and_stay_on_the_display() {
        let size = (200, 300);
        let at = |placement, x, y| place(placement, POINT { x, y }, size, SCREEN, 6);
        assert_eq!(at(Placement::Above, 960, 900), (860, 600));
        assert_eq!(at(Placement::Below, 960, 40), (860, 40));
        assert_eq!(at(Placement::Right, 90, 500), (90, 350));
        assert_eq!(at(Placement::Left, 1830, 500), (1630, 350));
        assert_eq!(at(Placement::Pointer, 700, 200), (700, 200));
        // No room to the right of the pointer, nor under it.
        assert_eq!(at(Placement::Pointer, 1800, 1000), (1600, 700));
        assert_eq!(at(Placement::Above, 20, 900), (6, 600));
    }

    #[test]
    fn a_submenu_should_open_on_the_side_that_has_room() {
        let parent = |left| RECT {
            left,
            top: 100,
            right: left + 200,
            bottom: 400,
        };
        assert_eq!(
            beside(parent(300), 150, (180, 90), 4, SCREEN, 6),
            (496, 150)
        );
        assert_eq!(
            beside(parent(1700), 150, (180, 90), 4, SCREEN, 6),
            (1524, 150)
        );
    }
}
