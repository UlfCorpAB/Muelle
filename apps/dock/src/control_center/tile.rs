//! Session Desk in the control center: what is shown, and what each click
//! and each piece of news does. No drawing, no windows, no waiting.
//!
//! What the user does shows at once. Session Desk hears of it at the same
//! time, and if it refuses, it is taken back.
use super::field::Field;
use muelle_desk::{Ask, Card, Column, Desk, Error, Happened, News, Note, Song, Up};
use std::time::{Duration, Instant};

/// How long a ticked card stays, for a second click to take it back.
const TICKED: Duration = Duration::from_millis(900);
/// Session Desk's longest title.
const LONGEST_TITLE: usize = 500;
const LONGEST_SEARCH: usize = 60;
/// A card without a length of its own.
pub const USUAL_MINUTES: u32 = 25;
const MOST_ROWS: usize = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Next,
    Recent,
    Notes,
}

pub const TABS: [Tab; 3] = [Tab::Next, Tab::Recent, Tab::Notes];

/// What can be clicked. The numbers count the rows in view of `Body`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(Tab),
    /// The card's title and cover: its song in Session Desk.
    Card,
    Done,
    Timer,
    NotNow,
    /// The song that a new card goes to.
    Pick,
    Field,
    Add,
    /// Out of the search, or of a note.
    Back,
    Song(usize),
    Happened(usize),
    /// Puts a ticked card back.
    Restore(usize),
    Note(usize),
    /// The song of the note being read.
    NoteSong,
    Start,
    /// Below Session Desk's part.
    Control(super::controls::Control),
}

/// How often something was taken back or had no words, and how often a card
/// was added: the tile shakes, or its dot swells, each time one grows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub refused: u32,
    pub added: u32,
}

/// What the app has to do after a click, besides drawing again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    /// Start Session Desk's helper.
    Start,
    /// Start the work timer on a card, instead of whatever it was doing.
    Time {
        on: Id,
        minutes: u32,
    },
    StopTime,
    /// Session Desk's window is coming: make room for it.
    Close,
}

/// A card: its song's identifier and its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Id {
    pub song: String,
    pub card: String,
}

impl Id {
    fn of(up: &Up<'_>) -> Self {
        Self {
            song: up.song.id.clone(),
            card: up.card.id.clone(),
        }
    }

    fn is(&self, up: &Up<'_>) -> bool {
        self.song == up.song.id && self.card == up.card.id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alive {
    /// Not known yet: the panel has just opened.
    Unknown,
    Here,
    Gone,
}

/// The card shown in Next up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown<'a> {
    pub up: Up<'a>,
    /// Its place among the open ones, from 1, and how many there are.
    pub place: usize,
    pub count: usize,
    /// Just ticked.
    pub ticked: bool,
    /// The song is open in FL Studio.
    pub open: bool,
}

/// What the tile shows under its tabs.
#[derive(Debug, PartialEq)]
pub enum Body<'a> {
    /// Nothing is known yet.
    Empty,
    Card(Shown<'a>),
    NothingLeft,
    Songs(Vec<&'a Song>),
    Happened(Vec<Happened<'a>>),
    Notes(&'a [Note]),
    Note(&'a Note),
}

/// Something asked of Session Desk that has not been answered.
struct Asked {
    id: u64,
    what: Change,
}

#[derive(Clone)]
enum Change {
    Tick { id: Id, done: bool },
    Add { id: Id, title: String },
}

pub struct Tile {
    desk: Option<Desk>,
    notes: Option<Vec<Note>>,
    alive: Alive,
    asked: Vec<Asked>,
    tab: Tab,
    /// Shown in Next up, for as long as it is open and not skipped.
    current: Option<Id>,
    /// The card just ticked, until when it can be taken back, and its place.
    ticked: Option<(Id, Instant, usize, usize)>,
    skipped: Vec<Id>,
    /// Choosing the song for a new card.
    picking: bool,
    /// That song, if one was chosen; otherwise the shown card's.
    add_to: Option<String>,
    reading: Option<String>,
    title: Field,
    search: Field,
    /// The project open in FL Studio.
    project: Option<String>,
    /// The card the work timer is on.
    timed: Option<Id>,
    counts: Counts,
}

impl Default for Tile {
    fn default() -> Self {
        Self {
            desk: None,
            notes: None,
            alive: Alive::Unknown,
            asked: Vec::new(),
            tab: Tab::Next,
            current: None,
            ticked: None,
            skipped: Vec::new(),
            picking: false,
            add_to: None,
            reading: None,
            title: Field::new(LONGEST_TITLE),
            search: Field::new(LONGEST_SEARCH),
            project: None,
            timed: None,
            counts: Counts::default(),
        }
    }
}

/// Sends something to Session Desk; the number its answer will have.
pub trait Asker: FnMut(Ask) -> Option<u64> {}
impl<F: FnMut(Ask) -> Option<u64>> Asker for F {}

impl Tile {
    /// The panel opens: from the start, but with the cards seen last and
    /// whatever was being written.
    pub fn open(&mut self, project: Option<String>, timed: Option<Id>) {
        let old = std::mem::take(self);
        *self = Self {
            desk: old.desk,
            title: old.title,
            counts: old.counts,
            project,
            timed,
            ..Self::default()
        };
        self.settle();
    }

    pub fn alive(&self) -> Alive {
        self.alive
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    pub fn set_timed(&mut self, timed: Option<Id>) {
        self.timed = timed;
    }

    /// What a card is about.
    pub fn title_of(&self, id: &Id) -> Option<String> {
        let card = self.desk.as_ref()?.card(&id.song, &id.card)?;
        Some(card.title.clone())
    }

    pub fn is_picking(&self) -> bool {
        self.picking
    }

    /// Whether the card shown is the one the work timer is on.
    pub fn is_timed(&self) -> bool {
        let shown = self.current.as_ref();
        shown.is_some() && shown == self.timed.as_ref()
    }

    pub fn body(&self) -> Body<'_> {
        let Some(desk) = &self.desk else {
            return Body::Empty;
        };
        if self.picking {
            let mut songs = desk.find(self.search.text());
            songs.truncate(MOST_ROWS);
            return Body::Songs(songs);
        }
        match self.tab {
            Tab::Next => self.shown().map_or(Body::NothingLeft, Body::Card),
            Tab::Recent => Body::Happened(self.happened(desk)),
            Tab::Notes => match (&self.notes, self.note()) {
                (_, Some(note)) => Body::Note(note),
                (Some(notes), None) => Body::Notes(notes),
                (None, None) => Body::Empty,
            },
        }
    }

    fn happened<'a>(&self, desk: &'a Desk) -> Vec<Happened<'a>> {
        let mut all = desk.happened();
        all.truncate(MOST_ROWS);
        all
    }

    fn note(&self) -> Option<&Note> {
        let id = self.reading.as_ref()?;
        self.notes.as_ref()?.iter().find(|note| note.id == *id)
    }

    /// The song a new card goes to, when one can be added.
    pub fn target(&self) -> Option<&Song> {
        if self.picking || self.alive == Alive::Gone {
            return None;
        }
        self.goes_to()
    }

    /// The song on the bottom shelf.
    pub fn goes_to(&self) -> Option<&Song> {
        let desk = self.desk.as_ref()?;
        let chosen = self.add_to.as_deref().and_then(|id| desk.song(id));
        let shown = || desk.song(&self.current.as_ref()?.song);
        let open = || desk.open_in(self.project.as_deref()?);
        chosen
            .or_else(shown)
            .or_else(open)
            .or_else(|| desk.all().next())
    }

    /// The text field in view.
    pub fn field(&self) -> Option<&Field> {
        if self.picking {
            Some(&self.search)
        } else {
            self.target().map(|_| &self.title)
        }
    }

    pub fn field_mut(&mut self) -> Option<&mut Field> {
        if self.picking {
            Some(&mut self.search)
        } else if self.target().is_some() {
            Some(&mut self.title)
        } else {
            None
        }
    }

    fn shown(&self) -> Option<Shown<'_>> {
        let desk = self.desk.as_ref()?;
        let open = self.project.as_deref().and_then(|file| desk.open_in(file));
        let open = open.map(|song| song.id.as_str());
        let up = desk.up_next(open);
        let with = |up: Up<'_>| Some(up.song.id.as_str()) == open;
        if let Some((id, _, place, count)) = &self.ticked {
            let up = find(desk, id)?;
            return Some(Shown {
                up,
                place: *place,
                count: *count,
                ticked: true,
                open: with(up),
            });
        }
        let at = up
            .iter()
            .position(|up| self.current.as_ref().is_some_and(|id| id.is(up)))?;
        Some(Shown {
            up: up[at],
            place: at + 1,
            count: up.len(),
            ticked: false,
            open: with(up[at]),
        })
    }

    /// Keeps the shown card while it is open, or takes the next one that was
    /// not skipped. Once all have been skipped they come round again.
    fn settle(&mut self) {
        let Some(desk) = &self.desk else {
            return;
        };
        let open = self.project.as_deref().and_then(|file| desk.open_in(file));
        let up = desk.up_next(open.map(|song| song.id.as_str()));
        let is = |id: &Id, up: &Up<'_>| id.is(up);
        if self.ticked.is_some()
            || self
                .current
                .as_ref()
                .is_some_and(|id| up.iter().any(|up| is(id, up)))
        {
            return;
        }
        let fresh = |up: &&Up<'_>| !self.skipped.iter().any(|id| is(id, up));
        let next = up.iter().find(fresh).map(Id::of);
        let first = up.first().map(Id::of);
        if next.is_none() {
            self.skipped.clear();
        }
        self.current = next.or(first);
    }

    /// When something has to happen by itself.
    pub fn later(&self) -> Option<Instant> {
        self.ticked.as_ref().map(|(_, until, ..)| *until)
    }

    /// Whether anything changed.
    pub fn on_time(&mut self, now: Instant) -> bool {
        let over = self.later().is_some_and(|until| until <= now);
        if over {
            (self.ticked, self.current) = (None, None);
            self.settle();
        }
        over
    }

    pub fn take(&mut self, news: News, now: Instant) {
        match news {
            News::Desk(desk) => {
                self.alive = Alive::Here;
                self.desk = Some(desk);
                // It may be from just before what was asked since.
                for change in self.changes() {
                    self.apply(&change);
                }
                if let Some((id, until, ..)) = &self.ticked
                    && (*until <= now || self.find(id).is_none())
                {
                    (self.ticked, self.current) = (None, None);
                }
            }
            News::Gone => self.alive = Alive::Gone,
            News::Notes(notes) => self.notes = Some(notes),
            News::Answer { id, result } => {
                let at = self.asked.iter().position(|asked| asked.id == id);
                let asked = at.map(|at| self.asked.remove(at));
                if let (Some(asked), Err(error)) = (asked, result) {
                    self.take_back(asked.what, &error);
                }
            }
        }
        self.settle();
    }

    fn changes(&self) -> Vec<Change> {
        self.asked.iter().map(|asked| asked.what.clone()).collect()
    }

    fn find(&self, id: &Id) -> Option<Up<'_>> {
        find(self.desk.as_ref()?, id)
    }

    fn ask(&mut self, what: Change, send: &mut impl Asker) {
        self.apply(&what);
        let ask = match &what {
            Change::Tick { id, done } => Ask::Tick {
                song: id.song.clone(),
                card: id.card.clone(),
                done: *done,
            },
            Change::Add { id, title } => Ask::Add {
                song: id.song.clone(),
                title: title.clone(),
                key: id.card.clone(),
            },
        };
        match send(ask) {
            Some(id) => self.asked.push(Asked { id, what }),
            None => self.take_back(what, &Error::Stopped),
        }
    }

    /// Makes a change to the cards kept here.
    fn apply(&mut self, change: &Change) {
        let Some(desk) = &mut self.desk else {
            return;
        };
        match change {
            Change::Tick { id, done } => {
                if let Some(card) = card_mut(desk, id) {
                    card.done = *done;
                    card.done_at = done.then(milliseconds);
                }
            }
            Change::Add { id, title } => {
                if desk.card(&id.song, &id.card).is_some() {
                    return;
                }
                if let Some(at) = desk.others.iter().position(|song| song.id == id.song) {
                    let song = desk.others.remove(at);
                    desk.songs.insert(0, song);
                }
                let Some(song) = desk.songs.iter_mut().find(|song| song.id == id.song) else {
                    return;
                };
                let usual = |column: &Column| !matches!(column.kind.as_str(), "done" | "ideas");
                if !song.columns.iter().any(usual) {
                    song.columns.insert(0, Column::default());
                }
                if let Some(column) = song.columns.iter_mut().find(|column| usual(column)) {
                    column.cards.push(Card {
                        id: id.card.clone(),
                        title: title.clone(),
                        added: Some(milliseconds()),
                        ..Card::default()
                    });
                }
            }
        }
    }

    /// Session Desk did not do it.
    fn take_back(&mut self, change: Change, why: &Error) {
        match change {
            Change::Tick { id, done } => {
                let back = Change::Tick {
                    id: id.clone(),
                    done: !done,
                };
                self.apply(&back);
                self.ticked = None;
                if done {
                    self.current = Some(id);
                }
            }
            Change::Add { id, title } => {
                if let Some(desk) = &mut self.desk {
                    for column in desk.songs.iter_mut().flat_map(|song| &mut song.columns) {
                        column.cards.retain(|card| card.id != id.card);
                    }
                }
                self.add_to = Some(id.song);
                if self.title.is_empty() {
                    self.title.set(&title);
                }
            }
        }
        self.counts.refused += 1;
        if matches!(why, Error::Slow | Error::Windows(_)) {
            self.alive = Alive::Gone;
        }
    }

    pub fn press(&mut self, hit: Hit, now: Instant, send: &mut impl Asker) -> Option<Do> {
        let done = self.act(hit, now, send);
        self.settle();
        done
    }

    fn act(&mut self, hit: Hit, now: Instant, send: &mut impl Asker) -> Option<Do> {
        match hit {
            Hit::Start => return Some(Do::Start),
            Hit::Tab(tab) => {
                (self.tab, self.picking, self.reading) = (tab, false, None);
                if tab == Tab::Notes {
                    send(Ask::Notes);
                }
            }
            Hit::Back => self.back(),
            Hit::Pick => {
                self.picking = true;
                self.search.clear();
            }
            Hit::Song(row) => {
                if let Body::Songs(songs) = self.body() {
                    let id = songs.get(row)?.id.clone();
                    (self.add_to, self.picking) = (Some(id), false);
                }
            }
            Hit::Note(row) => {
                self.reading = Some(self.notes.as_ref()?.get(row)?.id.clone());
            }
            Hit::Card | Hit::Happened(_) | Hit::NoteSong => {
                let song = self.song_at(hit)?;
                if self.alive != Alive::Gone {
                    let song = Some(song);
                    return send(Ask::Show { song }).map(|_| Do::Close);
                }
            }
            // The rest changes something, which only Session Desk can do.
            _ if self.alive == Alive::Gone => {}
            Hit::Done => return self.tick(now, send),
            Hit::Restore(row) => {
                let Body::Happened(all) = self.body() else {
                    return None;
                };
                let one = all.get(row)?;
                let muelle_desk::What::Ticked(card) = one.what else {
                    return None;
                };
                let id = Id {
                    song: one.song.to_owned(),
                    card: card.id.clone(),
                };
                self.ask(Change::Tick { id, done: false }, send);
            }
            Hit::NotNow => {
                if self.ticked.take().is_none() {
                    self.skipped.extend(self.current.take());
                }
                self.current = None;
            }
            Hit::Timer => {
                if self.ticked.is_some() {
                    return None;
                }
                if self.is_timed() {
                    self.timed = None;
                    return Some(Do::StopTime);
                }
                let up = self.shown()?.up;
                let (on, minutes) = (Id::of(&up), up.card.size.unwrap_or(USUAL_MINUTES));
                self.timed = Some(on.clone());
                return Some(Do::Time { on, minutes });
            }
            Hit::Add => self.add(send),
            Hit::Field | Hit::Control(_) => {}
        }
        None
    }

    /// The song behind a card, a row or a note.
    fn song_at(&self, hit: Hit) -> Option<String> {
        Some(match (hit, self.body()) {
            (Hit::Card, Body::Card(shown)) => shown.up.song.id.clone(),
            (Hit::Happened(row), Body::Happened(all)) => all.get(row)?.song.to_owned(),
            (Hit::NoteSong, Body::Note(note)) => note.id.clone(),
            _ => return None,
        })
    }

    fn tick(&mut self, now: Instant, send: &mut impl Asker) -> Option<Do> {
        if let Some((id, ..)) = self.ticked.take() {
            self.current = Some(id.clone());
            self.ask(Change::Tick { id, done: false }, send);
            return None;
        }
        let shown = self.shown()?;
        let (id, place, count) = (Id::of(&shown.up), shown.place, shown.count);
        self.ticked = Some((id.clone(), now + TICKED, place, count));
        self.ask(Change::Tick { id, done: true }, send);
        if self.is_timed() {
            self.timed = None;
            return Some(Do::StopTime);
        }
        None
    }

    fn add(&mut self, send: &mut impl Asker) {
        let title = self.title.text().trim().to_owned();
        let Some(song) = self.target().map(|song| song.id.clone()) else {
            return;
        };
        if title.is_empty() {
            self.counts.refused += 1;
            return;
        }
        self.counts.added += 1;
        let card = muelle_desk::new_key();
        let id = Id { song, card };
        self.title.clear();
        (self.ticked, self.current) = (None, Some(id.clone()));
        self.ask(Change::Add { id, title }, send);
    }

    /// Enter: the first song found, or the card being written.
    pub fn enter(&mut self, send: &mut impl Asker) {
        if self.picking {
            if !self.search.is_empty() {
                self.act(Hit::Song(0), Instant::now(), send);
            }
        } else if self.alive != Alive::Gone {
            self.add(send);
        }
        self.settle();
    }

    /// Escape: out of the search, or else of the note; `false` if there is
    /// nothing to leave but the panel.
    pub fn leave(&mut self) -> bool {
        let inside = self.picking || self.reading.is_some();
        self.back();
        inside
    }

    fn back(&mut self) {
        if self.picking {
            self.picking = false;
        } else {
            self.reading = None;
        }
    }

    /// The tab after this one, or before it.
    pub fn beside(&self, back: bool) -> Tab {
        let at = TABS.iter().position(|tab| *tab == self.tab).unwrap_or(0);
        TABS[(at + if back { TABS.len() - 1 } else { 1 }) % TABS.len()]
    }
}

fn find<'a>(desk: &'a Desk, id: &Id) -> Option<Up<'a>> {
    let song = desk.song(&id.song)?;
    song.columns.iter().find_map(|column| {
        let card = column.cards.iter().find(|card| card.id == id.card)?;
        Some(Up { song, column, card })
    })
}

fn card_mut<'a>(desk: &'a mut Desk, id: &Id) -> Option<&'a mut Card> {
    let song = desk.songs.iter_mut().find(|song| song.id == id.song)?;
    let mut cards = song.columns.iter_mut().flat_map(|column| &mut column.cards);
    cards.find(|card| card.id == id.card)
}

/// Now, as Session Desk writes a time.
pub fn milliseconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

#[cfg(test)]
#[path = "tile_tests.rs"]
mod tests;
