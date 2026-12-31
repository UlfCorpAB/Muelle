//! What the start menu does with what is typed: apps, settings and sums are
//! there at once; files come from Windows' index a moment later, and take
//! their places on the page as it is. Nothing of it is logged or kept.
use super::{
    App, Catalog, Kind, Open, Outside, Page, Result, Results, SLEEP, State, What, book, catalog,
    chosen, clipboard,
};
use crate::{
    app::start_panel::{RESTART, SHUT_DOWN},
    control_center::window::Key,
    gfx::menu::Sign,
    start_panel::{
        results::{Files, Power, Thing, narrowed},
        view::{Badge, Face, Line},
    },
};
use muelle_shell::{days, file_search::Answer};
use std::{
    collections::{BTreeMap, HashMap},
    env,
};

/// What a place on the page stands for, which a newer answer does not change:
/// an app's id, or a result's own key.
type Meaning = (bool, String);

/// The rows as they are drawn.
pub(super) fn lines(
    results: &Results,
    catalog: &Catalog,
    icons: &BTreeMap<String, String>,
) -> Vec<Line> {
    // Most of them open in the same few apps.
    let mut faces = HashMap::<&str, Face>::new();
    let mut lines = Vec::with_capacity(results.rows.len());
    for row in &results.rows {
        let badge = match &row.thing {
            Thing::Sum(_) => Badge::Sign(Sign::Equals),
            Thing::File(_, None) => Badge::Paper(None),
            Thing::File(_, Some(id)) => {
                let face = faces.entry(id);
                let face = face.or_insert_with(|| opener(id, catalog, icons));
                Badge::Paper(Some(face.clone()))
            }
            Thing::Folder(_) => Badge::Sign(Sign::Folder),
            Thing::Setting(_) => Badge::Sign(Sign::Sliders),
            Thing::Power(power) => Badge::Sign(power.sign()),
        };
        lines.push(Line {
            badge,
            name: row.name.clone(),
            about: row.about.clone(),
            when: row.when.clone(),
        });
    }
    lines
}

/// The icon of the app that opens a file: the dock's, if that has another.
fn opener(id: &str, catalog: &Catalog, icons: &BTreeMap<String, String>) -> Face {
    let app = catalog.of_dock(id).and_then(|index| catalog.get(index));
    Face {
        // One without an icon leaves the page empty.
        name: String::new(),
        id: app
            .map_or(id, |app: &catalog::App| &app.about.id)
            .to_owned(),
        chosen: app.and_then(|app| chosen(icons, app)),
    }
}

impl Open {
    fn meaning(&self, what: &What, catalog: &Catalog) -> Option<Meaning> {
        match what {
            What::Row(row) => Some((false, self.results.key(*row)?.to_owned())),
            what => Some((true, catalog.get(what.app()?)?.about.id.clone())),
        }
    }

    /// Lights the place at `at`, or else the first that Enter may open.
    pub(super) fn light_result(&mut self, at: Option<usize>) -> Result<()> {
        let first = || {
            let mut spots = self.view.spots().iter();
            spots.position(|spot| spot.what.acts() && self.results.leads(&spot.what))
        };
        let at = at.or_else(first);
        self.view.light(at)
    }

    /// Left and right go from app to app once one of them was gone to: in the
    /// text there is nothing more to that side, or nothing to do.
    pub(super) fn goes_along(&self, left: bool, key: Key) -> bool {
        let spots = self.view.spots();
        let what = self.view.lit().and_then(|lit| spots.get(lit));
        let is_app = what.is_some_and(|spot| matches!(spot.what, What::App(_)));
        let at_end = self.field.caret() == self.field.text().len();
        let is_plain = !key.shift && !key.ctrl && self.field.selected().is_empty();
        let toward = if left {
            super::Toward::Left
        } else {
            super::Toward::Right
        };
        let goes = || super::step(spots, self.view.lit(), toward).is_some();
        is_app && at_end && is_plain && goes()
    }
}

impl App {
    /// The text is another one: what it finds here, and the question for the
    /// index. Until that answers, the files that still fit stay.
    pub(super) fn look_for_typed(&mut self) -> Result<()> {
        let Some(open) = &mut self.start.open else {
            return Ok(());
        };
        let typed = open.field.text().trim();
        open.answer = open.files.as_ref().map(|files| {
            files.ask(typed);
            let before = open.answer.take().unwrap_or_default();
            narrowed(&before, typed)
        });
        let page = match open.page {
            Page::Found(kind) => Page::Found(kind),
            _ => Page::Found(Kind::All),
        };
        self.find_again();
        self.turn_start_page(page)
    }

    /// The results for what is typed and what is known now.
    fn find_again(&mut self) {
        let State {
            open,
            catalog,
            book,
            ..
        } = &mut self.start;
        let Some(open) = open else {
            return;
        };
        let typed = open.field.text();
        let now = book::now();
        let home = env::var("USERPROFILE").unwrap_or_default();
        let files = Files {
            answer: open.answer.as_ref(),
            now,
            home: &home,
        };
        let apps = catalog.find(typed, book, now);
        open.results = Results::of(typed, apps, &files, days::decimal_comma());
    }

    /// Files and folders have been found.
    pub(crate) fn start_files(&mut self) -> Result<()> {
        let answer = self
            .start
            .open
            .as_ref()
            .and_then(|open| open.files.as_ref()?.take());
        answer.map_or(Ok(()), |answer| self.take_files(answer))
    }

    pub(super) fn take_files(&mut self, answer: Answer) -> Result<()> {
        let Some(open) = &mut self.start.open else {
            return Ok(());
        };
        // The text may have changed since.
        if !open.page.is_found() || answer.typed != open.field.text().trim() {
            return Ok(());
        }
        open.answer = Some(answer);
        self.renew_results()
    }

    /// Finds again, and changes the page where it is: what was gone to stays
    /// lit, wherever it is now.
    pub(super) fn renew_results(&mut self) -> Result<()> {
        let Some(open) = &self.start.open else {
            return Ok(());
        };
        let lit = open.view.lit().filter(|_| open.steered);
        let lit = lit.and_then(|lit| open.view.spots().get(lit));
        let before = lit.and_then(|spot| open.meaning(&spot.what, &self.start.catalog));
        self.find_again();
        let Some(open) = &self.start.open else {
            return Ok(());
        };
        let sheet = self.start_sheet(open.page, &open.results, open.size.0);
        let State { open, catalog, .. } = &mut self.start;
        if let Some(open) = open {
            open.pressed = None;
            open.view.renew(&self.gfx, sheet)?;
            let is = |what: &What| before.is_some() && open.meaning(what, catalog) == before;
            let at = open.view.spots().iter().position(|spot| is(&spot.what));
            open.steered = at.is_some();
            open.light_result(at)?;
        }
        self.fill_start_panel()
    }

    /// Does what a click on a row does.
    pub(super) fn choose_result(&mut self, row: usize) -> Result<Option<Outside>> {
        let Some(open) = &self.start.open else {
            return Ok(None);
        };
        let Some(thing) = open.results.thing(row).cloned() else {
            return Ok(None);
        };
        let address = match thing {
            Thing::Sum(answer) => {
                // Back to where it is wanted.
                if clipboard::set_text(open.window.hwnd().0 as isize, &answer) {
                    self.close_start_panel();
                }
                return Ok(None);
            }
            Thing::Power(power) => {
                self.start_power_command(match power {
                    Power::Sleep => SLEEP,
                    Power::Restart => RESTART,
                    Power::ShutDown => SHUT_DOWN,
                });
                return Ok(None);
            }
            Thing::File(path, _) | Thing::Folder(path) => path,
            Thing::Setting(page) => page.address.to_owned(),
        };
        self.shut_start_panel(true);
        Ok(Some(Outside::Open(address)))
    }
}
