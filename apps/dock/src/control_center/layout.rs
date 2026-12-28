//! Where everything in the panel is, in logical pixels from its top left
//! corner. `view` draws it.
use super::{
    controls::Control,
    face::{Cover, Face, Foot, Page, Row},
    tile::{Hit, TABS, Tab},
};
use crate::{gfx::control_center::PanelSymbol, strings::Strings};
use muelle_core::layout::Rect;
use muelle_shell::icons::IconImage;
use std::rc::Rc;

pub const WIDTH: f32 = 330.0;
pub const RADIUS: f32 = 26.0;
/// Session Desk's part of the panel, as its icon has it: three shelves with a
/// cut between them.
pub const TILE: Rect = rect(12.0, 12.0, 306.0, 259.0);
pub const TILE_RADIUS: f32 = 18.0;
pub const CUT: f32 = 2.0;
/// The tabs; what they show; and a new card.
pub const SHELVES: [Rect; 3] = [
    rect(TILE.x, TILE.y, TILE.width, 67.0),
    rect(TILE.x, TILE.y + 67.0 + CUT, TILE.width, 142.0),
    rect(TILE.x, TILE.y + 209.0 + 2.0 * CUT, TILE.width, 46.0),
];
const MIDDLE: Rect = SHELVES[1];

const LEFT: f32 = 24.0;
const INNER: f32 = 282.0;
const BODY: f32 = MIDDLE.y + 10.0;
/// A button, a field, the green dot.
const TALL: f32 = 28.0;
/// Text beside a cover.
const TEXT: f32 = LEFT + TALL + 9.0;
const COVER: f32 = 26.0;
const ROW: f32 = 37.0;
/// The buttons under a card, and the line for a new one.
const ACTIONS: f32 = MIDDLE.y + MIDDLE.height - 10.0 - TALL;
const FOOT: f32 = SHELVES[2].y + 9.0;
/// Lists go from cut to cut, with this much room before and after the rows.
pub const AFTER: f32 = 6.0;
/// From the tile's edge to the tabs.
const AROUND: f32 = 4.0;
/// Of a tab, from its top: the symbol, the name and the bar.
pub const TAB_SIGN: (f32, f32) = (4.0, 24.0);
pub const TAB_NAME: (f32, f32) = (31.0, 15.0);
pub const TAB_BAR: Rect = rect(0.0, 51.0, 26.0, 4.0);
/// How much of a list stands out on each side, to light up under the pointer.
const OUT: f32 = 6.0;
/// The longest note shown: more would not fit on one surface.
const NOTE_LINES: u32 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Tab(usize),
    Cover,
    Song,
    About,
    Place,
    Title,
    Done,
    Timer,
    NotNow,
    AddCover,
    Line,
    Add,
    /// What stands in the field's place while Session Desk is not running.
    Track,
    Closed,
    Back,
    Words,
    Row(usize, InRow),
    NoteSong,
    NoteOpen,
    Note,
    /// Below Session Desk's part: `controls_layout`.
    Tile(usize),
    On(Control),
    Minutes,
    Unit,
    Time,
    Working,
    PlayOn,
    OutputSign(usize),
    OutputName(usize),
    OutputTick(usize),
    NoApps,
    AppIcon(usize),
    AppName(usize),
    Sun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InRow {
    Back,
    Cover,
    Song,
    About,
    End,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Nothing until the pointer is on it.
    Clear,
    Button,
    /// Stands out more: the one thing to press.
    Bright,
    Green,
    Orange,
    /// A switch, on or off.
    Switch(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Middle,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub size: f32,
    pub bold: bool,
    pub soft: bool,
    pub struck: bool,
    pub lines: u32,
    pub align: Align,
    /// A time that changes by the second: its digits stay in place.
    pub even: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub fill: Fill,
    pub radius: f32,
    /// And how large it is drawn.
    pub symbol: Option<(PanelSymbol, f32)>,
    pub text: String,
    pub soft: bool,
    /// Muted.
    pub red: bool,
    /// Its sign, upside down.
    pub turned: bool,
    /// A time that changes by the second: its digits stay in place.
    pub counting: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Tab {
        symbol: PanelSymbol,
        name: String,
        chosen: bool,
    },
    /// The green dot. `on`: Session Desk is running.
    Dot {
        on: bool,
    },
    /// What text is written on.
    Track,
    Cover(Cover),
    Label(Label),
    Button(Button),
    /// The text being written; the view draws it by itself.
    Line,
    /// What a group of controls is on, with corners this round.
    Tile(f32),
    /// The timer: how much of its time is left, if it is under way.
    Ring {
        part: Option<f32>,
        faint: bool,
    },
    Slider {
        percent: u8,
        /// Muted.
        quiet: bool,
    },
    /// An app's, or its place until there is one.
    Icon(Option<Rc<IconImage>>),
}

/// While which row is under the pointer a part shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Always,
    Over(usize),
    NotOver(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub key: Key,
    pub rect: Rect,
    pub piece: Piece,
    pub hit: Option<Hit>,
    /// Scrolls with the list.
    pub listed: bool,
    pub when: When,
    /// From before Session Desk went away, or of an app that is muted.
    pub old: bool,
    /// Comes out as its tile unfolds.
    pub folded: bool,
}

pub struct Layout {
    pub parts: Vec<Part>,
    /// Where the list shows, if there is one.
    pub list: Option<Rect>,
}

fn list_from(top: f32) -> Rect {
    let end = MIDDLE.y + MIDDLE.height;
    rect(LEFT - OUT, top, INNER + 2.0 * OUT, end - top)
}

/// How wide a text of this size is, in bold or not.
pub trait Measure: Fn(&str, f32, bool) -> f32 {}
impl<F: Fn(&str, f32, bool) -> f32> Measure for F {}

pub(super) const fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

pub fn contains(rect: Rect, (x, y): (f32, f32)) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

pub(super) fn label(text: &str, size: f32) -> Label {
    Label {
        text: text.to_owned(),
        size,
        bold: false,
        soft: false,
        struck: false,
        lines: 1,
        align: Align::Start,
        even: false,
    }
}

impl Label {
    pub(super) fn bold(self) -> Self {
        Self { bold: true, ..self }
    }

    pub(super) fn soft(self) -> Self {
        Self { soft: true, ..self }
    }

    pub(super) fn at(self, align: Align) -> Self {
        Self { align, ..self }
    }
}

pub(super) fn button(fill: Fill, text: &str) -> Button {
    Button {
        fill,
        radius: TALL / 2.0,
        symbol: None,
        text: text.to_owned(),
        soft: false,
        red: false,
        turned: false,
        counting: false,
    }
}

fn sign(symbol: PanelSymbol) -> Button {
    Button {
        symbol: Some((symbol, 15.0)),
        ..button(Fill::Button, "")
    }
}

pub(super) fn part(key: Key, rect: Rect, piece: Piece) -> Part {
    Part {
        key,
        rect,
        piece,
        hit: None,
        listed: false,
        when: When::Always,
        old: false,
        folded: false,
    }
}

impl Part {
    pub(super) fn hit(self, hit: Hit) -> Self {
        Self {
            hit: Some(hit),
            ..self
        }
    }
}

pub fn lay_out(face: &Face, words: &Words<'_>, measure: &impl Measure) -> Layout {
    let mut parts = tabs(face.tab, words.tabs);
    let mut list = None;
    let rows_from = MIDDLE.y + AFTER;
    match &face.page {
        Page::Card(card) => {
            let place = measure(&card.place, 11.5, false).ceil().min(90.0);
            let beside = INNER - TALL - 9.0 - place - 9.0;
            let end = LEFT + INNER - place;
            let alone = card.about.is_empty();
            let song = if alone {
                rect(TEXT, BODY, beside, TALL)
            } else {
                rect(TEXT, BODY - 1.0, beside, 15.0)
            };
            let text = |text: Label| Piece::Label(text);
            let mut on_card = vec![
                part(Key::Cover, cover_at(BODY), Piece::Cover(card.cover.clone())).hit(Hit::Card),
                part(Key::Song, song, text(label(&card.song, 12.5).bold())).hit(Hit::Card),
                part(
                    Key::Place,
                    rect(end, BODY, place, TALL),
                    text(label(&card.place, 11.5).soft().at(Align::End)),
                ),
                part(
                    Key::Title,
                    rect(LEFT, BODY + TALL, INNER, ACTIONS - BODY - TALL),
                    text(Label {
                        lines: 3,
                        struck: card.ticked,
                        soft: card.ticked,
                        ..label(&card.title, 14.5).bold()
                    }),
                )
                .hit(Hit::Card),
            ];
            if !alone {
                on_card.push(part(
                    Key::About,
                    rect(TEXT, BODY + 14.0, beside, 14.0),
                    text(label(&card.about, 11.5).soft()),
                ));
            }
            let width = (INNER - 14.0) / 3.0;
            let action = |at: f32| rect(LEFT + at * (width + 7.0), ACTIONS, width, TALL);
            let done = Button {
                symbol: Some((PanelSymbol::Tick, 14.0)),
                ..button(
                    if card.ticked {
                        Fill::Green
                    } else {
                        Fill::Button
                    },
                    words.done,
                )
            };
            let (fill, symbol) = if card.timed {
                (Fill::Orange, PanelSymbol::Stop)
            } else {
                (Fill::Button, PanelSymbol::Play)
            };
            let timer = Button {
                symbol: Some((symbol, 14.0)),
                counting: card.timed,
                ..button(fill, &card.time)
            };
            let later = button(Fill::Button, words.not_now);
            on_card.extend([
                part(Key::Done, action(0.0), Piece::Button(done)).hit(Hit::Done),
                part(Key::Timer, action(1.0), Piece::Button(timer)).hit(Hit::Timer),
                part(Key::NotNow, action(2.0), Piece::Button(later)).hit(Hit::NotNow),
            ]);
            for mut one in on_card {
                if face.old {
                    (one.old, one.hit) = (true, None);
                }
                parts.push(one);
            }
        }
        Page::Words(text) => {
            let text = Label {
                lines: 3,
                ..label(text, 12.5).soft().at(Align::Middle)
            };
            parts.push(part(
                Key::Words,
                rect(LEFT, BODY, INNER, MIDDLE.height - 20.0),
                Piece::Label(text),
            ));
        }
        Page::Songs(rows) => {
            list = Some(list_from(MIDDLE.y));
            parts.extend(listed(rows, rows_from, Hit::Song, face.old, measure));
        }
        Page::Happened(rows) => {
            list = Some(list_from(MIDDLE.y));
            parts.extend(listed(rows, rows_from, Hit::Happened, face.old, measure));
        }
        Page::Notes(rows) => {
            list = Some(list_from(MIDDLE.y));
            parts.extend(listed(rows, rows_from, Hit::Note, face.old, measure));
        }
        Page::Note { song, text } => {
            let back = rect(LEFT, BODY, TALL, TALL);
            parts
                .push(part(Key::Back, back, Piece::Button(sign(PanelSymbol::Back))).hit(Hit::Back));
            let open = measure(words.open, 12.5, true).ceil() + 26.0;
            let after = LEFT + TALL + 8.0;
            let end = LEFT + INNER - open;
            parts.push(part(
                Key::NoteSong,
                rect(after, BODY, end - after - 8.0, TALL),
                Piece::Label(label(song, 13.0).bold()),
            ));
            if !face.old {
                let words = Piece::Button(button(Fill::Button, words.open));
                let place = rect(end, BODY, open, TALL);
                parts.push(part(Key::NoteOpen, place, words).hit(Hit::NoteSong));
            }
            let top = BODY + TALL + 5.0;
            list = Some(list_from(top));
            let text = Label {
                lines: NOTE_LINES,
                ..label(text, 13.0)
            };
            // Its height is known once it is drawn.
            let mut text = part(Key::Note, rect(LEFT, top, INNER, 0.0), Piece::Label(text));
            text.listed = true;
            parts.push(text);
        }
    }
    parts.extend(foot_of(face));
    Layout { parts, list }
}

/// The words on what is always there.
pub struct Words<'a> {
    pub tabs: [&'a str; 3],
    pub done: &'a str,
    pub not_now: &'a str,
    pub open: &'a str,
    pub start: &'a str,
    pub minutes: &'a str,
    pub working: &'a str,
    pub over: &'a str,
    pub play_on: &'a str,
    pub no_apps: &'a str,
}

impl Words<'_> {
    pub fn of(t: &Strings) -> Words<'static> {
        Words {
            tabs: [t.desk_next, t.desk_recent, t.desk_notes],
            done: t.desk_done,
            not_now: t.desk_not_now,
            open: t.desk_open,
            start: t.timer_start,
            minutes: t.timer_unit,
            working: t.control_working,
            over: t.timer_over,
            play_on: t.control_play_on,
            no_apps: t.control_no_apps,
        }
    }
}

fn tabs(chosen: Tab, names: [&str; 3]) -> Vec<Part> {
    let symbols = [PanelSymbol::Next, PanelSymbol::Recent, PanelSymbol::Note];
    let width = (TILE.width - 2.0 * AROUND) / 3.0;
    let mut parts = Vec::with_capacity(12);
    for (at, (tab, name)) in TABS.into_iter().zip(names).enumerate() {
        let x = TILE.x + AROUND + width * at as f32;
        let place = rect(x, TILE.y + AROUND, width, SHELVES[0].height - 2.0 * AROUND);
        let piece = Piece::Tab {
            symbol: symbols[at],
            name: name.to_owned(),
            chosen: tab == chosen,
        };
        parts.push(part(Key::Tab(at), place, piece).hit(Hit::Tab(tab)));
    }
    parts
}

/// The bottom shelf: a song, a line of text, and the dot.
fn foot_of(face: &Face) -> Vec<Part> {
    let end = rect(LEFT + INNER - TALL, FOOT, TALL, TALL);
    let line = rect(TEXT, FOOT, end.x - 9.0 - TEXT, TALL);
    match &face.foot {
        // The song to look for is written in the same place, all along it.
        Foot::None if face.field.is_some() => {
            let line = rect(LEFT, FOOT, end.x - 9.0 - LEFT, TALL);
            let cross = Piece::Button(sign(PanelSymbol::Cross));
            vec![
                part(Key::Line, line, Piece::Line).hit(Hit::Field),
                part(Key::Back, end, cross).hit(Hit::Back),
            ]
        }
        Foot::None => Vec::new(),
        Foot::Add(cover) => {
            let dot = Piece::Dot { on: true };
            let cover = Piece::Cover(cover.clone());
            vec![
                part(Key::AddCover, cover_at(FOOT), cover).hit(Hit::Pick),
                part(Key::Line, line, Piece::Line).hit(Hit::Field),
                part(Key::Add, end, dot).hit(Hit::Add),
            ]
        }
        Foot::Closed {
            cover,
            words: why,
            start,
        } => {
            let line = match cover {
                Some(_) => line,
                None => rect(LEFT, FOOT, end.x - 9.0 - LEFT, TALL),
            };
            let words = rect(line.x + 10.0, FOOT, line.width - 14.0, TALL);
            let why = Piece::Label(label(why, 12.5).soft());
            let dot = Piece::Dot { on: false };
            let mut parts = vec![
                part(Key::Track, line, Piece::Track),
                part(Key::Closed, words, why),
                Part {
                    hit: start.then_some(Hit::Start),
                    ..part(Key::Add, end, dot)
                },
            ];
            if let Some(cover) = cover {
                let cover = Piece::Cover(cover.clone());
                parts.push(Part {
                    old: true,
                    ..part(Key::AddCover, cover_at(FOOT), cover)
                });
            }
            parts
        }
    }
}

/// The cover at the start of a line that begins at `top`.
fn cover_at(top: f32) -> Rect {
    rect(LEFT + 1.0, top + 1.0, COVER, COVER)
}

fn listed(
    rows: &[Row],
    top: f32,
    hit: impl Fn(usize) -> Hit,
    old: bool,
    measure: &impl Measure,
) -> Vec<Part> {
    let mut parts = Vec::with_capacity(rows.len() * 5);
    for (at, row) in rows.iter().enumerate() {
        let y = top + ROW * at as f32;
        let end = measure(&row.end, 11.5, false).ceil().min(90.0);
        let after = if row.end.is_empty() { 0.0 } else { end + 9.0 };
        let wide = INNER - TALL - 9.0 - after;
        let back = Button {
            radius: 9.0,
            ..button(Fill::Clear, "")
        };
        let mut add = |key: InRow, place: Rect, piece: Piece, hit: Option<Hit>, when: When| {
            parts.push(Part {
                hit,
                listed: true,
                when,
                old: old && key != InRow::Back,
                ..part(Key::Row(at, key), place, piece)
            });
        };
        let whole = rect(LEFT - OUT, y, INNER + 2.0 * OUT, ROW);
        let hit = (!old).then(|| hit(at));
        let always = When::Always;
        add(InRow::Back, whole, Piece::Button(back), hit, always);
        let cover = Piece::Cover(row.cover.clone());
        add(InRow::Cover, cover_at(y + 4.5), cover, None, always);
        let song = Piece::Label(label(&row.song, 13.5).bold());
        if row.about.is_empty() {
            add(InRow::Song, rect(TEXT, y, wide, ROW), song, None, always);
        } else {
            let place = rect(TEXT, y + 2.0, wide, 17.0);
            add(InRow::Song, place, song, None, always);
            let about = Piece::Label(label(&row.about, 11.5).soft());
            let place = rect(TEXT, y + 19.0, wide, 15.0);
            add(InRow::About, place, about, None, always);
        }
        let undo = row.ticked && !old;
        if !row.end.is_empty() {
            let place = rect(LEFT + INNER - end, y, end, ROW);
            let when = if undo { When::NotOver(at) } else { always };
            let text = Piece::Label(label(&row.end, 11.5).soft().at(Align::End));
            add(InRow::End, place, text, None, when);
        }
        if undo {
            let place = rect(LEFT + INNER - 27.0, y + 4.5, TALL, TALL);
            let undo = Piece::Button(sign(PanelSymbol::Undo));
            let restore = Some(Hit::Restore(at));
            add(InRow::Restore, place, undo, restore, When::Over(at));
        }
    }
    parts
}

/// Which row a hit belongs to.
pub fn row_of(hit: Option<Hit>) -> Option<usize> {
    match hit? {
        Hit::Song(row) | Hit::Happened(row) | Hit::Restore(row) | Hit::Note(row) => Some(row),
        _ => None,
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
pub mod tests;
