//! The apps as the start menu shows them: in which group, in which order,
//! which of the dock's apps each is, and what typing finds.
use super::book::Book;
use muelle_core::apps::{Fit, Group, fit, fold, guess};
use muelle_shell::{app_list::Installed, browser_profiles, tracker::is_program};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct App {
    pub about: Installed,
    pub group: Group,
    /// Only its whole name finds it: the owner hid it.
    pub hidden: bool,
    /// Its name as it is searched.
    folded: String,
    /// No other app here opens the same program.
    alone: bool,
}

/// A tile of the start menu, and the page it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shelf {
    Group(Group),
    Recent,
    All,
}

impl Shelf {
    pub const TILES: [Self; 8] = [
        Self::Group(Group::Music),
        Self::Group(Group::Creativity),
        Self::Group(Group::Games),
        Self::Group(Group::Internet),
        Self::Group(Group::Work),
        Self::Group(Group::Tools),
        Self::Recent,
        Self::All,
    ];
}

/// So many are "recently added": four rows.
const RECENT: usize = 28;
/// More than anyone looks through: they type on.
const FOUND: usize = 98;

#[derive(Debug, Default)]
pub struct Catalog {
    /// By name.
    apps: Vec<App>,
}

impl Catalog {
    /// `installed` in the order of their names.
    pub fn of(installed: Vec<Installed>) -> Self {
        let mut programs = std::collections::HashMap::<String, usize>::new();
        for app in &installed {
            *programs.entry(app.program.clone()).or_default() += 1;
        }
        let apps = installed.into_iter().map(|about| App {
            group: guess(&about.name, &about.program),
            hidden: false,
            folded: fold(&about.name),
            alone: programs.get(&about.program) == Some(&1),
            about,
        });
        Self {
            apps: apps.collect(),
        }
    }

    /// Puts the apps where the owner did, and the others where they seem to
    /// belong.
    pub fn arrange(&mut self, book: &Book) {
        for app in &mut self.apps {
            let id = &app.about.id;
            let guessed = || guess(&app.about.name, &app.about.program);
            app.group = book.group(id).unwrap_or_else(guessed);
            app.hidden = book.is_hidden(id);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&App> {
        self.apps.get(index)
    }

    /// Whether it lists the same apps, under the same names.
    pub fn is_same(&self, other: &Self) -> bool {
        self.apps.len() == other.apps.len()
            && self
                .apps
                .iter()
                .zip(&other.apps)
                .all(|(one, two)| one.about == two.about)
    }

    fn apps(&self) -> impl Iterator<Item = (usize, &App)> {
        let apps = self.apps.iter().enumerate();
        apps.filter(|(_, app)| !app.about.aside && !app.hidden)
    }

    /// The `most` apps used most.
    pub fn most_used(&self, book: &Book, now: u64, most: usize) -> Vec<usize> {
        let mut used: Vec<(usize, f64)> = self
            .apps()
            .map(|(index, app)| (index, book.worth(&app.about.id, now)))
            .filter(|(_, worth)| *worth > 0.0)
            .collect();
        // Those worth the same stay by name.
        used.sort_by(|one, two| two.1.total_cmp(&one.1));
        used.into_iter()
            .take(most)
            .map(|(index, _)| index)
            .collect()
    }

    /// The apps on a page, those used first.
    pub fn on(&self, shelf: Shelf, book: &Book, now: u64) -> Vec<usize> {
        match shelf {
            Shelf::All => self.apps().map(|(index, _)| index).collect(),
            Shelf::Group(group) => {
                let mut on: Vec<usize> = self
                    .apps()
                    .filter(|(_, app)| app.group == group)
                    .map(|(index, _)| index)
                    .collect();
                let worth = |index: &usize| book.worth(&self.apps[*index].about.id, now);
                on.sort_by(|one, two| worth(two).total_cmp(&worth(one)));
                on
            }
            Shelf::Recent => {
                let mut on: Vec<(usize, u64)> = self
                    .apps()
                    .map(|(index, app)| (index, book.since(&app.about.id)))
                    .filter(|(_, since)| *since > 0)
                    .collect();
                on.sort_by_key(|(_, since)| std::cmp::Reverse(*since));
                on.into_iter()
                    .take(RECENT)
                    .map(|(index, _)| index)
                    .collect()
            }
        }
    }

    /// What is typed, best first. What is no app or was hidden has to be
    /// typed in full.
    pub fn find(&self, typed: &str, book: &Book, now: u64) -> Vec<usize> {
        let typed = fold(typed.trim());
        let mut found: Vec<(Fit, f64, usize)> = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(index, app)| {
                let fit = fit(&app.folded, &typed)?;
                (!(app.about.aside || app.hidden) || fit == Fit::Whole)
                    .then(|| (fit, book.worth(&app.about.id, now), index))
            })
            .collect();
        let length = |index: usize| self.apps[index].folded.chars().count();
        found.sort_by(|one, two| {
            (one.0.cmp(&two.0))
                .then(two.1.total_cmp(&one.1))
                .then(length(one.2).cmp(&length(two.2)))
        });
        found
            .into_iter()
            .take(FOUND)
            .map(|(.., index)| index)
            .collect()
    }

    /// The app whose own id this is.
    pub fn with_id(&self, id: &str) -> Option<usize> {
        self.apps.iter().position(|app| app.about.id == id)
    }

    /// The app that the dock knows as `id`.
    pub fn of_dock(&self, id: &str) -> Option<usize> {
        let exact = self.apps.iter().position(|app| app.about.id == id);
        exact.or_else(|| self.apps.iter().position(|app| app.is(id)))
    }

    /// The apps of the dock's `pins` and `recent`, those open now first.
    pub fn favourites(
        &self,
        pins: &[String],
        recent: &[String],
        is_open: impl Fn(&App) -> bool,
    ) -> Vec<String> {
        let mut apps: Vec<&App> = Vec::new();
        for id in pins.iter().chain(recent) {
            let app = self.of_dock(id).and_then(|index| self.apps.get(index));
            let Some(app) = app.filter(|app| !app.about.aside) else {
                continue;
            };
            if !apps.iter().any(|known| known.about.id == app.about.id) {
                apps.push(app);
            }
        }
        apps.sort_by_key(|app| !is_open(app));
        apps.iter().map(|app| app.about.id.clone()).collect()
    }
}

impl App {
    /// Whether the dock's `id` is this app. The dock goes by the program of
    /// an app's windows, which may not be the one its shortcut opens:
    /// `blender-launcher.exe` opens `blender.exe`, and what updates itself
    /// has a folder for each version.
    pub fn is(&self, id: &str) -> bool {
        let about = &self.about;
        if id == about.id {
            return true;
        }
        // A browser's profile is the browser.
        let profile = browser_profiles::is_profile(id)
            .then(|| browser_profiles::program(id))
            .flatten()
            .map(|program| program.to_lowercase());
        let id = profile.as_deref().unwrap_or(id);
        if id == about.program {
            return self.alone || about.id == about.program;
        }
        if !is_program(id) || !is_program(&about.program) {
            return false;
        }
        let (theirs, own) = (Path::new(id), Path::new(&about.program));
        let (Some(folder), Some(theirs_is)) = (own.parent(), theirs.file_name()) else {
            return false;
        };
        if !theirs.starts_with(folder) {
            return false;
        }
        if let Some(started) = &about.started {
            return theirs_is == started.as_str();
        }
        let name = own.file_name().unwrap_or_default().to_string_lossy();
        let opened = ["-launcher", ".launcher", "_launcher", "launcher"]
            .iter()
            .find_map(|end| name.strip_suffix(&format!("{end}.exe")))
            .filter(|name| !name.is_empty())
            .map(|name| format!("{name}.exe"));
        // A shortcut with something to say is another app than its program.
        self.alone
            && (theirs_is == name.as_ref() || opened.is_some_and(|name| theirs_is == name.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, program: &str) -> Installed {
        Installed {
            id: program.into(),
            name: name.into(),
            identity: name.to_lowercase(),
            program: program.into(),
            started: None,
            added: 0,
            aside: false,
        }
    }

    fn names(catalog: &Catalog, indices: &[usize]) -> Vec<String> {
        let name = |index: &usize| catalog.get(*index).map(|app| app.about.name.clone());
        indices.iter().filter_map(name).collect()
    }

    #[test]
    fn favourites_should_be_the_docks_apps_with_the_open_ones_first() {
        let catalog = Catalog::of(vec![
            app("Audacity", r"c:\a.exe"),
            app("Firefox", r"c:\f.exe"),
            app("Paint", r"c:\p.exe"),
            app("Zebra", r"c:\z.exe"),
        ]);
        let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        let pins = ids(&[r"c:\p.exe", "group:1", r"c:\gone.exe", r"c:\a.exe"]);
        let recent = ids(&[r"c:\a.exe", r"c:\f.exe"]);
        let open = catalog.favourites(&pins, &recent, |app| app.is(r"c:\f.exe"));
        assert_eq!(open, ids(&[r"c:\f.exe", r"c:\p.exe", r"c:\a.exe"]));
    }

    #[test]
    fn pages_should_have_their_apps_in_order() {
        let mut manual = app("Paint manual", r"c:\p\manual.pdf");
        manual.aside = true;
        let catalog = Catalog::of(vec![
            app("Audacity", r"c:\a.exe"),
            app("Firefox", r"c:\f.exe"),
            app("Paint", r"c:\p\paint.exe"),
            manual,
            app("Spotify", r"c:\s.exe"),
        ]);
        let mut book = Book::default();
        let mut later = app("Spotify", r"c:\s.exe");
        later.added = 50;
        book.note(&[later], &[], 100);
        book.opened(r"c:\s.exe", 1_000);
        book.opened(r"c:\f.exe", 1_000);
        book.opened(r"c:\f.exe", 2_000);
        let used = catalog.most_used(&book, 2_000, 7);
        assert_eq!(names(&catalog, &used), ["Firefox", "Spotify"]);
        assert_eq!(catalog.most_used(&book, 2_000, 1).len(), 1);
        let on = |shelf| names(&catalog, &catalog.on(shelf, &book, 2_000));
        assert_eq!(on(Shelf::Group(Group::Music)), ["Spotify", "Audacity"]);
        assert_eq!(on(Shelf::All), ["Audacity", "Firefox", "Paint", "Spotify"]);
        assert_eq!(on(Shelf::Recent), ["Spotify"]);
        assert!(on(Shelf::Group(Group::Games)).is_empty());
    }

    #[test]
    fn typing_should_find_the_app_that_is_used() {
        let mut manual = app("Steam manual", r"c:\m.pdf");
        manual.aside = true;
        let catalog = Catalog::of(vec![
            app("FL Studio", r"c:\fl.exe"),
            app("Stack", r"c:\stack.exe"),
            app("Steam", r"c:\steam.exe"),
            manual,
        ]);
        let mut book = Book::default();
        book.opened(r"c:\steam.exe", 1_000);
        let find = |typed: &str| names(&catalog, &catalog.find(typed, &book, 1_000));
        assert_eq!(find(" ST "), ["Steam", "Stack", "FL Studio"]);
        assert_eq!(find("fls"), ["FL Studio"]);
        assert_eq!(find("steam m"), Vec::<String>::new());
        assert_eq!(find("steam manual"), ["Steam manual"]);
        assert!(find("  ").is_empty());
    }

    #[test]
    fn apps_should_be_where_the_owner_put_them() {
        let mut catalog = Catalog::of(vec![
            app("Audacity", r"c:\a.exe"),
            app("Firefox", r"c:\f.exe"),
            app("Paint", r"c:\p.exe"),
        ]);
        let mut book = Book::default();
        book.put_in(r"c:\f.exe", Group::Music);
        book.hide(r"c:\p.exe", true);
        book.opened(r"c:\p.exe", 1_000);
        catalog.arrange(&book);
        let on = |shelf| names(&catalog, &catalog.on(shelf, &book, 1_000));
        assert_eq!(on(Shelf::Group(Group::Music)), ["Audacity", "Firefox"]);
        assert!(on(Shelf::Group(Group::Internet)).is_empty());
        assert_eq!(on(Shelf::All), ["Audacity", "Firefox"]);
        assert!(catalog.most_used(&book, 1_000, 7).is_empty());
        let find = |typed: &str| names(&catalog, &catalog.find(typed, &book, 1_000));
        assert!(find("pain").is_empty());
        assert_eq!(find("paint"), ["Paint"]);
        // Shown again, and back in the group it seems to belong to.
        catalog.arrange(&Book::default());
        assert_eq!(names(&catalog, &catalog.on(Shelf::All, &book, 0)).len(), 3);
    }

    #[test]
    fn an_app_should_be_known_by_its_windows() {
        let mut chat = app("Chat", r"c:\chat\update.exe");
        chat.started = Some("chat.exe".into());
        chat.id = r"shell:AppsFolder\com.chat".into();
        let mut web = app("Web app", r"c:\browser\browser.exe");
        web.id = r"shell:AppsFolder\web".into();
        let mut prompt = app("Build prompt", r"c:\windows\system32\cmd.exe");
        prompt.id = r"shell:AppsFolder\prompt".into();
        let catalog = Catalog::of(vec![
            app("Browser", r"c:\browser\browser.exe"),
            prompt,
            chat,
            app("Drawing", r"c:\draw\draw-launcher.exe"),
            app("Maker", r"c:\maker\maker.exe"),
            web,
        ]);
        let is = |id: &str| {
            catalog
                .of_dock(id)
                .map(|index| names(&catalog, &[index]).remove(0))
        };
        assert_eq!(is(r"c:\chat\app-1.0.9\chat.exe").as_deref(), Some("Chat"));
        assert_eq!(is(r"c:\chat\app-1.0.9\crash.exe"), None);
        assert_eq!(is(r"c:\draw\draw.exe").as_deref(), Some("Drawing"));
        assert_eq!(is(r"c:\browser\browser.exe").as_deref(), Some("Browser"));
        assert_eq!(is(r"shell:AppsFolder\web").as_deref(), Some("Web app"));
        assert_eq!(is(r"c:\maker\bin\maker.exe").as_deref(), Some("Maker"));
        assert_eq!(is(r"c:\makers\maker.exe"), None);
        assert_eq!(
            is(r"c:\windows\system32\cmd.exe").as_deref(),
            Some("Build prompt")
        );
    }
}
