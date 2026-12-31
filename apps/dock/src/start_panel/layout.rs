//! Where everything is on the start menu, in logical pixels from the panel's
//! corner. A page is laid out as long as it is; it scrolls under the tabs.
use super::{catalog::Shelf, results::Kind};
use muelle_core::{apps::Group, layout::Rect};
use std::ops::Range;

pub const WIDTH: f32 = 700.0;
pub const HEIGHT: f32 = 608.0;
/// It is no smaller than this, however small the display.
const LEAST: (f32, f32) = (380.0, 320.0);
pub const PAD: f32 = 16.0;
pub const RADIUS: f32 = 30.0;

pub const FIELD: f32 = 44.0;
const TABS: f32 = 32.0;
/// Where a page begins.
pub const PAGE: f32 = PAD + FIELD + 12.0 + TABS + 2.0;

pub const ICON: f32 = 56.0;
pub const BIG: f32 = 52.0;
pub const SMALL: f32 = 23.0;
/// The square of a symbol in a row, and the page of a file.
pub const SQUARE: f32 = 32.0;
pub const PAPER: (f32, f32) = (28.0, 36.0);
/// The icon on that page, of the app that opens it.
pub const OPENER: f32 = 18.0;
/// From the top of an app's place to its icon, and the line with its name.
pub const ICON_TOP: f32 = 9.0;
pub const NAME_TOP: f32 = ICON_TOP + ICON + 7.0;
pub const NAME: f32 = 16.0;
const CELL: f32 = NAME_TOP + NAME + 7.0;
const CELL_LEAST: f32 = 86.0;
const HEADING: f32 = 17.0;
const ROW: f32 = 50.0;
/// Between two of the small icons.
pub const SMALL_GAP: f32 = 5.0;

/// What is at a place on a page. The numbers are the apps' in the catalog.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Heading(&'static str),
    /// An app with its name under it.
    App(usize),
    /// A tile's own area, behind its icons.
    Tile,
    /// An app's large icon in a tile.
    Big(usize),
    /// The next four of a tile, which open its page.
    Few(Shelf, Vec<usize>),
    /// A tile's name, which opens its page too.
    Name(Shelf),
    /// Something that was found and is no app, on a line of its own.
    Row(usize),
    /// Said when there is nothing else.
    Nothing(&'static str),
}

impl What {
    /// Whether it does something when clicked.
    pub fn acts(&self) -> bool {
        !matches!(self, Self::Heading(_) | Self::Tile | Self::Nothing(_))
    }

    pub fn app(&self) -> Option<usize> {
        match self {
            Self::App(app) | Self::Big(app) => Some(*app),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// From the top of the page.
    pub rect: Rect,
    pub what: What,
}

/// What a page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Shelf(Shelf),
    /// What was typed is being looked for.
    Found(Kind),
}

impl Page {
    /// The tab that is lit: 0 is All.
    pub fn tab(self) -> usize {
        match self {
            Self::Shelf(Shelf::Group(group)) => {
                1 + Group::ALL.iter().position(|one| *one == group).unwrap_or(0)
            }
            Self::Found(kind) => Kind::ALL.iter().position(|one| *one == kind).unwrap_or(0),
            _ => 0,
        }
    }

    pub fn is_found(self) -> bool {
        matches!(self, Self::Found(_))
    }

    /// The page that the tab at `index` beside its own turns to: another
    /// group, or, while something is typed, another kind of what was found.
    pub fn beside(self, index: usize) -> Self {
        if self.is_found() {
            return Self::Found(Kind::ALL.get(index).copied().unwrap_or(Kind::All));
        }
        match index.checked_sub(1).and_then(|at| Group::ALL.get(at)) {
            Some(group) => Self::Shelf(Shelf::Group(*group)),
            None => Self::Home,
        }
    }

    /// How many tabs there are.
    pub fn tabs(self) -> usize {
        if self.is_found() {
            Kind::ALL.len()
        } else {
            Group::ALL.len() + 1
        }
    }
}

/// The words on the panel, which this file only gives a place.
pub struct Words {
    pub most_used: &'static str,
    pub all_apps: &'static str,
    pub recent: &'static str,
    pub a_to_z: &'static str,
    pub empty: &'static str,
}

/// How large the panel is with so much room, in logical pixels.
pub fn size(room: (f32, f32)) -> (f32, f32) {
    let fit = |usual: f32, room: f32, least: f32| usual.min(room).max(least).floor();
    (fit(WIDTH, room.0, LEAST.0), fit(HEIGHT, room.1, LEAST.1))
}

pub fn field(width: f32) -> Rect {
    rect(PAD, PAD, width - 2.0 * PAD - FIELD - 10.0, FIELD)
}

pub fn power(width: f32) -> Rect {
    rect(width - PAD - FIELD, PAD, FIELD, FIELD)
}

/// The tabs, whose words are so wide. On a narrow panel they move together.
pub fn tabs(width: f32, words: &[f32]) -> Vec<Rect> {
    let room = width - 2.0 * PAD;
    let wide: f32 = words.iter().sum();
    let count = words.len() as f32;
    let gap = if width < 520.0 { 2.0 } else { 6.0 };
    let inside = ((room - wide - gap * (count - 1.0)) / (2.0 * count)).clamp(3.0, 14.0);
    let mut x = PAD;
    let place = |word: &f32| {
        let tab = rect(x, PAD + FIELD + 12.0, word + 2.0 * inside, TABS);
        x += tab.width + gap;
        tab
    };
    words.iter().map(place).collect()
}

/// What the home page shows: the most used apps, and each tile's.
pub struct Home<'a> {
    pub used: &'a [usize],
    pub tiles: &'a [(Shelf, Vec<usize>)],
}

/// The columns of apps on a panel so wide.
pub fn columns(width: f32) -> usize {
    ((width - 2.0 * PAD + 2.0) / (CELL_LEAST + 2.0)).max(1.0) as usize
}

pub fn home(width: f32, home: &Home, words: &Words) -> Vec<Spot> {
    let mut page = Builder::new(width);
    if !home.used.is_empty() {
        page.heading(words.most_used);
        page.apps(home.used);
    }
    page.heading(words.all_apps);
    page.tiles(home.tiles);
    page.spots
}

pub fn shelf(width: f32, shelf: Shelf, apps: &[usize], words: &Words) -> Vec<Spot> {
    let mut page = Builder::new(width);
    match shelf {
        Shelf::Recent => page.heading(words.recent),
        Shelf::All => page.heading(words.a_to_z),
        // Its tab says what it is.
        Shelf::Group(_) => page.y += 8.0,
    }
    if apps.is_empty() {
        page.nothing(words.empty);
    }
    page.apps(apps);
    page.spots
}

/// A stretch of what was found.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Heading(&'static str),
    Apps(Vec<usize>),
    /// Rows that follow each other, by their numbers.
    Rows(Range<usize>),
}

/// `nothing` is said if there is nothing, once that is known.
pub fn found(width: f32, parts: &[Part], nothing: Option<&'static str>) -> Vec<Spot> {
    let mut page = Builder::new(width);
    if !matches!(parts.first(), Some(Part::Heading(_))) {
        page.y += 8.0;
    }
    for part in parts {
        match part {
            Part::Heading(words) => page.heading(words),
            Part::Apps(apps) => page.apps(apps),
            Part::Rows(rows) => {
                for row in rows.clone() {
                    let place = rect(PAD, page.y, page.room(), ROW);
                    page.put(place, What::Row(row));
                    page.y += ROW;
                }
            }
        }
    }
    if let Some(words) = nothing.filter(|_| parts.is_empty()) {
        page.nothing(words);
    }
    page.spots
}

/// How far a page goes down, with the margin under it.
pub fn end(spots: &[Spot]) -> f32 {
    let ends = spots.iter().map(|spot| spot.rect.y + spot.rect.height);
    ends.fold(0.0, f32::max) + PAD
}

struct Builder {
    width: f32,
    y: f32,
    spots: Vec<Spot>,
}

impl Builder {
    fn new(width: f32) -> Self {
        Self {
            width,
            y: 0.0,
            spots: Vec::new(),
        }
    }

    fn room(&self) -> f32 {
        self.width - 2.0 * PAD
    }

    fn put(&mut self, rect: Rect, what: What) {
        self.spots.push(Spot { rect, what });
    }

    fn heading(&mut self, words: &'static str) {
        let place = rect(PAD + 8.0, self.y + 14.0, self.room() - 16.0, HEADING);
        self.put(place, What::Heading(words));
        self.y += 14.0 + HEADING + 4.0;
    }

    fn nothing(&mut self, words: &'static str) {
        self.put(
            rect(PAD, self.y + 34.0, self.room(), 20.0),
            What::Nothing(words),
        );
    }

    fn apps(&mut self, apps: &[usize]) {
        let columns = columns(self.width);
        let wide = (self.room() + 2.0) / columns as f32 - 2.0;
        for (at, app) in apps.iter().enumerate() {
            let (row, column) = ((at / columns) as f32, (at % columns) as f32);
            let place = rect(
                PAD + column * (wide + 2.0),
                self.y + row * (CELL + 4.0),
                wide,
                CELL,
            );
            self.put(place, What::App(*app));
        }
        let rows = apps.len().div_ceil(columns) as f32;
        self.y += rows * (CELL + 4.0) - if rows > 0.0 { 4.0 } else { 0.0 };
    }

    fn tiles(&mut self, tiles: &[(Shelf, Vec<usize>)]) {
        const GAP: f32 = 14.0;
        const BETWEEN: f32 = 14.0;
        let columns = if self.width < 600.0 { 2 } else { 4 };
        let wide = (self.room() - GAP * (columns as f32 - 1.0)) / columns as f32;
        let tall = 2.0 * BIG + 7.0 + 18.0;
        let top = self.y + 7.0;
        for (at, (shelf, apps)) in tiles.iter().enumerate() {
            let (row, column) = ((at / columns) as f32, (at % columns) as f32);
            let x = PAD + column * (wide + GAP);
            let y = top + row * (tall + 5.0 + NAME + BETWEEN);
            self.put(rect(x, y, wide, tall), What::Tile);
            // Two by two, each in the middle of its quarter.
            let quarter = ((wide - 28.0) / 2.0, (tall - 16.0) / 2.0);
            let place = |quarter_at: usize, side: f32| {
                let across = (quarter_at % 2) as f32 * quarter.0 + (quarter.0 - side) / 2.0;
                let down = (quarter_at / 2) as f32 * quarter.1 + (quarter.1 - side) / 2.0;
                rect(x + 14.0 + across, y + 8.0 + down, side, side)
            };
            for (quarter_at, app) in apps.iter().take(3).enumerate() {
                self.put(place(quarter_at, BIG), What::Big(*app));
            }
            // A fourth one alone needs no page to be seen.
            match apps.get(3..).unwrap_or_default() {
                [] => {}
                [one] => self.put(place(3, BIG), What::Big(*one)),
                more => {
                    let few = more.iter().take(4).copied().collect();
                    self.put(place(3, BIG), What::Few(*shelf, few));
                }
            }
            self.put(rect(x, y + tall + 5.0, wide, NAME), What::Name(*shelf));
        }
        let rows = tiles.len().div_ceil(columns) as f32;
        self.y = top + rows * (tall + 5.0 + NAME + BETWEEN);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Left,
    Right,
    Up,
    Down,
}

/// The place that acts nearest to `from` in a direction; from nowhere, the
/// first one. `None` past the edge.
pub fn step(spots: &[Spot], from: Option<usize>, toward: Toward) -> Option<usize> {
    let acting = || {
        spots
            .iter()
            .enumerate()
            .filter(|(_, spot)| spot.what.acts())
    };
    let Some(from) = from.and_then(|from| spots.get(from)) else {
        return acting().next().map(|(at, _)| at);
    };
    let middle = |rect: &Rect| (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let (x, y) = middle(&from.rect);
    let far = |spot: &Spot| {
        let there = middle(&spot.rect);
        let (across, down) = (there.0 - x, there.1 - y);
        let (ahead, aside) = match toward {
            Toward::Left => (-across, down),
            Toward::Right => (across, down),
            Toward::Up => (-down, across),
            Toward::Down => (down, across),
        };
        // To the side only along the same line: a row ends where it ends.
        let along = matches!(toward, Toward::Left | Toward::Right);
        let reach = (from.rect.height + spot.rect.height) / 4.0;
        (ahead > 1.0 && !(along && aside.abs() > reach)).then_some(ahead + 2.5 * aside.abs())
    };
    acting()
        .filter_map(|(at, spot)| Some((at, far(spot)?)))
        .min_by(|one, two| one.1.total_cmp(&two.1))
        .map(|(at, _)| at)
}

/// The place that acts at a point of the page.
pub fn hit(spots: &[Spot], (x, y): (f32, f32)) -> Option<usize> {
    spots
        .iter()
        .position(|spot| spot.what.acts() && contains(spot.rect, (x, y)))
}

pub fn contains(rect: Rect, (x, y): (f32, f32)) -> bool {
    (rect.x..rect.x + rect.width).contains(&x) && (rect.y..rect.y + rect.height).contains(&y)
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
