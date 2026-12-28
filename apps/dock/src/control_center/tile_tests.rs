use super::*;
use anyhow::{Context, Result};
use serde_json::json;

/// Three songs: two cards on the first, one on the second, none on the last.
fn desk() -> Result<Desk> {
    Ok(serde_json::from_value(json!({
        "songs": [
            { "id": "a", "name": "Paper Boats", "columns": [
                { "name": "To do", "cards": [
                    { "id": "a1", "title": "Bass", "size": 45 },
                    { "id": "a2", "title": "Drums" },
                    { "id": "a3", "title": "Old", "done": true, "doneAt": 5 },
                ] },
                { "name": "Done", "kind": "done", "cards": [] },
            ] },
            { "id": "b", "name": "Night Ferry", "files": ["ferry.flp"], "columns": [
                { "name": "To do", "cards": [{ "id": "b1", "title": "Mix" }] },
            ] },
        ],
        "others": [{ "id": "c", "name": "Static Garden" }],
        "recent": [{ "song": "c", "name": "Static Garden", "start": 1, "end": 9 }],
    }))?)
}

/// The tile, and a Session Desk that takes note of what it is asked.
struct Try {
    tile: Tile,
    asked: Vec<Ask>,
    now: Instant,
}

impl Try {
    fn new() -> Result<Self> {
        Self::with(None)
    }

    fn with(project: Option<&str>) -> Result<Self> {
        let mut tile = Tile::default();
        tile.open(project.map(str::to_owned), None);
        let now = Instant::now();
        assert_eq!(tile.body(), Body::Empty);
        tile.take(News::Desk(desk()?), now);
        let asked = Vec::new();
        Ok(Self { tile, asked, now })
    }

    fn press(&mut self, hit: Hit) -> Option<Do> {
        let asked = &mut self.asked;
        self.tile.press(hit, self.now, &mut |ask| {
            asked.push(ask);
            Some(asked.len() as u64)
        })
    }

    fn enter(&mut self) {
        let asked = &mut self.asked;
        self.tile.enter(&mut |ask| {
            asked.push(ask);
            Some(asked.len() as u64)
        });
    }

    fn write(&mut self, text: &str) -> Result<()> {
        self.tile.field_mut().context("a field")?.insert(text);
        Ok(())
    }

    /// The answer to the last request.
    fn answer(&mut self, result: Result<(), Error>) {
        let id = self.asked.len() as u64;
        self.tile.take(News::Answer { id, result }, self.now);
    }

    fn wait(&mut self, ms: u64) -> bool {
        self.now += Duration::from_millis(ms);
        self.tile.on_time(self.now)
    }

    /// "Bass 1/3", with a tick once it is ticked.
    fn shown(&self) -> String {
        match self.tile.body() {
            Body::Card(shown) => {
                let tick = if shown.ticked { " ✓" } else { "" };
                let (title, place) = (&shown.up.card.title, shown.place);
                format!("{title} {place}/{}{tick}", shown.count)
            }
            other => format!("{other:?}"),
        }
    }
}

fn id(song: &str, card: &str) -> Id {
    Id {
        song: song.into(),
        card: card.into(),
    }
}

fn no() -> Result<(), Error> {
    Err(Error::Refused("There is no such card".into()))
}

#[test]
fn done_should_tick_wait_a_moment_and_go_on() -> Result<()> {
    let mut desk = Try::new()?;
    assert_eq!(desk.shown(), "Bass 1/3");
    assert_eq!(desk.press(Hit::Done), None);
    assert_eq!(desk.shown(), "Bass 1/3 ✓");
    let (song, card) = ("a".to_owned(), "a1".to_owned());
    let done = true;
    assert_eq!(desk.asked, [Ask::Tick { song, card, done }]);
    desk.answer(Ok(()));
    assert!(!desk.wait(500));
    assert_eq!(desk.shown(), "Bass 1/3 ✓");
    assert!(desk.wait(400));
    assert_eq!(desk.shown(), "Drums 1/2");
    assert_eq!(desk.tile.later(), None);
    Ok(())
}

#[test]
fn a_second_click_should_take_it_back() -> Result<()> {
    let mut desk = Try::new()?;
    desk.press(Hit::Done);
    desk.press(Hit::Done);
    assert_eq!(desk.shown(), "Bass 1/3");
    assert!(matches!(desk.asked[1], Ask::Tick { done: false, .. }));
    assert!(!desk.wait(2000));
    assert_eq!(desk.shown(), "Bass 1/3");
    Ok(())
}

#[test]
fn a_refusal_should_put_things_back() -> Result<()> {
    let mut desk = Try::new()?;
    desk.press(Hit::Done);
    desk.wait(1000);
    assert_eq!(desk.shown(), "Drums 1/2");
    desk.answer(no());
    assert_eq!(
        (desk.shown().as_str(), desk.tile.counts().refused),
        ("Bass 1/3", 1)
    );
    assert_eq!(desk.tile.alive(), Alive::Here);
    desk.write("New one")?;
    desk.enter();
    assert_eq!(desk.shown(), "New one 3/4");
    desk.answer(no());
    assert_eq!(desk.shown(), "Bass 1/3");
    let field = desk.tile.field().context("a field")?;
    assert_eq!((field.text(), desk.tile.counts().refused), ("New one", 2));
    Ok(())
}

#[test]
fn news_from_just_before_a_click_should_not_undo_it() -> Result<()> {
    let mut desk = Try::new()?;
    desk.press(Hit::Done);
    desk.tile.take(News::Desk(super::tests::desk()?), desk.now);
    assert_eq!(desk.shown(), "Bass 1/3 ✓");
    desk.wait(1000);
    assert_eq!(desk.shown(), "Drums 1/2");
    desk.write("New")?;
    desk.press(Hit::Add);
    desk.tile.take(News::Desk(super::tests::desk()?), desk.now);
    assert_eq!(desk.shown(), "New 2/3", "still unanswered, and still there");
    Ok(())
}

#[test]
fn not_now_should_go_through_all_and_start_over() -> Result<()> {
    let mut desk = Try::new()?;
    let mut seen = Vec::new();
    for _ in 0..5 {
        seen.push(desk.shown());
        assert_eq!(desk.press(Hit::NotNow), None);
    }
    let round = ["Bass 1/3", "Drums 2/3", "Mix 3/3", "Bass 1/3", "Drums 2/3"];
    assert_eq!(seen, round);
    assert!(desk.asked.is_empty());
    Ok(())
}

#[test]
fn the_card_shown_should_stay_until_it_is_done_somewhere_else() -> Result<()> {
    let mut desk = Try::new()?;
    desk.press(Hit::NotNow);
    assert_eq!(desk.shown(), "Drums 2/3");
    let mut news = super::tests::desk()?;
    news.songs.reverse();
    desk.tile.take(News::Desk(news.clone()), desk.now);
    assert_eq!(desk.shown(), "Drums 3/3", "another song was touched");
    news.songs[1].columns[0].cards[1].done = true;
    desk.tile.take(News::Desk(news), desk.now);
    assert_eq!(desk.shown(), "Mix 1/2");
    desk.tile.take(News::Desk(Desk::default()), desk.now);
    assert_eq!(desk.tile.body(), Body::NothingLeft);
    assert!(desk.tile.target().is_none() && desk.tile.field().is_none());
    // Gone in the middle of being ticked.
    let mut desk = Try::new()?;
    desk.press(Hit::Done);
    desk.tile.take(News::Desk(Desk::default()), desk.now);
    assert_eq!(desk.tile.body(), Body::NothingLeft);
    Ok(())
}

#[test]
fn the_song_open_in_fl_studio_should_come_first() -> Result<()> {
    let desk = Try::with(Some("Ferry.flp"))?;
    assert_eq!(desk.shown(), "Mix 1/3");
    let Body::Card(shown) = desk.tile.body() else {
        anyhow::bail!("no card");
    };
    assert!(shown.open);
    let desk = Try::with(Some("something else.flp"))?;
    assert_eq!(desk.shown(), "Bass 1/3");
    Ok(())
}

#[test]
fn a_new_card_should_go_to_the_song_shown_or_chosen() -> Result<()> {
    let mut desk = Try::new()?;
    desk.write("  Louder\nclap  ")?;
    desk.enter();
    let Some(Ask::Add { song, title, key }) = desk.asked.last().cloned() else {
        anyhow::bail!("nothing was asked");
    };
    assert_eq!((song.as_str(), title.as_str()), ("a", "Louder clap"));
    assert!(key.len() >= 8);
    assert_eq!(desk.shown(), "Louder clap 3/4");
    assert!(desk.tile.field().is_some_and(Field::is_empty));
    desk.enter();
    desk.press(Hit::Add);
    assert_eq!(desk.asked.len(), 1, "nothing written, nothing added");
    assert_eq!(desk.tile.counts().refused, 2, "and the panel says so");
    desk.answer(Ok(()));

    desk.press(Hit::Pick);
    desk.write("STAT")?;
    let Body::Songs(found) = desk.tile.body() else {
        anyhow::bail!("no songs");
    };
    assert_eq!(found.len(), 1);
    desk.enter();
    assert_eq!(desk.tile.target().map(|song| song.id.as_str()), Some("c"));
    desk.write("First")?;
    desk.press(Hit::Add);
    assert_eq!(desk.shown(), "First 1/5", "a song without cards until now");
    assert_eq!(desk.tile.target().map(|song| song.id.as_str()), Some("c"));
    Ok(())
}

#[test]
fn a_card_should_be_added_from_every_tab() -> Result<()> {
    let mut desk = Try::new()?;
    let to = |desk: &Try| desk.tile.target().map(|song| song.id.clone());
    for (at, tab) in TABS.into_iter().enumerate() {
        desk.press(Hit::Tab(tab));
        assert_eq!(to(&desk).as_deref(), Some("a"), "{tab:?}");
        desk.write("Thought of it here")?;
        desk.press(Hit::Add);
        assert_eq!(desk.tile.counts().added as usize, at + 1);
        assert_eq!(desk.tile.tab(), tab, "it stays where it was");
    }
    // Choosing another song in the middle of a note, and back to the note.
    let note = Note {
        id: "c".into(),
        name: "Static Garden".into(),
        text: "about it".into(),
    };
    desk.tile.take(News::Notes(vec![note.clone()]), desk.now);
    desk.press(Hit::Note(0));
    desk.press(Hit::Pick);
    assert!(desk.tile.leave());
    assert_eq!(desk.tile.body(), Body::Note(&note));
    desk.press(Hit::Pick);
    desk.press(Hit::Song(1));
    assert_eq!(desk.tile.body(), Body::Note(&note));
    assert_eq!(to(&desk).as_deref(), Some("b"));
    desk.tile.take(News::Gone, desk.now);
    assert_eq!(to(&desk), None);
    let shown = desk.tile.goes_to().map(|song| song.id.as_str());
    assert_eq!(shown, Some("b"), "still on its shelf");
    Ok(())
}

#[test]
fn the_search_should_be_easy_to_leave() -> Result<()> {
    let mut desk = Try::new()?;
    desk.write("half a thought")?;
    desk.press(Hit::Pick);
    desk.write("nothing like it")?;
    assert_eq!(desk.tile.body(), Body::Songs(Vec::new()));
    desk.enter();
    assert!(desk.tile.leave());
    assert_eq!(desk.shown(), "Bass 1/3");
    let text = desk.tile.field().map(Field::text);
    assert_eq!(text, Some("half a thought"));
    assert!(!desk.tile.leave(), "nothing left to leave but the panel");
    desk.press(Hit::Pick);
    assert!(desk.tile.field().is_some_and(Field::is_empty));
    desk.press(Hit::Song(1));
    assert_eq!(desk.tile.target().map(|song| song.id.as_str()), Some("b"));
    Ok(())
}

#[test]
fn the_timer_should_run_for_the_length_of_the_card() -> Result<()> {
    let mut desk = Try::new()?;
    let (on, minutes) = (id("a", "a1"), 45);
    let started = desk.press(Hit::Timer);
    assert_eq!(started, Some(Do::Time { on, minutes }));
    assert!(desk.tile.is_timed());
    desk.press(Hit::NotNow);
    assert!(!desk.tile.is_timed());
    let (on, minutes) = (id("a", "a2"), 25);
    assert_eq!(desk.press(Hit::Timer), Some(Do::Time { on, minutes }));
    assert_eq!(desk.press(Hit::Timer), Some(Do::StopTime));
    desk.press(Hit::Timer);
    assert_eq!(desk.press(Hit::Done), Some(Do::StopTime), "it is done");
    assert_eq!(desk.press(Hit::Timer), None, "not on a ticked card");
    Ok(())
}

#[test]
fn a_ticked_card_should_be_put_back_from_recent() -> Result<()> {
    let mut desk = Try::new()?;
    desk.press(Hit::Tab(Tab::Recent));
    let Body::Happened(all) = desk.tile.body() else {
        anyhow::bail!("nothing happened");
    };
    assert_eq!(all.len(), 2);
    assert_eq!(desk.press(Hit::Restore(0)), None, "work is not a card");
    assert!(desk.asked.is_empty());
    desk.press(Hit::Restore(1));
    let (song, card) = ("a".to_owned(), "a3".to_owned());
    let done = false;
    assert_eq!(desk.asked, [Ask::Tick { song, card, done }]);
    desk.press(Hit::Restore(7));
    desk.press(Hit::Tab(Tab::Next));
    assert_eq!(desk.shown(), "Bass 1/4");
    Ok(())
}

#[test]
fn notes_should_be_fetched_and_read() -> Result<()> {
    let mut desk = Try::new()?;
    desk.press(Hit::Tab(Tab::Notes));
    assert_eq!(desk.asked, [Ask::Notes]);
    assert_eq!(desk.tile.body(), Body::Empty);
    let note = |id: &str| Note {
        id: id.into(),
        name: "Song".into(),
        text: format!("about {id}"),
    };
    desk.tile
        .take(News::Notes(vec![note("a"), note("c")]), desk.now);
    desk.press(Hit::Note(1));
    assert_eq!(desk.tile.body(), Body::Note(&note("c")));
    assert_eq!(desk.press(Hit::NoteSong), Some(Do::Close));
    let song = Some("c".to_owned());
    assert_eq!(desk.asked.last(), Some(&Ask::Show { song }));
    assert!(desk.tile.leave());
    desk.press(Hit::Note(0));
    // Its text was deleted meanwhile.
    desk.tile.take(News::Notes(vec![note("c")]), desk.now);
    assert_eq!(desk.tile.body(), Body::Notes(&[note("c")]));
    Ok(())
}

#[test]
fn without_session_desk_the_last_cards_should_stay_and_nothing_change() -> Result<()> {
    let mut desk = Try::new()?;
    desk.tile.take(News::Gone, desk.now);
    assert_eq!(
        (desk.shown().as_str(), desk.tile.alive()),
        ("Bass 1/3", Alive::Gone)
    );
    for hit in [Hit::Done, Hit::Timer, Hit::NotNow, Hit::Add, Hit::Card] {
        assert_eq!(desk.press(hit), None);
    }
    desk.enter();
    assert!(desk.tile.field_mut().is_none());
    assert_eq!(desk.shown(), "Bass 1/3");
    assert!(desk.asked.is_empty());
    assert_eq!(desk.press(Hit::Start), Some(Do::Start));
    desk.tile.take(News::Desk(super::tests::desk()?), desk.now);
    assert_eq!(desk.tile.alive(), Alive::Here);

    // It went away without a word: only the request notices.
    desk.press(Hit::Done);
    desk.answer(Err(Error::Slow));
    assert_eq!(
        (desk.shown().as_str(), desk.tile.alive()),
        ("Bass 1/3", Alive::Gone)
    );
    Ok(())
}

#[test]
fn opening_again_should_start_over_with_what_was_known() -> Result<()> {
    let mut desk = Try::new()?;
    desk.press(Hit::NotNow);
    desk.write("half")?;
    desk.press(Hit::Tab(Tab::Recent));
    desk.tile.open(None, Some(id("a", "a1")));
    assert_eq!(
        (desk.tile.tab(), desk.tile.alive()),
        (Tab::Next, Alive::Unknown)
    );
    assert_eq!(desk.shown(), "Bass 1/3");
    assert!(desk.tile.is_timed());
    assert_eq!(desk.tile.field().map(Field::text), Some("half"));
    assert_eq!(desk.tile.beside(false), Tab::Recent);
    assert_eq!(desk.tile.beside(true), Tab::Notes);
    Ok(())
}
