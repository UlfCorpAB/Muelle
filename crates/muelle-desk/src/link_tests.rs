use super::*;
use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
    os::windows::io::FromRawHandle,
    sync::Mutex,
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::ERROR_PIPE_CONNECTED,
        Storage::FileSystem::PIPE_ACCESS_DUPLEX,
        System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
            WaitNamedPipeW,
        },
    },
    core::HSTRING,
};

type Fallible = Result<(), Box<dyn std::error::Error>>;

const DESK: &str = r#""songs":[{"id":"a","name":"One","columns":[{"name":"To do","kind":"","cards":[{"id":"c","title":"Do it"}]}]}],"others":[]"#;

fn name(test: &str) -> String {
    format!(r"\\.\pipe\muelle-desk-{}-{test}", std::process::id())
}

/// Waits for the next to connect, as Session Desk does.
fn accept(name: &str) -> windows::core::Result<File> {
    // SAFETY: The new pipe is owned by the file, which closes it.
    unsafe {
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT;
        let (name, size) = (HSTRING::from(name), 64 << 10);
        let pipe = CreateNamedPipeW(&name, PIPE_ACCESS_DUPLEX, mode, 32, size, size, 0, None);
        if pipe.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        let file = File::from_raw_handle(pipe.0);
        match ConnectNamedPipe(pipe, None) {
            Err(error) if error.code() != ERROR_PIPE_CONNECTED.to_hresult() => Err(error),
            _ => Ok(file),
        }
    }
}

/// Until a stand-in on another thread can be reached: on a busy PC that takes
/// longer than any fixed pause.
fn wait_for(name: &str) {
    let (name, until) = (HSTRING::from(name), Instant::now() + Duration::from_secs(5));
    // SAFETY: A read-only question about the name.
    while !unsafe { WaitNamedPipeW(&name, 1) }.as_bool() {
        assert!(Instant::now() < until, "no stand-in");
        thread::sleep(Duration::from_millis(1));
    }
}

fn heard(from: &File) -> std::io::Result<Value> {
    let mut line = String::new();
    BufReader::new(from).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

/// The next piece of news, within a few seconds.
struct Listener(Link, Vec<News>);

impl Listener {
    fn open(name: &str) -> Result<Self, Error> {
        Ok(Self(Link::open(name, || {})?, Vec::new()))
    }

    fn next(&mut self) -> Result<News, &'static str> {
        let until = Instant::now() + Duration::from_secs(8);
        while self.1.is_empty() {
            if Instant::now() > until {
                return Err("no news");
            }
            thread::sleep(Duration::from_millis(5));
            self.1 = self.0.news();
        }
        Ok(self.1.remove(0))
    }

    fn desk(&mut self) -> Result<Desk, String> {
        match self.next()? {
            News::Desk(desk) => Ok(desk),
            other => Err(format!("{other:?}")),
        }
    }

    fn gone(&mut self) -> Result<(), String> {
        match self.next()? {
            News::Gone => Ok(()),
            other => Err(format!("{other:?}")),
        }
    }
}

#[test]
fn changes_should_be_heard_until_it_quits_and_again_once_it_is_back() -> Fallible {
    let name = name("watch");
    let mut link = Listener::open(&name)?;
    link.gone()?;
    let mut server = accept(&name)?;
    let asked = heard(&server)?;
    assert_eq!(asked, json!({ "v": 1, "id": 1, "do": "watch" }));
    writeln!(server, r#"{{"id":1,"ok":true,{DESK}}}"#)?;
    assert_eq!(link.desk()?.up_next(None)[0].card.title, "Do it");
    // Later, in two pieces, and more than the pipe holds at once.
    let title = "å".repeat(200_000);
    write!(server, r#"{{"id":1,"ok":true,"songs":[{{"id":"a","name":""#)?;
    thread::sleep(Duration::from_millis(30));
    writeln!(server, r#"{title}"}}]}}"#)?;
    assert_eq!(link.desk()?.songs[0].name, title);
    drop(server);
    link.gone()?;
    let mut server = accept(&name)?;
    heard(&server)?;
    writeln!(server, r#"{{"id":1,"ok":true,{DESK}}}"#)?;
    assert_eq!(link.desk()?.songs.len(), 1);
    Ok(())
}

#[test]
fn nonsense_should_count_as_not_there() -> Fallible {
    for said in [
        "hello",
        "",
        "[1,2]",
        r#"{"id":1,"ok":true,"songs":7}"#,
        r#"{"id":2,"ok":true}"#,
        r#"{"id":1,"ok":false,"error":"no"}"#,
    ] {
        let name = name("nonsense");
        let thread = {
            let name = name.clone();
            thread::spawn(move || -> std::io::Result<File> {
                let mut server = accept(&name)?;
                heard(&server)?;
                writeln!(server, "{said}")?;
                Ok(server)
            })
        };
        // The link may look before the pipe is there: then it says so first.
        let mut link = Listener::open(&name)?;
        link.gone()?;
        drop(thread.join().map_err(|_| "the server")??);
        thread::sleep(Duration::from_millis(50));
        assert!(
            !matches!(link.0.news().last(), Some(News::Desk(_))),
            "{said}"
        );
    }
    Ok(())
}

/// A Session Desk that answers every request with `reply`, after noting it.
fn serve(name: &str, reply: impl Fn(&Value) -> Option<String> + Send + 'static) -> Asked {
    let asked = Asked::default();
    let (pipe, noted) = (name.to_owned(), asked.clone());
    thread::spawn(move || {
        let reply = Arc::new(Mutex::new(reply));
        while let Ok(server) = accept(&pipe) {
            let (reply, noted) = (reply.clone(), noted.clone());
            thread::spawn(move || {
                while let Ok(ask) = heard(&server) {
                    let said = reply.lock().ok().and_then(|reply| reply(&ask));
                    if let Ok(mut noted) = noted.0.lock() {
                        noted.push(ask);
                    }
                    match said {
                        Some(said) => drop(writeln!(&server, "{said}")),
                        // Hangs, or was asked to hang up.
                        None => thread::sleep(Duration::from_secs(30)),
                    }
                }
            });
        }
    });
    wait_for(name);
    asked
}

#[derive(Clone, Default)]
struct Asked(Arc<Mutex<Vec<Value>>>);

impl Asked {
    fn except_watch(&self) -> Vec<Value> {
        let asked = self.0.lock().map(|asked| asked.clone()).unwrap_or_default();
        let real = |ask: &Value| ask["do"] != "watch";
        asked.into_iter().filter(real).collect()
    }
}

fn fine(ask: &Value) -> Option<String> {
    let id = &ask["id"];
    Some(match ask["do"].as_str()? {
        "watch" => format!(r#"{{"id":{id},"ok":true,{DESK}}}"#),
        "notes" => {
            format!(r#"{{"songs":[{{"id":"a","name":"One","text":"a\nb"}}],"id":{id},"ok":true}}"#)
        }
        "tick" => format!(r#"{{"id":{id},"ok":false,"error":"There is no such card"}}"#),
        _ => format!(r#"{{"id":{id},"ok":true,"card":"x"}}"#),
    })
}

#[test]
fn requests_should_be_written_as_agreed_and_answered_in_turn() -> Fallible {
    let name = name("ask");
    let asked = serve(&name, fine);
    let mut link = Listener::open(&name)?;
    link.desk()?;
    let words = |text: &str| text.to_owned();
    let (song, card) = (words("a"), words("c"));
    link.0.ask(Ask::Notes);
    let done = true;
    let tick = link.0.ask(Ask::Tick { song, card, done });
    let (song, title, key) = (words("a"), words("Å \"new\" one"), words("muelle12"));
    let add = link.0.ask(Ask::Add { song, title, key });
    link.0.ask(Ask::Show {
        song: Some(words("a")),
    });
    link.0.ask(Ask::Show { song: None });
    let News::Notes(notes) = link.next()? else {
        return Err("no notes".into());
    };
    assert_eq!((notes.len(), notes[0].text.as_str()), (1, "a\nb"));
    match link.next()? {
        News::Answer { id, result } if id == tick => {
            assert!(matches!(result, Err(Error::Refused(why)) if why == "There is no such card"));
        }
        other => return Err(format!("{other:?}").into()),
    }
    for number in [add, add + 1, add + 2] {
        match link.next()? {
            News::Answer { id, result: Ok(()) } => assert_eq!(id, number),
            other => return Err(format!("{other:?}").into()),
        }
    }
    let expected = [
        json!({ "v": 1, "id": 1, "do": "notes" }),
        json!({ "v": 1, "id": 2, "do": "tick", "song": "a", "card": "c", "done": true }),
        json!({ "v": 1, "id": 3, "do": "add", "song": "a", "title": "Å \"new\" one", "key": "muelle12" }),
        json!({ "v": 1, "id": 4, "do": "open", "song": "a" }),
        json!({ "v": 1, "id": 5, "do": "open" }),
    ];
    assert_eq!(asked.except_watch(), expected);
    Ok(())
}

#[test]
fn a_stuck_session_desk_should_not_be_waited_for() -> Fallible {
    let name = name("stuck");
    serve(&name, |ask| fine(ask).filter(|_| ask["do"] == "watch"));
    let mut link = Listener::open(&name)?;
    link.desk()?;
    let started = Instant::now();
    link.0.ask(Ask::Notes);
    assert!(started.elapsed() < Duration::from_millis(50), "asking");
    let answer = link.next()?;
    assert!(matches!(
        answer,
        News::Answer {
            id: 1,
            result: Err(Error::Slow)
        }
    ));
    assert!(started.elapsed() < PATIENCE + Duration::from_millis(500));
    Ok(())
}

#[test]
fn a_connection_left_from_before_a_restart_should_be_made_again() -> Fallible {
    let name = name("restart");
    // The first one answers a request and then goes away with its pipe.
    let first = {
        let name = name.clone();
        thread::spawn(move || -> std::io::Result<()> {
            let servers = [accept(&name)?, accept(&name)?];
            for server in &servers {
                let ask = heard(server)?;
                writeln!(&mut &*server, "{}", fine(&ask).unwrap_or_default())?;
            }
            thread::sleep(Duration::from_millis(100));
            Ok(())
        })
    };
    wait_for(&name);
    let mut link = Listener::open(&name)?;
    thread::sleep(Duration::from_millis(50));
    link.0.ask(Ask::Notes);
    let two = [link.next()?, link.next()?];
    assert!(
        two.iter().any(|news| matches!(news, News::Notes(_))),
        "{two:?}"
    );
    first.join().map_err(|_| "the first")??;
    serve(&name, fine);
    link.0.ask(Ask::Notes);
    loop {
        match link.next()? {
            News::Notes(_) => return Ok(()),
            News::Answer { result, .. } => return Err(format!("{result:?}").into()),
            _ => {}
        }
    }
}

#[test]
fn closing_should_end_the_watching_and_still_send_what_was_asked() -> Fallible {
    let name = name("close");
    let asked = serve(&name, fine);
    let alive = Arc::new(());
    let (weak, held) = (Arc::downgrade(&alive), alive);
    let link = Link::open(&name, move || drop(held.clone()))?;
    thread::sleep(Duration::from_millis(50));
    let (song, card) = ("a".to_owned(), "c".to_owned());
    link.ask(Ask::Tick {
        song,
        card,
        done: true,
    });
    drop(link);
    let until = Instant::now() + Duration::from_secs(2);
    while weak.strong_count() > 0 && Instant::now() < until {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(weak.strong_count(), 0, "both threads have ended");
    assert_eq!(asked.except_watch().len(), 1);
    Ok(())
}

#[test]
fn keys_should_be_what_session_desk_takes_and_never_the_same() {
    let keys: std::collections::HashSet<String> = (0..500).map(|_| new_key()).collect();
    assert_eq!(keys.len(), 500);
    for key in &keys {
        assert!((8..=40).contains(&key.len()), "{key}");
        assert!(
            key.chars().all(|sign| sign.is_ascii_alphanumeric()),
            "{key}"
        );
    }
}

/// Reads the made-up songs of Session Desk's test copy, which must be
/// running, and says only how many there are.
#[test]
#[ignore = "needs the test copy of Session Desk running"]
fn native_test_copy_answers() -> Fallible {
    let mut link = Listener::open(r"\\.\pipe\session-desk-test")?;
    let started = Instant::now();
    let desk = link.desk()?;
    println!("songs in {:?}: {}", started.elapsed(), desk.all().count());
    println!("open cards: {}", desk.up_next(None).len());
    println!(
        "happened: {}, sessions: {}",
        desk.happened().len(),
        desk.recent.len()
    );
    link.0.ask(Ask::Notes);
    let started = Instant::now();
    match link.next()? {
        News::Notes(notes) => println!("notes in {:?}: {}", started.elapsed(), notes.len()),
        other => return Err(format!("{other:?}").into()),
    }
    Ok(())
}
