//! The tile in words: everything it shows, as text and flags. `view` draws
//! what differs from the last one.
use super::{
    field::Field,
    tile::{Alive, Body, Id, Tab, Tile},
};
use crate::strings::Strings;
use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use muelle_desk::{Happened, Song, What};
use muelle_shell::system::{day_text, time_text};
use std::hash::{Hash, Hasher};

/// A song's cover: its initials on a grey of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cover {
    pub initials: String,
    /// How light its corner is, in percent.
    pub shade: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFace {
    pub id: Id,
    pub cover: Cover,
    pub song: String,
    pub about: String,
    pub place: String,
    pub title: String,
    pub ticked: bool,
    /// The work timer is on it, or else how long it takes.
    pub timed: bool,
    pub time: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub cover: Cover,
    pub song: String,
    pub about: String,
    pub end: String,
    /// A ticked card, which can be put back.
    pub ticked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Card(Box<CardFace>),
    /// A few words in the middle.
    Words(String),
    Songs(Vec<Row>),
    Happened(Vec<Row>),
    Notes(Vec<Row>),
    Note {
        song: String,
        text: String,
    },
}

/// On the bottom shelf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Foot {
    /// Nothing is known yet, or a song is being looked for there.
    None,
    Add(Cover),
    /// Session Desk is not running; whether it can be started.
    Closed {
        cover: Option<Cover>,
        words: String,
        start: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub tab: Tab,
    pub page: Page,
    pub foot: Foot,
    /// Text being written, and what stands there without any.
    pub field: Option<(Field, String)>,
    /// These are the last cards seen: Session Desk is not running.
    pub old: bool,
}

/// `left`: the time left on the work timer, when it runs. `installed`:
/// whether there is a Session Desk to start.
pub fn face(
    tile: &Tile,
    left: Option<&str>,
    installed: bool,
    now: DateTime<Local>,
    t: &Strings,
) -> Face {
    let old = tile.alive() == Alive::Gone;
    let body = tile.body();
    let page = match &body {
        Body::Empty => Page::Words(String::new()),
        Body::NothingLeft => Page::Words(t.desk_nothing_left.to_owned()),
        Body::Card(shown) => {
            let column = shown.up.column.name.trim();
            let about = match (column.is_empty(), shown.open) {
                (_, false) => column.to_owned(),
                (true, true) => t.desk_open_in_fl.to_owned(),
                (false, true) => format!("{column} · {}", t.desk_open_in_fl),
            };
            let timed = left.is_some() && tile.is_timed() && !shown.ticked;
            let minutes = shown.up.card.size.unwrap_or(super::tile::USUAL_MINUTES);
            Page::Card(Box::new(CardFace {
                id: Id {
                    song: shown.up.song.id.clone(),
                    card: shown.up.card.id.clone(),
                },
                cover: cover(&shown.up.song.id, &shown.up.song.name),
                song: line(&shown.up.song.name),
                about,
                place: t
                    .desk_place
                    .replace("{place}", &shown.place.to_string())
                    .replace("{count}", &shown.count.to_string()),
                title: line(&shown.up.card.title),
                ticked: shown.ticked,
                timed,
                time: match left {
                    Some(left) if timed => left.to_owned(),
                    _ => format!("{minutes} {}", t.timer_unit),
                },
            }))
        }
        Body::Songs(songs) if songs.is_empty() => Page::Words(t.desk_no_song.to_owned()),
        Body::Songs(songs) => Page::Songs(songs.iter().map(|song| found(song, t)).collect()),
        Body::Happened(all) if all.is_empty() => Page::Words(t.desk_nothing_yet.to_owned()),
        Body::Happened(all) => {
            Page::Happened(all.iter().map(|one| happened(one, now, t)).collect())
        }
        Body::Notes([]) => Page::Words(t.desk_no_notes.to_owned()),
        Body::Notes(notes) => Page::Notes(
            notes
                .iter()
                .map(|note| Row {
                    cover: cover(&note.id, &note.name),
                    song: line(&note.name),
                    about: line(note.text.trim().lines().next().unwrap_or_default()),
                    end: String::new(),
                    ticked: false,
                })
                .collect(),
        ),
        Body::Note(note) => Page::Note {
            song: line(&note.name),
            text: note.text.trim().replace("\r\n", "\n"),
        },
    };
    let song = tile.goes_to();
    let song = song.map(|song| cover(&song.id, &song.name));
    let foot = if tile.is_picking() {
        Foot::None
    } else if old {
        Foot::Closed {
            cover: song,
            words: if installed {
                t.desk_closed
            } else {
                t.desk_missing
            }
            .to_owned(),
            start: installed,
        }
    } else {
        song.map_or(Foot::None, Foot::Add)
    };
    let field = tile.field().map(|field| {
        let hint = match tile.target() {
            Some(song) => t.desk_add_to.replace("{song}", &line(&song.name)),
            None => t.desk_find.to_owned(),
        };
        (field.clone(), hint)
    });
    Face {
        tab: tile.tab(),
        page,
        foot,
        field,
        old,
    }
}

fn found(song: &Song, t: &Strings) -> Row {
    let open = song.open_cards().count();
    Row {
        cover: cover(&song.id, &song.name),
        song: line(&song.name),
        about: String::new(),
        end: if open == 0 {
            String::new()
        } else {
            t.desk_open_cards.replace("{count}", &open.to_string())
        },
        ticked: false,
    }
}

fn happened(one: &Happened<'_>, now: DateTime<Local>, t: &Strings) -> Row {
    let about = match one.what {
        What::Worked { since } => {
            let (from, to) = (time(since), time(one.at));
            if from == to {
                t.desk_saved.replace("{at}", &to)
            } else {
                t.desk_worked.replace("{from}", &from).replace("{to}", &to)
            }
        }
        What::Ticked(card) => t.desk_ticked.replace("{card}", &line(&card.title)),
        What::Added(card) => t.desk_added.replace("{card}", &line(&card.title)),
    };
    Row {
        cover: cover(one.song, one.name),
        song: line(one.name),
        about,
        end: day(one.at, now, t),
        ticked: matches!(one.what, What::Ticked(_)),
    }
}

/// On one line, whatever it was written on.
fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cover(id: &str, name: &str) -> Cover {
    let mut hash = std::hash::DefaultHasher::new();
    id.hash(&mut hash);
    let words = name.split_whitespace();
    let firsts = words.filter_map(|word| word.chars().find(|sign| sign.is_alphanumeric()));
    Cover {
        initials: firsts.take(2).flat_map(char::to_uppercase).collect(),
        shade: 24 + (hash.finish() % 11) as u8,
    }
}

fn local(milliseconds: i64) -> Option<DateTime<Local>> {
    Local.timestamp_millis_opt(milliseconds).single()
}

fn time(milliseconds: i64) -> String {
    local(milliseconds).map_or_else(String::new, |at| {
        time_text(at.hour() as u16, at.minute() as u16)
    })
}

fn day(milliseconds: i64, now: DateTime<Local>, t: &Strings) -> String {
    let Some(at) = local(milliseconds) else {
        return String::new();
    };
    let ago = (now.date_naive() - at.date_naive()).num_days();
    if ago == 0 {
        return t.desk_today.to_owned();
    }
    let (year, month, day) = (at.year() as u16, at.month() as u16, at.day() as u16);
    day_text(year, month, day, (1..7).contains(&ago))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_center::tile::Hit;
    use anyhow::Result;
    use muelle_desk::{Desk, News};
    use serde_json::json;
    use std::time::Instant;

    fn tile(now: DateTime<Local>) -> Result<Tile> {
        let hour = 3_600_000;
        let now = now.timestamp_millis();
        let desk: Desk = serde_json::from_value(json!({
            "songs": [{ "id": "a", "name": "the  paper\nboats", "columns": [{ "name": "To do", "cards": [
                { "id": "1", "title": "Try\nit", "size": 45 },
                { "id": "2", "title": "Drums", "done": true, "doneAt": now },
            ] }] }],
            "others": [{ "id": "b", "name": "«Ö»" }, { "id": "c", "name": "" }],
            "recent": [
                { "song": "b", "name": "Ö", "start": now - 26 * hour, "end": now - 25 * hour },
                { "song": "b", "name": "Ö", "start": now - 801 * hour, "end": now - 800 * hour },
            ],
        }))?;
        let mut tile = Tile::default();
        tile.open(Some("The paper boats 2.flp".into()), None);
        tile.take(News::Desk(desk), Instant::now());
        Ok(tile)
    }

    #[test]
    fn a_card_should_say_where_it_is_and_how_long_it_takes() -> Result<()> {
        let now = Local::now();
        let mut tile = tile(now)?;
        let t = crate::strings::ENGLISH;
        let Page::Card(card) = face(&tile, None, true, now, t).page else {
            anyhow::bail!("no card");
        };
        assert_eq!(
            (card.song.as_str(), card.title.as_str()),
            ("the paper boats", "Try it")
        );
        assert_eq!(card.cover.initials, "TP");
        assert_eq!(card.about, "To do", "its name is on more than one line");
        assert_eq!(
            (card.place.as_str(), card.time.as_str()),
            ("1 of 1", "45 min")
        );
        tile.press(Hit::Timer, Instant::now(), &mut |_| None);
        let shown = face(&tile, Some("44:59"), true, now, t);
        assert!(matches!(&shown.page, Page::Card(card) if card.timed && card.time == "44:59"));
        assert!(matches!(shown.foot, Foot::Add(_)));
        assert_eq!(
            shown.field.map(|(_, hint)| hint).as_deref(),
            Some("Add to the paper boats")
        );
        Ok(())
    }

    #[test]
    fn what_happened_should_say_when() -> Result<()> {
        // Noon: an hour or a day away from it is never the wrong day.
        let noon = Local::now().date_naive().and_hms_opt(12, 0, 0);
        let noon = noon.and_then(|noon| Local.from_local_datetime(&noon).single());
        let Some(now) = noon else {
            anyhow::bail!("no noon today");
        };
        let mut tile = tile(now)?;
        tile.press(Hit::Tab(Tab::Recent), Instant::now(), &mut |_| None);
        let t = crate::strings::ENGLISH;
        let shown = face(&tile, None, true, now, t);
        let Page::Happened(rows) = shown.page else {
            anyhow::bail!("nothing happened");
        };
        assert_eq!(
            (rows[0].about.as_str(), rows[0].end.as_str()),
            ("Done: Drums", "Today")
        );
        assert!(rows[0].ticked && !rows[1].ticked);
        assert!(
            rows[1].about.starts_with("Worked on it, "),
            "{}",
            rows[1].about
        );
        assert!(
            !rows[1].end.chars().any(char::is_numeric),
            "a weekday: {}",
            rows[1].end
        );
        assert!(
            rows[2].end.chars().any(char::is_numeric),
            "a date: {}",
            rows[2].end
        );
        let hint = shown.field.map(|(_, hint)| hint);
        assert_eq!(hint.as_deref(), Some("Add to the paper boats"));
        assert!(matches!(shown.foot, Foot::Add(cover) if cover.initials == "TP"));

        // Saved once and closed: a time, not from then until then.
        let at = now.timestamp_millis();
        for (since, to) in [(at, false), (at + 10_000, false), (at - 3_600_000, true)] {
            let what = What::Worked { since };
            let one = Happened {
                at: at + 20_000,
                song: "a",
                name: "A",
                what,
            };
            let about = happened(&one, now, t).about;
            assert_eq!(about.contains(" to "), to, "{about}");
            assert!(about.starts_with("Worked on it, ") && !about.contains('{'));
        }
        Ok(())
    }

    #[test]
    fn a_closed_session_desk_should_offer_to_start_only_if_installed() -> Result<()> {
        let now = Local::now();
        let mut tile = tile(now)?;
        tile.take(News::Gone, Instant::now());
        for installed in [true, false] {
            let shown = face(&tile, None, installed, now, crate::strings::ENGLISH);
            assert!(shown.old && matches!(shown.page, Page::Card(_)));
            let Foot::Closed { cover, start, .. } = shown.foot else {
                anyhow::bail!("something to add to");
            };
            assert!(cover.is_some() && start == installed);
            assert!(shown.field.is_none());
        }
        Ok(())
    }

    #[test]
    fn covers_should_be_the_same_each_time_and_never_fail() {
        assert_eq!(cover("x", "Blåbär āther tre").initials, "BĀ");
        assert_eq!(cover("x", "«ö» 7").initials, "Ö7");
        assert_eq!(cover("x", "").initials, "");
        assert_eq!(cover("x", "a"), cover("x", "a"));
        assert!((24..35).contains(&cover("y", "").shade));
    }
}
