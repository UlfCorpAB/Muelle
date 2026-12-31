//! What the start menu remembers from one day to the next: how much each app
//! is used, when it was first seen here, the group the owner put it in and
//! whether they hid it. Only on this PC, and nothing in it is ever logged.
use muelle_core::apps::{Group, Use};
use muelle_shell::{app_counts::Count, app_list::Installed};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Used {
    score: f64,
    at: u64,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Pages {
    /// It has taken over what Windows knew.
    begun: bool,
    used: HashMap<String, Used>,
    /// In seconds since 1970; 0 for those here from before.
    seen: HashMap<String, u64>,
    /// The groups that were chosen, by their keys.
    groups: HashMap<String, String>,
    hidden: BTreeSet<String>,
}

#[derive(Debug, Default)]
pub struct Book {
    pages: Pages,
    /// Nowhere: it is not kept.
    file: Option<PathBuf>,
}

pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

impl Book {
    pub fn open_usual() -> Self {
        let folder = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default());
        Self::open(&folder.join("Muelle").join("start-menu.json"))
    }

    /// One that cannot be read is begun again: it is only habits.
    fn open(file: &Path) -> Self {
        let pages = fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            pages: pages.unwrap_or_default(),
            file: Some(file.to_owned()),
        }
    }

    pub fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let partial = file.with_extension("json.tmp");
        let saved = serde_json::to_vec(&self.pages)
            .map_err(std::io::Error::from)
            .and_then(|bytes| fs::write(&partial, bytes))
            .and_then(|()| fs::rename(&partial, file));
        if let Err(error) = saved {
            muelle_shell::log::line(&format!("menú de inicio: no se guarda el uso: {error}"));
        }
    }

    /// Whether it still has to learn what Windows knows.
    pub fn is_new(&self) -> bool {
        !self.pages.begun
    }

    /// The apps found here now, and at first how often Windows saw each.
    /// Whether anything in it is new.
    pub fn note(&mut self, apps: &[Installed], counts: &[Count], now: u64) -> bool {
        let is_new = self.is_new();
        let before = self.pages.seen.len();
        for app in apps {
            let at = if is_new { app.added.min(now) } else { now };
            self.pages.seen.entry(app.id.clone()).or_insert(at);
        }
        if is_new && !apps.is_empty() {
            self.pages.begun = true;
            for app in apps.iter().filter(|app| !app.aside) {
                if let Some(count) = counted(app, apps, counts) {
                    let Use { score, at } = Use::from_count(count.times, count.at.min(now));
                    self.pages.used.insert(app.id.clone(), Used { score, at });
                }
            }
            return true;
        }
        self.pages.seen.len() != before
    }

    /// These are in use, the first one most: what the owner keeps in the dock.
    /// Windows counts only what its own Start and taskbar open, so its numbers
    /// may be from before Muelle. Each is worth about one opening, so that
    /// real use soon decides.
    pub fn favour(&mut self, ids: &[String], now: u64) {
        // A while ago, for the first opening to count.
        let at = now.saturating_sub(3_600);
        for (place, id) in ids.iter().enumerate() {
            let score = 1.0 / (1.0 + place as f64 / 20.0);
            if score > self.worth(id, now) {
                self.pages.used.insert(id.clone(), Used { score, at });
            }
        }
    }

    /// It was opened; whether that counts.
    pub fn opened(&mut self, id: &str, now: u64) -> bool {
        let entry = self.pages.used.entry(id.to_owned());
        let used = entry.or_insert(Used { score: 0.0, at: 0 });
        let mut one = Use {
            score: used.score,
            at: used.at,
        };
        let counts = one.opened(now);
        *used = Used {
            score: one.score,
            at: one.at,
        };
        counts
    }

    pub fn worth(&self, id: &str, now: u64) -> f64 {
        self.pages.used.get(id).map_or(0.0, |used| {
            let Used { score, at } = *used;
            Use { score, at }.worth(now)
        })
    }

    /// The group it was put in, if it was.
    pub fn group(&self, id: &str) -> Option<Group> {
        Group::of_key(self.pages.groups.get(id)?)
    }

    pub fn put_in(&mut self, id: &str, group: Group) {
        let groups = &mut self.pages.groups;
        groups.insert(id.to_owned(), group.key().to_owned());
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.pages.hidden.contains(id)
    }

    pub fn hide(&mut self, id: &str, hides: bool) {
        if hides {
            self.pages.hidden.insert(id.to_owned());
        } else {
            self.pages.hidden.remove(id);
        }
    }

    /// When it came here; 0 if it always was or nobody knows.
    pub fn since(&self, id: &str) -> u64 {
        self.pages.seen.get(id).copied().unwrap_or(0)
    }
}

/// Windows' count for an app: by its program, its identity or its shortcut,
/// whichever has more.
fn counted<'a>(app: &Installed, apps: &[Installed], counts: &'a [Count]) -> Option<&'a Count> {
    let has_program = !app.program.is_empty();
    // Several shortcuts may open one program: only its own counts then.
    let is_alone = || apps.iter().filter(|one| one.program == app.program).count() == 1;
    let by_program = has_program && (app.id == app.program || is_alone());
    let shortcut = format!("\\{}.lnk", app.name.to_lowercase());
    let is = |count: &&Count| {
        by_program && count.what == app.program
            || count.what == app.identity
            || count.what.ends_with(&shortcut)
    };
    counts.iter().filter(is).max_by_key(|count| count.times)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_the_dock_should_come_before_what_windows_counted_long_ago() {
        const DAY: u64 = 86_400;
        let apps = ["old", "first", "second"].map(|id| app(id, id, id, 0));
        let now = 100 * DAY;
        let mut book = Book::default();
        book.note(&apps, &[count("old", 6, now - 75 * DAY)], now);
        book.favour(&["first".into(), "second".into()], now);
        let worth = |book: &Book, id: &str| book.worth(id, now + 1);
        assert!(worth(&book, "first") > worth(&book, "second"));
        assert!(worth(&book, "second") > worth(&book, "old"));
        // One opening is enough to go first, also right after.
        assert!(book.opened("second", now + 1));
        assert!(worth(&book, "second") > worth(&book, "first"));
        // What Windows saw much used just now stays ahead.
        let mut book = Book::default();
        book.note(&apps, &[count("old", 40, now - DAY)], now);
        book.favour(&["first".into(), "old".into()], now);
        assert!(worth(&book, "old") > worth(&book, "first"));
    }

    pub fn app(id: &str, name: &str, program: &str, added: u64) -> Installed {
        Installed {
            id: id.into(),
            name: name.into(),
            identity: format!("identity.{}", name.to_lowercase()),
            program: program.into(),
            started: None,
            added,
            aside: false,
        }
    }

    fn count(what: &str, times: u32, at: u64) -> Count {
        Count {
            what: what.into(),
            times,
            at,
        }
    }

    #[test]
    fn a_new_book_should_begin_with_what_windows_knows() {
        let apps = [
            app("c:\\a.exe", "Paper", "c:\\a.exe", 500),
            app("shell:AppsFolder\\web", "Web app", "c:\\browser.exe", 0),
            app("c:\\browser.exe", "Browser", "c:\\browser.exe", 9_999),
            app("shell:AppsFolder\\Store!App", "Store", "", 0),
        ];
        let counts = [
            count("c:\\a.exe", 3, 900),
            count("d:\\programs\\paper.lnk", 40, 950),
            count("c:\\browser.exe", 100, 990),
            count("identity.store", 5, 990),
        ];
        let mut book = Book::default();
        assert!(book.is_new() && book.note(&apps, &counts, 1_000));
        assert!(!book.is_new());
        let worth = |id: &str| book.worth(id, 1_000);
        assert!(
            worth("c:\\a.exe") > worth("shell:AppsFolder\\Store!App"),
            "40 times"
        );
        assert!(worth("c:\\browser.exe") > worth("c:\\a.exe"));
        assert_eq!(
            worth("shell:AppsFolder\\web"),
            0.0,
            "the browser's count is not its own"
        );
        assert_eq!(book.since("c:\\a.exe"), 500);
        assert_eq!(
            book.since("c:\\browser.exe"),
            1_000,
            "a clock that was wrong"
        );
    }

    #[test]
    fn only_apps_that_come_later_should_be_new() {
        let mut book = Book::default();
        let old = app("old", "Old", "", 0);
        assert!(book.note(std::slice::from_ref(&old), &[], 100));
        let counts = [count("identity.old", 9, 50)];
        assert!(!book.note(std::slice::from_ref(&old), &counts, 200));
        assert_eq!(book.worth("old", 200), 0.0, "Windows is asked once");
        assert!(book.note(&[old, app("new", "New", "", 7)], &[], 300));
        assert_eq!((book.since("old"), book.since("new")), (0, 300));
    }

    #[test]
    fn a_pc_whose_list_could_not_be_read_should_be_asked_again() {
        let mut book = Book::default();
        assert!(!book.note(&[], &[], 100));
        assert!(book.is_new());
    }

    #[test]
    fn it_should_be_the_same_after_a_restart() {
        let file = env::temp_dir().join(format!("muelle-book-{}.json", std::process::id()));
        let mut book = Book::open(&file);
        assert!(book.opened("a", 1_000));
        assert!(!book.opened("a", 1_010), "the same time");
        assert!(book.opened("a", 2_000));
        book.put_in("a", Group::Games);
        book.hide("a", true);
        book.hide("b", true);
        book.hide("b", false);
        book.save();
        let again = Book::open(&file);
        fs::write(&file, b"not a book").unwrap();
        let broken = Book::open(&file);
        let _ = fs::remove_file(&file);
        assert_eq!(again.pages, book.pages);
        assert!(again.worth("a", 2_000) > 1.9);
        assert_eq!(
            (again.group("a"), again.group("b")),
            (Some(Group::Games), None)
        );
        assert!(again.is_hidden("a") && !again.is_hidden("b"));
        assert_eq!(broken.pages, Pages::default());
    }
}
