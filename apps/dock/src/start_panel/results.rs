//! What typing finds, of every kind, in the order it is shown: the answer to
//! a sum, apps, files, folders, and Windows' settings with the power commands.
use super::{
    layout::{Part, What},
    pages::{self, Setting, rank},
};
use crate::{gfx::menu::Sign, strings};
use muelle_core::{
    apps::{fit, fold},
    sums,
};
use muelle_shell::{
    days::Day,
    file_search::{Answer, Found},
};
use std::ops::Range;

/// The tabs while something is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    All,
    Apps,
    Files,
    Folders,
    Settings,
}

impl Kind {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Apps,
        Self::Files,
        Self::Folders,
        Self::Settings,
    ];
}

/// So many of each are shown among the others; under their own tab, all.
const FILES: usize = 5;
const FOLDERS: usize = 2;
const SETTINGS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Sleep,
    Restart,
    ShutDown,
}

impl Power {
    const ALL: [Self; 3] = [Self::Sleep, Self::Restart, Self::ShutDown];

    fn name(self) -> &'static str {
        let t = strings::text();
        match self {
            Self::Sleep => t.start_sleep,
            Self::Restart => t.start_restart,
            Self::ShutDown => t.start_shut_down,
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::Sleep => "standby",
            Self::Restart => "reboot",
            Self::ShutDown => "shutdown turn off power off",
        }
    }

    pub fn sign(self) -> Sign {
        match self {
            Self::Sleep => Sign::Moon,
            Self::Restart => Sign::Undo,
            Self::ShutDown => Sign::Power,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Thing {
    /// The answer to a sum.
    Sum(String),
    /// Where the file is, and the app that opens it, by the dock's id.
    File(String, Option<String>),
    Folder(String),
    Setting(&'static Setting),
    Power(Power),
}

/// Something found, on a line of its own.
#[derive(Clone, Debug)]
pub struct Row {
    pub thing: Thing,
    pub name: String,
    /// Under its name.
    pub about: String,
    /// At its end.
    pub when: String,
}

#[derive(Debug, Default)]
pub struct Results {
    typed: String,
    apps: Vec<usize>,
    /// The sum, the files, the folders and the settings, one after the other.
    pub rows: Vec<Row>,
    sum: usize,
    files: usize,
    folders: usize,
    /// Files may still come.
    waits: bool,
}

/// What a file search needs to be told apart from the rest.
pub struct Files<'a> {
    /// `None` if there is none, so that none has to be waited for.
    pub answer: Option<&'a Answer>,
    pub now: u64,
    /// The user's own folder, which goes without saying.
    pub home: &'a str,
}

impl Results {
    /// `apps` are those found in the catalog; `comma`: decimals come after one.
    pub fn of(typed: &str, apps: Vec<usize>, files: &Files, comma: bool) -> Self {
        let typed = typed.trim();
        let mut rows = Vec::new();
        if let Some(answer) = sums::answer(typed, comma) {
            rows.push(Row {
                name: format!("{typed} = {answer}"),
                about: strings::text().start_copies.into(),
                when: String::new(),
                thing: Thing::Sum(answer),
            });
        }
        let sum = rows.len();
        let (today, yesterday) = (
            Day::of(files.now),
            Day::of(files.now - files.now.min(86_400)),
        );
        let when = |changed| when(Day::of(changed), today, yesterday);
        let empty = Answer::default();
        let answer = files.answer.unwrap_or(&empty);
        rows.extend(answer.files.iter().map(|one| Row {
            thing: Thing::File(one.path.clone(), one.opener.clone()),
            name: one.name.clone(),
            about: about(one, files.home),
            when: when(one.changed),
        }));
        rows.extend(answer.folders.iter().map(|one| Row {
            thing: Thing::Folder(one.path.clone()),
            name: one.name.clone(),
            about: place_of(&one.path, files.home),
            when: String::new(),
        }));
        rows.extend(settings(typed));
        Self {
            typed: fold(typed),
            apps,
            rows,
            sum,
            files: answer.files.len(),
            folders: answer.folders.len(),
            waits: files.answer.is_some_and(|answer| !answer.whole),
        }
    }

    /// The page of a kind, `columns` apps wide. Only among others does a kind
    /// need a heading: else its tab says what it is.
    pub fn parts(&self, kind: Kind, columns: usize) -> Vec<Part> {
        let t = strings::text();
        let all = kind == Kind::All;
        let mut parts = Vec::new();
        if all && self.sum > 0 {
            parts.push(Part::Rows(0..self.sum));
        }
        if (all || kind == Kind::Apps) && !self.apps.is_empty() {
            let most = if all { columns } else { self.apps.len() };
            if all {
                parts.push(Part::Heading(t.start_apps));
            }
            parts.push(Part::Apps(self.apps.iter().take(most).copied().collect()));
        }
        let folders = self.sum + self.files;
        let settings = folders + self.folders;
        let stretches: [(Kind, &'static str, Range<usize>, usize); 3] = [
            (Kind::Files, t.start_files, self.sum..folders, FILES),
            (Kind::Folders, t.start_folders, folders..settings, FOLDERS),
            (
                Kind::Settings,
                t.start_settings,
                settings..self.rows.len(),
                SETTINGS,
            ),
        ];
        for (its, heading, rows, some) in stretches {
            if (all || kind == its) && !rows.is_empty() {
                let most = if all { some } else { rows.len() };
                if all {
                    parts.push(Part::Heading(heading));
                }
                parts.push(Part::Rows(rows.start..rows.end.min(rows.start + most)));
            }
        }
        parts
    }

    /// What is said if there is nothing. `None` while files may still come.
    pub fn nothing(&self) -> Option<&'static str> {
        (!self.waits).then(|| strings::text().start_nothing)
    }

    pub fn thing(&self, row: usize) -> Option<&Thing> {
        self.rows.get(row).map(|row| &row.thing)
    }

    /// Whether Enter may do it without it having been pointed at: nobody
    /// should restart the PC by the first letters of something else.
    pub fn leads(&self, what: &What) -> bool {
        let What::Row(row) = what else {
            return true;
        };
        let is_named = |row: &Row| fold(&row.name) == self.typed;
        self.rows
            .get(*row)
            .is_some_and(|row| !matches!(row.thing, Thing::Power(_)) || is_named(row))
    }

    /// What a row stands for, the same after another answer.
    pub fn key(&self, row: usize) -> Option<&str> {
        let row = self.rows.get(row)?;
        Some(match &row.thing {
            Thing::File(path, _) | Thing::Folder(path) => path,
            Thing::Setting(page) => page.address,
            Thing::Sum(_) => "=",
            Thing::Power(_) => &row.name,
        })
    }
}

/// What of an older answer still holds for what is typed now: it is shown until
/// the new one comes, so that the page does not empty with each letter.
pub fn narrowed(answer: &Answer, typed: &str) -> Answer {
    let folded = fold(typed.trim());
    let holds = |one: &&Found| {
        fit(&fold(&one.name), &folded).is_some()
            || one
                .inside
                .as_ref()
                .is_some_and(|place| fit(&fold(place), &folded).is_some())
    };
    let kept = |list: &[Found]| list.iter().filter(holds).cloned().collect();
    Answer {
        typed: typed.to_owned(),
        files: kept(&answer.files),
        folders: kept(&answer.folders),
        whole: false,
    }
}

fn settings(typed: &str) -> impl Iterator<Item = Row> {
    let t = strings::text();
    let folded = fold(typed);
    let page = |(rank, page): (u8, &'static Setting)| {
        (rank, page.name, t.start_setting, Thing::Setting(page))
    };
    let mut found: Vec<_> = pages::ranked(typed).map(page).collect();
    found.extend(Power::ALL.into_iter().filter_map(|power| {
        let rank = rank(power.name(), power.words(), &folded)?;
        Some((rank, power.name(), t.start_power, Thing::Power(power)))
    }));
    found.sort_by_key(|(rank, ..)| *rank);
    found.into_iter().map(|(_, name, about, thing)| Row {
        thing,
        name: name.into(),
        about: about.into(),
        when: String::new(),
    })
}

fn about(one: &Found, home: &str) -> String {
    let t = strings::text();
    match one.inside.as_deref() {
        None => place_of(&one.path, home),
        Some("") => {
            let place = place_of(&one.path, home);
            t.start_inside_somewhere.replace("{place}", &place)
        }
        Some(text) => t.start_inside.replace("{text}", text),
    }
}

/// The last two folders on the way to it, without the user's own.
fn place_of(path: &str, home: &str) -> String {
    let folder = path.rsplit_once('\\').map_or(path, |(folder, _)| folder);
    let begins = |home: &str| {
        folder
            .get(..home.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(home))
    };
    let own = home.trim_end_matches('\\');
    let rest = folder.get(own.len()..).unwrap_or_default();
    let is_own = !own.is_empty() && begins(own) && rest.starts_with('\\');
    let folders: Vec<&str> = if is_own { rest } else { folder }
        .split('\\')
        .filter(|part| !part.is_empty())
        .collect();
    match folders.as_slice() {
        [drive] if drive.ends_with(':') => format!("{drive}\\"),
        [.., one, two] => format!("{one} › {two}"),
        [one] => (*one).to_owned(),
        [] => String::new(),
    }
}

fn when(day: Option<Day>, today: Option<Day>, yesterday: Option<Day>) -> String {
    let t = strings::text();
    let Some(is) = day.filter(|is| is.year > 1980) else {
        return String::new();
    };
    if day == today {
        t.start_today.into()
    } else if day == yesterday {
        t.start_yesterday.into()
    } else {
        is.text(today.map_or(0, |today| today.year))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = r"C:\Users\Me";
    const NOW: u64 = 1_767_182_400;

    fn found(path: &str, changed: u64, inside: Option<&str>) -> Found {
        Found {
            path: path.into(),
            name: path.rsplit('\\').next().unwrap_or_default().into(),
            changed,
            inside: inside.map(Into::into),
            opener: None,
        }
    }

    fn results(typed: &str, answer: Option<&Answer>) -> Results {
        let files = Files {
            answer,
            now: NOW,
            home: HOME,
        };
        Results::of(typed, vec![3, 4, 5], &files, false)
    }

    fn many() -> Answer {
        let file = |at: u64| found(&format!(r"C:\Users\Me\Music\Mix {at}.flp"), NOW - at, None);
        let folder = |at: u64| found(&format!(r"D:\Mixes\Mix {at}"), NOW, None);
        Answer {
            typed: "mix".into(),
            files: (0..9).map(file).collect(),
            folders: (0..4).map(folder).collect(),
            whole: true,
        }
    }

    #[test]
    fn each_kind_should_have_its_place() {
        let answer = many();
        let results = results("mix", Some(&answer));
        let t = strings::text();
        let settings = results.rows.len() - 13;
        assert!((1..=3).contains(&settings), "Volume mixer, at least");
        assert_eq!(
            results.parts(Kind::All, 2),
            [
                Part::Heading(t.start_apps),
                Part::Apps(vec![3, 4]),
                Part::Heading(t.start_files),
                Part::Rows(0..5),
                Part::Heading(t.start_folders),
                Part::Rows(9..11),
                Part::Heading(t.start_settings),
                Part::Rows(13..13 + settings),
            ]
        );
        assert_eq!(results.parts(Kind::Files, 2), [Part::Rows(0..9)]);
        assert_eq!(results.parts(Kind::Apps, 2), [Part::Apps(vec![3, 4, 5])]);
        assert_eq!(results.key(9), Some(r"D:\Mixes\Mix 0"));
    }

    #[test]
    fn a_sum_should_come_first_and_only_under_all() {
        let results = results("12*3", None);
        assert_eq!(results.rows[0].name, "12*3 = 36");
        assert!(matches!(results.thing(0), Some(Thing::Sum(answer)) if answer == "36"));
        assert_eq!(results.parts(Kind::All, 7)[0], Part::Rows(0..1));
        assert!(results.parts(Kind::Files, 7).is_empty());
    }

    #[test]
    fn nothing_should_be_said_only_once_it_is_known() {
        let mut answer = Answer::default();
        assert_eq!(results("zqxjk", Some(&answer)).nothing(), None);
        answer.whole = true;
        assert!(results("zqxjk", Some(&answer)).nothing().is_some());
        assert!(results("zqxjk", None).nothing().is_some());
    }

    #[test]
    fn the_pc_should_not_restart_by_the_first_letters() {
        let lit = |typed: &str| {
            let results = results(typed, None);
            let is = |row: &Row| matches!(row.thing, Thing::Power(Power::Restart));
            let row = results.rows.iter().position(is);
            row.map(|row| results.leads(&What::Row(row)))
        };
        assert_eq!(lit("rest"), Some(false));
        assert_eq!(lit("reboot"), Some(false));
        assert_eq!(lit("Restart "), Some(true));
        assert_eq!(lit("sound"), None);
        assert!(results("sound", None).leads(&What::Row(0)));
        assert!(results("sound", None).leads(&What::App(0)));
    }

    #[test]
    fn a_file_should_say_where_it_is_and_when_it_changed() {
        let place = |path| place_of(path, HOME);
        assert_eq!(place(r"C:\Users\Me\Documents\a.txt"), "Documents");
        assert_eq!(place(r"c:\users\me\Music\New\Two\a.flp"), "New › Two");
        assert_eq!(place(r"C:\Users\Me\a.txt"), "Users › Me");
        assert_eq!(place(r"C:\Users\Mette\a.txt"), "Users › Mette");
        assert_eq!(place(r"D:\a.txt"), r"D:\");
        assert_eq!(place(r"D:\Studio\a.txt"), "D: › Studio");
        let inside = found(r"D:\Notes\a.txt", NOW, Some("less mix here"));
        assert_eq!(about(&inside, HOME), "Inside: “less mix here”");
        let somewhere = found(r"D:\Notes\a.txt", NOW, Some(""));
        assert_eq!(about(&somewhere, HOME), "Inside, in D: › Notes");
        let (today, before) = (Day::of(NOW), Day::of(NOW - 86_400));
        let when = |changed| when(Day::of(changed), today, before);
        assert_eq!(when(NOW - 60), "Today");
        assert_eq!(when(NOW - 86_400), "Yesterday");
        assert!(when(NOW - 9 * 86_400).contains("22"));
        assert!(when(NOW - 400 * 86_400).ends_with("2024"));
        assert_eq!(when(0), "");
    }

    #[test]
    fn what_still_fits_should_stay_until_the_answer_comes() {
        let mut answer = many();
        answer
            .files
            .push(found(r"D:\To do.txt", NOW, Some("then mix 7 times")));
        answer
            .files
            .push(found(r"D:\Other.txt", NOW, Some("mix it")));
        let still = narrowed(&answer, "mix 7");
        let names: Vec<&str> = still.files.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["Mix 7.flp", "To do.txt"]);
        assert!(still.folders.is_empty() && !still.whole);
    }
}
