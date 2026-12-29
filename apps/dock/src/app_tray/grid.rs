//! Where the icons are, in logical pixels from the panel's corner.

/// A button, the room around them all, and the icon in its middle.
pub const CELL: f32 = 40.0;
pub const PAD: f32 = 8.0;
pub const ICON: f32 = 16.0;
/// Four in a row, unless that would make more rows than this.
const COLUMNS: usize = 4;
const ROWS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    count: usize,
    columns: usize,
}

/// A step with the arrow keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

impl Grid {
    #[must_use]
    pub fn of(count: usize) -> Self {
        let columns = COLUMNS.min(count).max(count.div_ceil(ROWS)).max(1);
        Self { count, columns }
    }

    #[must_use]
    pub fn size(self) -> (f32, f32) {
        let side = |cells: usize| cells as f32 * CELL + 2.0 * PAD;
        (
            side(self.columns),
            side(self.count.div_ceil(self.columns).max(1)),
        )
    }

    /// The corner of a button.
    #[must_use]
    pub fn cell(self, index: usize) -> (f32, f32) {
        (
            PAD + (index % self.columns) as f32 * CELL,
            PAD + (index / self.columns) as f32 * CELL,
        )
    }

    #[must_use]
    pub fn at(self, (x, y): (f32, f32)) -> Option<usize> {
        let (column, row) = ((x - PAD) / CELL, (y - PAD) / CELL);
        if column < 0.0 || row < 0.0 || column >= self.columns as f32 {
            return None;
        }
        let index = row as usize * self.columns + column as usize;
        (index < self.count).then_some(index)
    }

    /// The button a step away, or the same one at an end.
    #[must_use]
    pub fn step(self, from: Option<usize>, step: Step) -> Option<usize> {
        let Some(from) = from else {
            return (self.count > 0).then_some(0);
        };
        let to = match step {
            Step::Left => from.checked_sub(1),
            Step::Right => Some(from + 1),
            Step::Up => from.checked_sub(self.columns),
            Step::Down => Some(from + self.columns),
        };
        Some(to.filter(|&to| to < self.count).unwrap_or(from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_should_be_as_large_as_its_icons_need() {
        assert_eq!(Grid::of(12).size(), (176.0, 136.0));
        assert_eq!(Grid::of(13).size(), (176.0, 176.0));
        // Fewer than a row, and more than eight rows.
        assert_eq!(Grid::of(2).size(), (96.0, 56.0));
        assert_eq!(Grid::of(40).size(), (216.0, 336.0));
    }

    #[test]
    fn every_button_should_be_found_where_it_is() {
        for count in [1, 3, 4, 12, 13, 40] {
            let grid = Grid::of(count);
            for index in 0..count {
                let (x, y) = grid.cell(index);
                assert_eq!(grid.at((x, y)), Some(index));
                assert_eq!(grid.at((x + CELL - 0.5, y + CELL - 0.5)), Some(index));
            }
        }
        let grid = Grid::of(13);
        // Around them, and where a fourteenth would be.
        assert_eq!(grid.at((4.0, 20.0)), None);
        assert_eq!(grid.at((172.0, 20.0)), None);
        assert_eq!(grid.at((20.0, 172.0)), None);
        assert_eq!(grid.at((60.0, 140.0)), None);
    }

    #[test]
    fn arrow_keys_should_go_from_button_to_button() {
        let grid = Grid::of(6);
        assert_eq!(grid.step(None, Step::Down), Some(0));
        assert_eq!(grid.step(Some(1), Step::Down), Some(5));
        assert_eq!(grid.step(Some(3), Step::Down), Some(3));
        assert_eq!(grid.step(Some(3), Step::Right), Some(4));
        assert_eq!(grid.step(Some(4), Step::Up), Some(0));
        assert_eq!(grid.step(Some(0), Step::Left), Some(0));
        assert_eq!(Grid::of(0).step(None, Step::Right), None);
    }
}
