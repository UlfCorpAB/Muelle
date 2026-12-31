//! The start menu's right-click menus: what can be done with an app or with a
//! file that was found.
use super::{App, Open, Outside, Result, What, catalog, chosen};
use crate::{
    app::{
        CMD_CHANGE_ICON, CMD_OPEN, CMD_RESTORE_ICON, CMD_REVEAL, CMD_TOGGLE_PIN, MenuRequest,
        MenuTarget, preferences::explorer_id,
    },
    gfx::menu::Sign,
    menu::{MenuItem, MenuStyle, Picture, Placement},
    start_panel::{catalog::Shelf, results::Thing},
    strings,
};
use muelle_core::apps::Group;
use muelle_shell::{browser_profiles, tracker};
use windows::Win32::Foundation::{HWND, POINT};

const HIDE: u32 = 60;
/// The groups, from here on.
const GROUPS: u32 = 70;

impl Open {
    /// The middle of a place on the page, on the screen.
    fn middle(&self, spot: usize) -> Option<(f32, f32)> {
        let rect = self.view.rect_of(spot)?;
        Some((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0))
    }
}

impl App {
    /// The menu of a place on the page, at the pointer, or on it when it was
    /// asked for with the keyboard.
    pub(super) fn start_spot_menu(
        &mut self,
        spot: usize,
        at: Option<(f32, f32)>,
    ) -> Option<Outside> {
        let open = self.start.open.as_ref()?;
        let (x, y) = at.or_else(|| open.middle(spot))?;
        let anchor = POINT {
            x: open.corner.0 + open.px(x),
            y: open.corner.1 + open.px(y),
        };
        let t = strings::text();
        let (target, items) = match &open.view.spots().get(spot)?.what {
            What::Row(row) => match open.results.thing(*row)? {
                Thing::File(path, _) | Thing::Folder(path) => {
                    let items = vec![
                        MenuItem::signed(CMD_OPEN, t.open, Sign::Open),
                        MenuItem::signed(CMD_REVEAL, t.show_in_explorer, Sign::Folder),
                    ];
                    (MenuTarget::StartFile(path.clone()), items)
                }
                _ => return None,
            },
            what => {
                let app = self.start.catalog.get(what.app()?)?;
                let id = app.about.id.clone();
                (MenuTarget::StartApp(id), self.start_app_items(app))
            }
        };
        Some(Outside::Menu(MenuRequest {
            gfx: self.gfx.clone(),
            target,
            items,
            anchor,
            style: MenuStyle::Phone,
            placement: Placement::Pointer,
            look: open.look,
        }))
    }

    fn start_app_items(&self, app: &catalog::App) -> Vec<MenuItem> {
        let t = strings::text();
        let mut items = vec![
            MenuItem::signed(CMD_OPEN, t.open, Sign::Open),
            MenuItem::Action {
                command: CMD_TOGGLE_PIN,
                label: t.keep_in_dock.into(),
                checked: self.pinned_id(app).is_some(),
                enabled: true,
                icon: Some(Picture::Sign(Sign::Pin)),
            },
            MenuItem::Separator,
            MenuItem::signed(CMD_CHANGE_ICON, t.change_icon, Sign::Picture),
        ];
        if chosen(&self.config.custom_icons, app).is_some() {
            let restore = MenuItem::signed(CMD_RESTORE_ICON, t.restore_icon, Sign::Undo);
            items.push(restore);
        }
        // Manuals and the like are on no page.
        if app.about.aside {
            return items;
        }
        let group = |(at, group): (usize, Group)| MenuItem::Action {
            command: GROUPS + at as u32,
            label: super::shelf_name(Shelf::Group(group)).into(),
            checked: app.group == group,
            enabled: true,
            icon: None,
        };
        items.push(MenuItem::Submenu {
            label: t.start_move.into(),
            enabled: true,
            items: Group::ALL.into_iter().enumerate().map(group).collect(),
        });
        items.push(MenuItem::Separator);
        let hide = if app.hidden {
            t.start_unhide
        } else {
            t.start_hide
        };
        items.push(MenuItem::signed(HIDE, hide, Sign::Remove));
        items
    }

    /// The pin in the dock that is this app, in a group there or not.
    fn pinned_id(&self, app: &catalog::App) -> Option<String> {
        let pins = self.roster.pinned_apps();
        pins.into_iter().find(|id| app.is(id))
    }

    /// The id that the dock has for an app, or would have for its windows.
    fn dock_id(&self, app: &catalog::App) -> String {
        let open = || {
            let windows = self.windows.iter().map(|window| &window.app_id);
            windows.into_iter().find(|id| app.is(id)).cloned()
        };
        let about = &app.about;
        let program = || {
            let is_whole = about.started.is_none() && tracker::is_program(&about.program);
            (is_whole && app.is(&about.program)).then(|| tracker::normalize_id(&about.program))
        };
        let known = self.pinned_id(app).or_else(open).or_else(program);
        known.unwrap_or_else(|| about.id.clone())
    }

    /// Every id that an app's chosen icon is kept under, so that the dock and
    /// the start menu show the same one.
    fn icon_ids(&self, app: &catalog::App) -> Vec<String> {
        let mut ids = vec![app.about.id.clone(), self.dock_id(app)];
        let entries = self.entries.iter().filter_map(|entry| entry.id.as_ref());
        let chosen = self.config.custom_icons.keys();
        let others = entries.chain(chosen).filter(|id| app.is(id)).cloned();
        ids.extend(others);
        // A browser's profile has an icon of its own.
        ids.retain(|id| !browser_profiles::is_profile(id));
        ids.sort();
        ids.dedup();
        ids
    }

    /// The same for an icon in the dock, which may be none of the start menu's.
    pub(in crate::app) fn icon_ids_of(&self, id: String) -> Vec<String> {
        let catalog = &self.start.catalog;
        let app = (!browser_profiles::is_profile(&id))
            .then(|| catalog.get(catalog.of_dock(&id)?))
            .flatten();
        let mut ids = vec![id];
        for other in app.map(|app| self.icon_ids(app)).unwrap_or_default() {
            if !ids.contains(&other) {
                ids.push(other);
            }
        }
        ids
    }

    /// What was chosen in an app's menu.
    pub(in crate::app) fn start_app_command(
        &mut self,
        id: &str,
        command: u32,
    ) -> Result<Option<Outside>> {
        let start = &mut self.start;
        // The list may have been read again meanwhile.
        let Some(index) = start.catalog.with_id(id) else {
            return Ok(None);
        };
        let Some(app) = start.catalog.get(index).cloned() else {
            return Ok(None);
        };
        match command {
            CMD_OPEN => return self.launch_from_start(index, false),
            CMD_TOGGLE_PIN => {
                let id = self.dock_id(&app);
                if id == explorer_id() {
                    self.set_explorer_pin(!self.roster.is_pinned(&id))?;
                    return Ok(None);
                }
                return self.toggle_pin(id);
            }
            CMD_CHANGE_ICON => return Ok(Some(Outside::ChangeIcon(self.icon_ids(&app)))),
            CMD_RESTORE_ICON => {
                let ids = self.icon_ids(&app);
                self.restore_icon(&ids);
            }
            HIDE => {
                start.book.hide(id, !app.hidden);
                start.book.save();
            }
            command => {
                let at = command.checked_sub(GROUPS).map(|at| at as usize);
                let Some(group) = at.and_then(|at| Group::ALL.get(at)) else {
                    return Ok(None);
                };
                start.book.put_in(id, *group);
                start.book.save();
            }
        }
        self.start.catalog.arrange(&self.start.book);
        self.renew_start_panel()?;
        Ok(None)
    }

    /// What was chosen in the menu of a file or folder.
    pub(in crate::app) fn start_file_command(
        &mut self,
        path: String,
        command: u32,
    ) -> Option<Outside> {
        let outside = match command {
            CMD_OPEN => Outside::Open(path),
            CMD_REVEAL => Outside::Reveal(path),
            _ => return None,
        };
        self.shut_start_panel(true);
        Some(outside)
    }

    /// The panel's window, which a dialog of its own belongs to.
    pub(in crate::app) fn start_window(&self) -> Option<HWND> {
        self.start.open.as_ref().map(|open| open.window.hwnd())
    }
}
