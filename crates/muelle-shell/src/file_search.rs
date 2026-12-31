//! Files and folders by their names, and files by the words in them, from the
//! index that Windows keeps for its own search. A drive that Windows does not
//! index is not searched.
//!
//! What is asked and found is private: it is never logged or kept, and this
//! file says nothing of it in its errors.
mod index;
mod openers;
mod ranking;

use index::{Index, Row};
use openers::Openers;
use ranking::{around, is_document_words, is_workings, path_of, read_start, words_of};
use std::{
    collections::HashSet,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
};
use windows::{
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    core::Result,
};

/// So many are given at most.
const FILES: usize = 99;
const FOLDERS: usize = 49;
/// Files that have the words inside, and how many of those may be opened to
/// find the place, where Windows' own summary does not have it.
const INSIDE: usize = 40;
const OPENED: usize = 8;
/// The words inside are looked for from so many letters on.
const LETTERS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    /// Its own name, with its ending.
    pub name: String,
    /// When it was last changed, in seconds since 1970.
    pub changed: u64,
    /// It was found by a word in it: the words around that one, or nothing if
    /// they are not known.
    pub inside: Option<String>,
    /// The app that opens it, by the dock's id.
    pub opener: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub typed: String,
    pub files: Vec<Found>,
    pub folders: Vec<Found>,
    /// There is nothing more to come.
    pub whole: bool,
}

/// What Windows is asked, about the words that were typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    /// Files of the kinds that people make, by name.
    Documents,
    Folders,
    /// The same kinds of files, by the words in them.
    Inside,
    /// Files of any kind, by name.
    Names,
}

#[derive(Default)]
struct Desk {
    question: Option<String>,
    answer: Option<Answer>,
    over: bool,
}

type Shared = Arc<(Mutex<Desk>, Condvar)>;

/// Its thread ends with it.
pub struct FileSearch {
    desk: Shared,
}

fn lock(desk: &Mutex<Desk>) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(|error| error.into_inner())
}

impl FileSearch {
    /// `tell` is called from another thread when there is an answer.
    pub fn start(tell: fn()) -> std::io::Result<Self> {
        let desk = Shared::default();
        let shared = Arc::clone(&desk);
        let work = move || {
            crate::power::set_thread_efficiency(false);
            // SAFETY: The thread's own apartment; what was made in it is gone
            // before it is left.
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            // Connecting takes longest: that is done before the first letter.
            let mut index = Index::open().inspect_err(complain).ok();
            let mut openers = Openers::default();
            serve(&shared, tell, &mut openers, &mut |question, words, stop| {
                ask(&mut index, question, words, stop)
            });
            drop(index);
            if com.is_ok() {
                // SAFETY: Pairs with the call above.
                unsafe { CoUninitialize() };
            }
        };
        let name = "muelle-file-search".into();
        thread::Builder::new().name(name).spawn(work)?;
        Ok(Self { desk })
    }

    /// Asks for what is typed, instead of whatever was asked before.
    pub fn ask(&self, typed: &str) {
        let mut desk = lock(&self.desk.0);
        desk.question = Some(typed.to_owned());
        desk.answer = None;
        self.desk.1.notify_all();
    }

    /// The newest answer, once.
    pub fn take(&self) -> Option<Answer> {
        lock(&self.desk.0).answer.take()
    }
}

impl Drop for FileSearch {
    fn drop(&mut self) {
        lock(&self.desk.0).over = true;
        self.desk.1.notify_all();
    }
}

fn complain(error: &windows::core::Error) {
    // Only the number: a message could repeat the question.
    let code = error.code().0;
    crate::log::line(&format!("búsqueda de archivos: {code:#010x}"));
}

/// Windows may have started its search service again since: then a second try
/// with a new connection.
fn ask(
    index: &mut Option<Index>,
    question: Question,
    words: &[String],
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Row>> {
    if let Some(open) = index
        && let Ok(rows) = open.ask(question, words, stop)
    {
        return Ok(rows);
    }
    *index = None;
    let open = Index::open()?;
    let rows = open.ask(question, words, stop);
    *index = Some(open);
    rows
}

type Source<'a> = &'a mut dyn FnMut(Question, &[String], &dyn Fn() -> bool) -> Result<Vec<Row>>;

/// Answers one question after the other until it is over.
fn serve(shared: &Shared, tell: fn(), openers: &mut Openers, source: Source<'_>) {
    loop {
        let typed = {
            let mut desk = lock(&shared.0);
            loop {
                if desk.over {
                    return;
                }
                if let Some(typed) = desk.question.take() {
                    break typed;
                }
                desk = shared
                    .1
                    .wait(desk)
                    .unwrap_or_else(|error| error.into_inner());
            }
        };
        let is_old = || {
            let desk = lock(&shared.0);
            desk.over || desk.question.is_some()
        };
        look_for(&typed, openers, source, &is_old, &mut |answer| {
            let mut desk = lock(&shared.0);
            if !desk.over && desk.question.is_none() {
                desk.answer = Some(answer);
                drop(desk);
                tell();
            }
        });
    }
}

fn look_for(
    typed: &str,
    openers: &mut Openers,
    source: Source<'_>,
    is_old: &dyn Fn() -> bool,
    give: &mut dyn FnMut(Answer),
) {
    let words = words_of(typed);
    let mut answer = Answer {
        typed: typed.to_owned(),
        ..Answer::default()
    };
    if words.is_empty() {
        answer.whole = true;
        return give(answer);
    }
    let mut failed = false;
    let mut ask = |question| {
        if failed || is_old() {
            return Vec::new();
        }
        source(question, &words, is_old).unwrap_or_else(|error| {
            // One that Windows cannot answer: the others would fail as well.
            complain(&error);
            failed = true;
            Vec::new()
        })
    };
    let mut known = HashSet::new();
    let mut found = |rows: Vec<Row>, openers: &mut Openers| -> Vec<(Found, bool)> {
        rows.into_iter()
            .filter_map(|row| {
                let path = path_of(&row.address)?;
                let lower = path.to_lowercase();
                let name = path.rsplit('\\').next()?.to_owned();
                if name.is_empty() || !known.insert(lower.clone()) {
                    return None;
                }
                let found = Found {
                    opener: openers.of(&lower),
                    path,
                    name,
                    changed: row.changed,
                    inside: None,
                };
                Some((found, is_workings(&lower)))
            })
            .collect()
    };

    // What people made themselves; and what is their programs' for later.
    let (mut own, mut later) = apart(found(ask(Question::Documents), openers));
    let (mut folders, theirs) = apart(found(ask(Question::Folders), openers));
    folders.extend(theirs);
    folders.truncate(FOLDERS);
    own.truncate(FILES);
    answer.folders = folders;
    answer.files.clone_from(&own);
    if is_old() {
        return;
    }
    give(answer.clone());

    if words.iter().any(|word| word.chars().count() >= LETTERS) {
        let rows = ask(Question::Inside);
        let mut summaries: Vec<String> = Vec::new();
        let mut places = std::collections::HashMap::new();
        for row in &rows {
            if let Some(path) = path_of(&row.address) {
                places.insert(path, summaries.len());
                summaries.push(row.words.clone());
            }
        }
        let (inside, _) = apart(found(rows, openers));
        let mut opened = 0;
        for mut one in inside.into_iter().take(INSIDE) {
            if is_old() {
                return;
            }
            let summary = places.get(&one.path).map(|at| summaries[*at].as_str());
            let mut place = summary.and_then(|summary| around(summary, &words));
            if place.is_none() && opened < OPENED && is_document_words(&one.path) {
                opened += 1;
                place = read_start(&one.path).and_then(|text| around(&text, &words));
            }
            one.inside = Some(place.unwrap_or_default());
            own.push(one);
        }
    }
    later.extend(
        found(ask(Question::Names), openers)
            .into_iter()
            .map(|(one, _)| one),
    );
    // The two questions for them were each newest first.
    later.sort_by_key(|one| std::cmp::Reverse(one.changed));
    own.extend(later);
    own.truncate(FILES);
    (answer.files, answer.whole) = (own, true);
    if !is_old() {
        give(answer);
    }
}

/// The owner's own, and what belongs to programs; each in the order it was.
fn apart(found: Vec<(Found, bool)>) -> (Vec<Found>, Vec<Found>) {
    let (theirs, own): (Vec<_>, Vec<_>) = found.into_iter().partition(|(_, theirs)| *theirs);
    let only = |list: Vec<(Found, bool)>| list.into_iter().map(|(one, _)| one).collect();
    (only(own), only(theirs))
}

#[cfg(test)]
#[path = "file_search/tests.rs"]
mod tests;
