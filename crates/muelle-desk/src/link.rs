//! The link with Session Desk while the control center is open: one
//! connection that hears of every change, and one that asks. Each has a
//! thread of its own, so nothing here ever makes the caller wait.
use crate::{
    Desk, Error, Note,
    pipe::{Line, Stop},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

/// It answers within a millisecond: past this it is stuck.
const PATIENCE: Duration = Duration::from_secs(3);
/// Between two looks for a Session Desk that is not running.
const AGAIN: Duration = Duration::from_millis(700);
/// Its answers may grow, but this is what they are understood by.
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Notes,
    Tick {
        song: String,
        card: String,
        done: bool,
    },
    /// `key` becomes the card's identifier (see [`new_key`]): asked twice
    /// with the same one, it is added once.
    Add {
        song: String,
        title: String,
        key: String,
    },
    /// Brings its window up, on a song.
    Show {
        song: Option<String>,
    },
}

#[derive(Debug)]
pub enum News {
    Desk(Desk),
    /// It is not running, or does not answer. It is looked for again.
    Gone,
    Notes(Vec<Note>),
    /// How the request that got this number from [`Link::ask`] ended.
    Answer {
        id: u64,
        result: Result<(), Error>,
    },
}

/// Dropped, it hears of nothing more; what was asked before is still sent.
pub struct Link {
    asks: Sender<(u64, Ask)>,
    news: Receiver<News>,
    last: AtomicU64,
    stop: Arc<Stop>,
}

impl Link {
    /// `tell` is called from another thread whenever there is something in
    /// [`Link::news`].
    pub fn open(pipe: &str, tell: impl Fn() + Send + Sync + 'static) -> Result<Self, Error> {
        let (stop, never) = (Stop::new()?, Stop::new()?);
        let (asks, asked) = mpsc::channel();
        let (send, news) = mpsc::channel();
        let teller = Teller {
            send,
            tell: Arc::new(tell),
        };
        let start = |name: &str, work: Box<dyn FnOnce() + Send>| {
            thread::Builder::new()
                .name(name.into())
                .spawn(work)
                .map_err(|_| Error::Stopped)
        };
        let (pipe, own, own_teller) = (pipe.to_owned(), stop.clone(), teller.clone());
        let same = pipe.clone();
        start(
            "session-desk-watch",
            Box::new(move || watch(&pipe, &own, &own_teller)),
        )?;
        start(
            "session-desk-ask",
            Box::new(move || answer(&same, &never, &asked, &teller)),
        )?;
        Ok(Self {
            asks,
            news,
            last: AtomicU64::new(0),
            stop,
        })
    }

    /// Asks for something; how it ended comes later with the number returned.
    pub fn ask(&self, ask: Ask) -> u64 {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        // Its thread only ends with the link.
        let _ = self.asks.send((id, ask));
        id
    }

    /// What has come since the last call.
    pub fn news(&self) -> Vec<News> {
        self.news.try_iter().collect()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.now();
    }
}

/// An identifier for a card to add, unlike any other.
#[must_use]
pub fn new_key() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("muelle{now:x}{count:x}")
}

#[derive(Clone)]
struct Teller {
    send: Sender<News>,
    tell: Arc<dyn Fn() + Send + Sync>,
}

impl Teller {
    /// Whether anyone still listens.
    fn tell(&self, news: News) -> bool {
        let heard = self.send.send(news).is_ok();
        if heard {
            (self.tell)();
        }
        heard
    }
}

fn watch(pipe: &str, stop: &Arc<Stop>, teller: &Teller) {
    // Said once each time it is lost, not at every look for it.
    let mut lost = false;
    loop {
        let mut listen = || -> Result<(), Error> {
            let mut line = Line::open(pipe, stop.clone())?;
            line.say(&request(1, "watch", json!({})), PATIENCE)?;
            let mut within = Some(PATIENCE);
            loop {
                let desk = understand(&line.hear(within)?, 1)?;
                let desk = Desk::deserialize(desk).map_err(|_| Error::Garbled)?;
                (lost, within) = (false, None);
                if !teller.tell(News::Desk(desk)) {
                    return Err(Error::Stopped);
                }
            }
        };
        if matches!(listen(), Err(Error::Stopped)) || !lost && !teller.tell(News::Gone) {
            return;
        }
        lost = true;
        if stop.within(AGAIN) {
            return;
        }
    }
}

fn answer(pipe: &str, never: &Arc<Stop>, asked: &Receiver<(u64, Ask)>, teller: &Teller) {
    let mut line = None;
    for (id, ask) in asked {
        let had_line = line.is_some();
        let mut result = one(pipe, never, &mut line, id, &ask);
        // The connection may be one that Session Desk left behind when it
        // was started again. Everything here can be asked twice.
        if had_line && matches!(result, Err(Error::Windows(_))) {
            result = one(pipe, never, &mut line, id, &ask);
        }
        let news = match (result, ask) {
            (Ok(said), Ask::Notes) => match Vec::<Note>::deserialize(&said["songs"]) {
                Ok(notes) => News::Notes(notes),
                Err(_) => News::Answer {
                    id,
                    result: Err(Error::Garbled),
                },
            },
            (result, _) => News::Answer {
                id,
                result: result.map(|_| ()),
            },
        };
        teller.tell(news);
    }
}

/// Asks one thing. The line is kept for the next, unless it failed.
fn one(
    pipe: &str,
    never: &Arc<Stop>,
    kept: &mut Option<Line>,
    id: u64,
    ask: &Ask,
) -> Result<Value, Error> {
    let mut line = match kept.take() {
        Some(line) => line,
        None => Line::open(pipe, never.clone())?,
    };
    if matches!(ask, Ask::Show { .. })
        && let Some(server) = line.server()
    {
        // Windows lets a program in the background bring its window up only
        // if the one in front agrees.
        // SAFETY: Only gives a permission away.
        let _ = unsafe { AllowSetForegroundWindow(server) };
    }
    line.say(&ask.line(id), PATIENCE)?;
    let said = understand(&line.hear(Some(PATIENCE))?, id);
    if matches!(said, Ok(_) | Err(Error::Refused(_))) {
        *kept = Some(line);
    }
    said
}

impl Ask {
    fn line(&self, id: u64) -> String {
        match self {
            Self::Notes => request(id, "notes", json!({})),
            Self::Tick { song, card, done } => {
                let more = json!({ "song": song, "card": card, "done": done });
                request(id, "tick", more)
            }
            Self::Add { song, title, key } => {
                let more = json!({ "song": song, "title": title, "key": key });
                request(id, "add", more)
            }
            Self::Show { song: Some(song) } => request(id, "open", json!({ "song": song })),
            Self::Show { song: None } => request(id, "open", json!({})),
        }
    }
}

fn request(id: u64, what: &str, mut more: Value) -> String {
    more["v"] = json!(VERSION);
    more["id"] = json!(id);
    more["do"] = json!(what);
    more.to_string()
}

fn understand(line: &str, id: u64) -> Result<Value, Error> {
    let said: Value = serde_json::from_str(line).map_err(|_| Error::Garbled)?;
    if said["ok"] == json!(true) && said["id"] == json!(id) {
        return Ok(said);
    }
    match said["error"].as_str() {
        Some(why) => Err(Error::Refused(why.to_owned())),
        None => Err(Error::Garbled),
    }
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
