//! What Session Desk tells about songs and their cards, and what follows from
//! it: which card is next, what happened lately, which song a name means.
//!
//! Everything but the names and identifiers may be missing, and anything not
//! known here is passed over: Session Desk grows on its own.
use serde::Deserialize;

/// All songs: those with cards, the last touched first, and the others.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Desk {
    pub songs: Vec<Song>,
    pub others: Vec<Song>,
    pub recent: Vec<Session>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Song {
    pub id: String,
    pub name: String,
    /// The names of its FL Studio projects.
    pub files: Vec<String>,
    pub columns: Vec<Column>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Column {
    pub name: String,
    /// "way" (what is in the way), "ideas", "done", or nothing.
    pub kind: String,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub title: String,
    pub done: bool,
    /// Chosen in Session Desk to be the next one of its song.
    pub next: bool,
    /// How many minutes it should take.
    pub size: Option<u32>,
    /// Milliseconds since 1970, when known.
    pub added: Option<i64>,
    pub done_at: Option<i64>,
}

/// A stretch of work on a song, in milliseconds since 1970.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Session {
    pub song: String,
    pub name: String,
    pub start: i64,
    pub end: i64,
}

/// A song's notes.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: String,
    pub name: String,
    pub text: String,
}

/// An open card, with where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Up<'a> {
    pub song: &'a Song,
    pub column: &'a Column,
    pub card: &'a Card,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What<'a> {
    /// Worked on the song since then.
    Worked {
        since: i64,
    },
    Ticked(&'a Card),
    Added(&'a Card),
}

/// Something that happened to a song, in milliseconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Happened<'a> {
    pub at: i64,
    pub song: &'a str,
    pub name: &'a str,
    pub what: What<'a>,
}

impl Song {
    /// Its open cards, the one to do first at the front, by Session Desk's own
    /// rule: the one chosen as next, then what is in the way, then the rest.
    pub fn open_cards(&self) -> impl Iterator<Item = Up<'_>> {
        let order = [(true, true), (true, false), (false, true), (false, false)];
        order.into_iter().flat_map(move |(next, way)| {
            let columns = self.columns.iter().filter(move |column| {
                !matches!(column.kind.as_str(), "done" | "ideas") && (column.kind == "way") == way
            });
            columns.flat_map(move |column| {
                let cards = column.cards.iter();
                cards
                    .filter(move |card| !card.done && card.next == next)
                    .map(move |card| Up {
                        song: self,
                        column,
                        card,
                    })
            })
        })
    }
}

impl Desk {
    /// Every song, those with cards first.
    pub fn all(&self) -> impl Iterator<Item = &Song> {
        self.songs.iter().chain(&self.others)
    }

    #[must_use]
    pub fn song(&self, id: &str) -> Option<&Song> {
        self.all().find(|song| song.id == id)
    }

    #[must_use]
    pub fn card(&self, song: &str, card: &str) -> Option<&Card> {
        self.song(song)?
            .columns
            .iter()
            .flat_map(|column| &column.cards)
            .find(|one| one.id == card)
    }

    /// All open cards in the order to do them, those of the song `open` first.
    #[must_use]
    pub fn up_next(&self, open: Option<&str>) -> Vec<Up<'_>> {
        let is_open = |song: &&Song| Some(song.id.as_str()) == open;
        let first = self.songs.iter().filter(is_open);
        let rest = self.songs.iter().filter(|song| !is_open(song));
        first.chain(rest).flat_map(Song::open_cards).collect()
    }

    /// The songs with `words` in their name: first those that start with
    /// them, then as they come.
    #[must_use]
    pub fn find(&self, words: &str) -> Vec<&Song> {
        let words = words.trim().to_lowercase();
        let mut found: Vec<(bool, &Song)> = self
            .all()
            .filter_map(|song| {
                let at = song.name.to_lowercase().find(&words)?;
                Some((at > 0, song))
            })
            .collect();
        found.sort_by_key(|(inside, _)| *inside);
        found.into_iter().map(|(_, song)| song).collect()
    }

    /// The song an FL Studio project belongs to: one that lists the file, or
    /// else the one it is named after ("Paper Boats v3.flp"). Of several with
    /// a file of that name, the one worked on last.
    #[must_use]
    pub fn open_in(&self, file: &str) -> Option<&Song> {
        let file = file.trim().to_lowercase();
        let lists = |song: &&Song| song.files.iter().any(|own| own.to_lowercase() == file);
        let last = |song: &&Song| {
            let place = self.recent.iter().position(|one| one.song == song.id);
            place.unwrap_or(usize::MAX)
        };
        // The first of those that were not worked on at all.
        if let Some(song) = self.all().filter(lists).min_by_key(last) {
            return Some(song);
        }
        let stem = file.strip_suffix(".flp").unwrap_or(&file).trim();
        self.all()
            .filter(|song| {
                let name = song.name.trim().to_lowercase();
                name.chars().count() > 2
                    && stem
                        .strip_prefix(&name)
                        .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
            })
            .max_by_key(|song| song.name.trim().len())
    }

    /// What happened lately, the newest first. A card whose time is not known
    /// is left out: it is never guessed.
    #[must_use]
    pub fn happened(&self) -> Vec<Happened<'_>> {
        let worked = self.recent.iter().map(|session| Happened {
            at: session.end,
            song: &session.song,
            name: &session.name,
            what: What::Worked {
                since: session.start,
            },
        });
        let cards = self.songs.iter().flat_map(|song| {
            let cards = song.columns.iter().flat_map(|column| &column.cards);
            cards.filter_map(move |card| {
                let (at, what) = if card.done {
                    (card.done_at?, What::Ticked(card))
                } else {
                    (card.added?, What::Added(card))
                };
                Some(Happened {
                    at,
                    song: &song.id,
                    name: &song.name,
                    what,
                })
            })
        });
        let mut all: Vec<_> = worked.chain(cards).collect();
        all.sort_by_key(|one| std::cmp::Reverse(one.at));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn desk() -> Desk {
        serde_json::from_value(json!({
            "id": 1, "ok": true, "something": { "new": [1, 2] },
            "songs": [
                { "id": "a", "name": "Paper Boats", "main": "x", "columns": [
                    { "id": "1", "name": "Ideas", "kind": "ideas", "cards": [{ "id": "a0", "title": "Someday" }] },
                    { "id": "2", "name": "To do", "kind": "", "cards": [
                        { "id": "a1", "title": "Bass", "done": false, "added": 50 },
                        { "id": "a2", "title": "Drums", "done": true, "doneAt": 70, "added": 10 },
                        { "id": "a3", "title": "Harmony", "next": true, "size": 45 },
                    ] },
                    { "id": "3", "name": "In the way", "kind": "way", "cards": [
                        { "id": "a4", "title": "It clicks" }, { "id": "a5", "title": "No sound", "next": true },
                    ] },
                    { "id": "4", "name": "Done", "kind": "done", "cards": [{ "id": "a6", "title": "Left here" }] },
                ] },
                { "id": "b", "name": "Night Ferry", "files": ["ferry final 2.flp"], "columns": [
                    { "id": "5", "name": "To do", "cards": [{ "id": "b1", "title": "Mix" }] },
                ] },
            ],
            "others": [{ "id": "c", "name": "Ferry" }, { "id": "d", "name": "ÅÄÖ Paper" }, { "id": "e", "name": "" }],
            "recent": [{ "song": "c", "name": "Ferry", "start": 40, "end": 60 }],
        }))
        .unwrap_or_default()
    }

    fn cards(open: Option<&str>) -> Vec<String> {
        let desk = desk();
        let up = desk.up_next(open);
        up.iter().map(|up| up.card.id.clone()).collect()
    }

    #[test]
    fn the_chosen_card_should_come_first_and_then_what_is_in_the_way() {
        assert_eq!(cards(None), ["a5", "a3", "a4", "a1", "b1"]);
    }

    #[test]
    fn the_song_open_in_fl_studio_should_come_first() {
        assert_eq!(cards(Some("b")), ["b1", "a5", "a3", "a4", "a1"]);
        // It has no cards, or is not known.
        assert_eq!(cards(Some("c")), cards(None));
        assert_eq!(cards(Some("nowhere")), cards(None));
    }

    #[test]
    fn missing_fields_should_be_known_to_be_missing() {
        let desk = desk();
        assert_eq!(desk.card("a", "a3").and_then(|card| card.size), Some(45));
        assert_eq!(desk.card("a", "a4").and_then(|card| card.size), None);
        assert_eq!(desk.card("a", "a4").and_then(|card| card.added), None);
        assert!(desk.card("b", "a4").is_none());
    }

    #[test]
    fn what_happened_should_come_newest_first_and_never_guess_a_time() {
        let desk = desk();
        let all: Vec<_> = desk
            .happened()
            .iter()
            .map(|one| {
                let what = match one.what {
                    What::Worked { since } => format!("worked {since}"),
                    What::Ticked(card) => format!("ticked {}", card.id),
                    What::Added(card) => format!("added {}", card.id),
                };
                (one.at, one.name.to_owned(), what)
            })
            .collect();
        let expected = [
            (70, "Paper Boats", "ticked a2"),
            (60, "Ferry", "worked 40"),
            (50, "Paper Boats", "added a1"),
        ];
        assert_eq!(
            all,
            expected.map(|(at, name, what)| (at, name.to_owned(), what.to_owned()))
        );
    }

    #[test]
    fn a_song_should_be_found_by_any_part_of_its_name() {
        let desk = desk();
        let found = |words| -> Vec<&str> {
            let songs = desk.find(words);
            songs.iter().map(|song| song.id.as_str()).collect()
        };
        assert_eq!(found(""), ["a", "b", "c", "d", "e"]);
        assert_eq!(found("  FERRY "), ["c", "b"], "the start of a name first");
        assert_eq!(found("åäö"), ["d"]);
        assert_eq!(found("paper"), ["a", "d"]);
        assert!(found("nothing like it").is_empty());
    }

    #[test]
    fn a_project_should_belong_to_the_song_that_lists_it_or_shares_its_name() {
        let desk = desk();
        let song = |file| desk.open_in(file).map(|song| song.id.as_str());
        assert_eq!(song("Ferry Final 2.flp"), Some("b"), "listed");
        assert_eq!(song("paper boats.flp"), Some("a"));
        assert_eq!(song("Paper Boats_v3 (mix).flp"), Some("a"));
        assert_eq!(song("ferry 7.flp"), Some("c"));
        assert_eq!(song("Ferryman.flp"), None, "another word");
        assert_eq!(song("untitled.flp"), None);
        assert_eq!(song(""), None);
    }

    #[test]
    fn of_two_songs_with_the_same_file_the_last_one_worked_on_is_open() {
        let song = |id: &str| Song {
            id: id.into(),
            files: vec!["Untitled.flp".into()],
            ..Song::default()
        };
        let session = |song: &str| Session {
            song: song.into(),
            ..Session::default()
        };
        let mut desk = Desk {
            songs: vec![song("a"), song("b"), song("c")],
            ..Desk::default()
        };
        let open = |desk: &Desk| desk.open_in("untitled.FLP").map(|song| song.id.clone());
        assert_eq!(open(&desk).as_deref(), Some("a"));
        desk.recent = vec![session("z"), session("c"), session("b")];
        assert_eq!(open(&desk).as_deref(), Some("c"));
    }
}
