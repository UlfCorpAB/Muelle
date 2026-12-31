//! Context menus and deferred shell actions, always outside the App borrow.

use std::{env, sync::atomic::Ordering, thread};

use anyhow::Result;
use muelle_core::{layout::Rect, magnify::magnify};
use muelle_shell::{
    custom_icons::{self, Chosen},
    end_task::PreparedEndTask,
    jumplist, launcher, pins, start_menu, tracker, window_move,
};
use windows::Win32::Foundation::{HWND, POINT};

use crate::{
    folder_menu,
    menu::{self, MenuItem, MenuStyle, Picture, Placement, Sign},
    shell_work::{self, Action as ShellAction},
    strings::{self, text},
};

use super::{
    App, CMD_CHANGE_ICON, CMD_CLOSE_WINDOW, CMD_EMPTY_BIN, CMD_END_TASK, CMD_FORGET_RECENT,
    CMD_HIDE_FIXED, CMD_JUMP, CMD_MOVE_TO_SCREEN, CMD_OPEN, CMD_QUIT_APP, CMD_QUIT_DOCK,
    CMD_REMOVE_FOLDER, CMD_RESTORE_ICON, CMD_REVEAL, CMD_RUN_AS_ADMIN, CMD_SETTINGS,
    CMD_SHOW_DESKTOP, CMD_TASK_MANAGER, CMD_TASKBAR_SETTINGS, CMD_TOGGLE_HIDING, CMD_TOGGLE_PIN,
    CMD_UNGROUP, CMD_WINDOW, MAIN_WINDOW, MENU_TITLE_CHARS, MENU_WINDOWS, MenuRequest, MenuTarget,
    Outside, Role, Stage,
    events::menu_bar_refresh,
    lifecycle::{main_window, request_quit},
    preferences::{
        explorer_id, fixed_item_preference, forget_shortcuts_folder, hide_fixed_item, save_settings,
    },
    shorten, window_of, with_app, with_app_then,
};

pub(super) fn run_outside(outside: Outside) {
    let submit = |action| {
        let result = shell_work::dispatch(action);
        if let Err(error) = result {
            eprintln!("muelle: operación no iniciada: {error:#}");
            shell_work::notify_not_started();
        }
    };
    match outside {
        Outside::Open(id) => submit(ShellAction::Open { id }),
        Outside::OpenWeatherSettings => submit(ShellAction::WeatherSettings),
        Outside::OpenStart => {
            start_menu::refresh();
            launcher::open_start_menu();
        }
        Outside::Activate(windows) => launcher::activate(&windows),
        Outside::Minimize(windows) => launcher::minimize(&windows),
        Outside::Reveal(path) => submit(ShellAction::Reveal { path }),
        Outside::OpenWith(app, files) => submit(ShellAction::OpenWith { app, files }),
        Outside::Recycle(files) => submit(ShellAction::Recycle { files }),
        Outside::Transfer {
            folder,
            files: paths,
            copy,
        } => submit(ShellAction::Transfer {
            files: paths,
            folder,
            copy,
        }),
        Outside::EmptyBin => submit(ShellAction::EmptyBin),
        Outside::QuitDock => request_quit(),
        Outside::OpenAsAdmin(id) => submit(ShellAction::OpenAsAdmin { id }),
        Outside::ShowDesktop => launcher::show_desktop(),
        Outside::UnpinFromTaskbar(id) => submit(ShellAction::Unpin { id }),
        Outside::OpenJump { target, program } => submit(ShellAction::OpenJump { target, program }),
        Outside::OpenSettings => {
            // The settings app is installed next to the dock.
            let settings = env::current_exe()
                .ok()
                .map(|exe| exe.with_file_name("muelle-settings.exe"));
            match settings {
                Some(path) if path.exists() => submit(ShellAction::Open {
                    id: path.to_string_lossy().into_owned(),
                }),
                _ => eprintln!("muelle: no se encontró muelle-settings.exe junto al dock"),
            }
        }
        Outside::InputMenu { gfx, anchor, look } => {
            use muelle_shell::keyboard;
            let context = keyboard::Context::current();
            let layouts = keyboard::layouts(strings::text().keyboard);
            const SETTINGS: u32 = u32::MAX;
            let mut items: Vec<MenuItem> = layouts
                .iter()
                .enumerate()
                .map(|(index, layout)| MenuItem::Action {
                    command: index as u32 + 1,
                    label: layout.name.replace('&', "&&"),
                    checked: context.is_some_and(|context| context.layout == layout.handle),
                    enabled: context.is_some(),
                    icon: None,
                })
                .collect();
            if !items.is_empty() {
                items.push(MenuItem::Separator);
            }
            items.push(MenuItem::action(
                SETTINGS,
                strings::text().keyboard_settings,
            ));
            let owner = main_window();
            with_app("abrir selector de teclado", |app| {
                app.menu_open = true;
                app.suspend_companion();
                Ok(())
            });
            let chosen = menu::show(
                &gfx,
                owner,
                &items,
                anchor,
                look,
                MenuStyle::Mac,
                Placement::Below,
            );
            with_app("cerrar selector de teclado", App::after_menu);
            if chosen == Some(SETTINGS) {
                submit(ShellAction::Open {
                    id: "ms-settings:regionlanguage".into(),
                });
            } else if let (Some(context), Some(layout)) = (
                context,
                chosen
                    .and_then(|command| command.checked_sub(1))
                    .and_then(|index| layouts.get(index as usize)),
            ) && let Err(error) = context.request(layout.handle)
            {
                muelle_shell::log::line(&format!("cambiar teclado: {error}"));
                shell_work::notify_not_started();
            }
            menu_bar_refresh();
        }
        Outside::EndTask(target) => {
            // Captured kernel handles are Send; no HWND or PID is resolved
            // again after the menu. Never wait on an unresponsive UI thread.
            let started = thread::Builder::new()
                .name("muelle-end-task".into())
                .spawn(move || {
                    if let Err(error) = target.terminate() {
                        muelle_shell::log::line(&format!("finalizar tarea: {error}"));
                        shell_work::notify_end_task_failed();
                    }
                });
            if started.is_err() {
                shell_work::notify_end_task_failed();
            }
        }
        Outside::Menu(request) => {
            let owner = HWND(MAIN_WINDOW.load(Ordering::Relaxed) as *mut _);
            with_app("abrir menú", |app| {
                app.menu_open = true;
                app.render()
            });
            let chosen = menu::show(
                &request.gfx,
                owner,
                &request.items,
                request.anchor,
                request.look,
                request.style,
                request.placement,
            );
            with_app("menú cerrado", App::after_menu);
            if let Some(command) = chosen {
                with_app_then("orden del menú", |app| {
                    app.on_command(request.target, command)
                });
            }
        }
        Outside::AskCaffeine(anchor) => super::caffeine::ask(anchor),
        Outside::ChangeIcon(ids) => {
            let mut owner = main_window();
            // Like a menu: the dock stays out while the dialogs are open, and
            // so does the start menu, if it was asked for there.
            with_app("elegir icono", |app| {
                app.menu_open = true;
                owner = app.start_window().unwrap_or(owner);
                app.render()
            });
            let t = strings::text();
            let chosen = custom_icons::pick(
                owner.0 as isize,
                t.icon_pictures,
                t.all_files,
                crate::assets::ICON_SIZE,
            );
            with_app("icono elegido", App::after_menu);
            match chosen {
                Chosen::Cancelled => {}
                Chosen::Unreadable => shell_work::notify_icon_unreadable(),
                Chosen::Icon(icon) => with_app("cambiar icono", |app| {
                    app.change_icon(&ids, &icon);
                    app.renew_start_panel()
                }),
            }
        }
        Outside::MoveToScreen { hwnd, at } => {
            // Moving waits for the window's app to answer: never on the UI
            // thread, where a hung app would freeze the dock.
            let started = thread::Builder::new()
                .name("muelle-move-window".into())
                .spawn(move || {
                    if let Err(error) = window_move::bring_to_screen_at(hwnd, at) {
                        muelle_shell::log::line(&format!("mover ventana: {error}"));
                    }
                });
            if let Err(error) = started {
                muelle_shell::log::line(&format!("mover ventana: {error}"));
            }
        }
        Outside::FolderMenu {
            folder,
            anchor,
            placement,
            dark,
        } => {
            with_app("abrir carpeta de accesos directos", |app| {
                app.menu_open = true;
                app.render()
            });
            let chosen = folder_menu::show(main_window(), &folder, anchor, dark, placement);
            with_app("menú cerrado", App::after_menu);
            if let Some(path) = chosen {
                submit(ShellAction::Open { id: path });
            }
        }
    }
}

impl App {
    /// The shortcuts folder's menu, above its icon. The label hides while
    /// the menu is open, as for the context menu.
    pub(super) fn folder_menu(&mut self, folder: String) -> Result<Option<Outside>> {
        let Some(anchor) = self.hovered.and_then(|index| self.anchor_beside(index)) else {
            return Ok(None);
        };
        let placement = self
            .stage
            .as_ref()
            .map_or(Placement::Above, Stage::menu_placement);
        self.close_preview();
        self.close_group_view();
        self.hovered = None;
        self.hovering = false;
        self.render()?;
        Ok(Some(Outside::FolderMenu {
            folder,
            anchor,
            placement,
            dark: !crate::appearance::light(),
        }))
    }

    /// Where a menu for the icon at `index` opens: just off it, on the side
    /// away from the screen edge (see `Stage::menu_placement`).
    pub(super) fn anchor_beside(&self, index: usize) -> Option<POINT> {
        let stage = self.stage.as_ref()?;
        let state = magnify(
            &stage.layout,
            self.focus.value,
            self.amount.value,
            &stage.magnifier,
        );
        let rect = state.rects.get(index)?;
        let gap = (stage.gap / 2.0).round() as i32;
        Some(stage.beside(*rect, gap))
    }

    /// Middle click on an app opens another window of it, as on the Windows
    /// taskbar.
    pub(super) fn on_middle_click(&mut self) -> Result<Option<Outside>> {
        self.close_preview();
        self.close_group_view();
        if self.pointer_at_click()?.is_none() {
            return Ok(None);
        }
        let Some(entry) = self.hovered.and_then(|index| self.entries.get(index)) else {
            return Ok(None);
        };
        if entry.role == Role::Window {
            if let Some(id) = &entry.id
                && let Some(hwnd) = window_of(id)
            {
                muelle_shell::tracker::request_close_window(hwnd);
            }
            return Ok(None);
        }
        let (Some(id), Role::App) = (entry.id.clone(), entry.role) else {
            return Ok(None);
        };
        self.start_bounce(id.clone(), None);
        Ok(Some(Outside::Open(id)))
    }

    /// Right-click prepares the menu for the item under the cursor, or the dock
    /// menu when over empty space or a divider.
    pub(super) fn on_right_click(&mut self) -> Result<Option<Outside>> {
        if self.menu_open {
            return Ok(None);
        }
        self.close_preview();
        self.close_group_view();
        if self.pointer_at_click()?.is_none() {
            return Ok(None);
        }
        // On the Show Desktop button, and on what it slid out: the apps open
        // on the other displays come out, or go back in.
        let on_drawer = self
            .hovered
            .and_then(|index| self.entries.get(index))
            .is_some_and(|entry| entry.role == Role::Away);
        let mut nothing_elsewhere = false;
        if self.on_button || on_drawer {
            if self.toggle_drawer()? {
                return Ok(None);
            }
            // The dock's own menu, saying so, unless there is no other display.
            nothing_elsewhere = muelle_shell::system::monitor_rects().len() > 1;
        }
        let Some(stage) = &self.stage else {
            return Ok(None);
        };
        let state = magnify(
            &stage.layout,
            self.focus.value,
            self.amount.value,
            &stage.magnifier,
        );
        let target_entry = self.hovered.and_then(|index| {
            let entry = self.entries.get(index)?;
            Some((entry.id.clone()?, entry.role, *state.rects.get(index)?))
        });
        let gap = (stage.gap / 2.0).round() as i32;
        let stage_placement = stage.menu_placement();

        let (target, items, anchor) = match target_entry {
            Some((id, role, rect)) => {
                let windows = self.windows_of(&id);
                let anchor = stage.beside(rect, gap);
                let (items, end_task, jump) = self.entry_menu(&id, role, &windows);
                (
                    MenuTarget::Entry {
                        id,
                        role,
                        windows,
                        end_task,
                        jump,
                    },
                    items,
                    anchor,
                )
            }
            None => {
                let anchor = stage.beside(
                    Rect {
                        x: self.cursor,
                        y: 0.0,
                        width: 0.0,
                        height: stage.layout.height,
                    },
                    gap,
                );
                let hiding = if self.config.hides_automatically() {
                    text().turn_hiding_off
                } else {
                    text().turn_hiding_on
                };
                let mut items = Vec::new();
                if nothing_elsewhere {
                    items.push(MenuItem::Header(text().nothing_elsewhere.to_owned()));
                    items.push(MenuItem::Separator);
                }
                items.extend([
                    MenuItem::signed(CMD_TOGGLE_HIDING, hiding, Sign::Hiding),
                    MenuItem::signed(CMD_SHOW_DESKTOP, text().show_desktop, Sign::Desktop),
                    MenuItem::Separator,
                    MenuItem::signed(CMD_TASK_MANAGER, text().task_manager, Sign::Tasks),
                    MenuItem::signed(CMD_TASKBAR_SETTINGS, text().taskbar_settings, Sign::Sliders),
                    MenuItem::Separator,
                    MenuItem::signed(CMD_SETTINGS, text().settings, Sign::Gear),
                    MenuItem::Separator,
                    MenuItem::signed(CMD_QUIT_DOCK, text().quit_dock, Sign::Power),
                ]);
                (MenuTarget::Dock, items, anchor)
            }
        };

        Ok(Some(Outside::Menu(MenuRequest {
            gfx: self.gfx.clone(),
            target,
            items,
            anchor,
            style: MenuStyle::Phone,
            placement: stage_placement,
            look: crate::appearance::current(),
        })))
    }

    /// The menu of a dock item, the app's prepared End Task and what its jump
    /// list entries open (see `CMD_JUMP`).
    pub(super) fn entry_menu(
        &self,
        id: &str,
        role: Role,
        windows: &[isize],
    ) -> (
        Vec<MenuItem>,
        Option<PreparedEndTask>,
        Vec<jumplist::Target>,
    ) {
        let is_file = !id.starts_with("shell:") && !id.starts_with("::");
        let t = text();
        let mut items = Vec::new();
        let mut jump = Vec::new();
        let end_task = if role == Role::App && id != explorer_id() {
            PreparedEndTask::capture(id, windows, &self.windows)
        } else {
            None
        };
        match role {
            Role::App => {
                // The app's jump list first, as on the taskbar.
                let groups = if self.config.jump_lists {
                    self.jump_list(id, windows)
                } else {
                    Vec::new()
                };
                for group in groups {
                    items.push(MenuItem::Header(match group.section {
                        jumplist::Section::Pinned => t.jump_pinned.to_owned(),
                        jumplist::Section::Frequent => t.jump_frequent.to_owned(),
                        jumplist::Section::Recent => t.jump_recent.to_owned(),
                        jumplist::Section::Tasks => t.jump_tasks.to_owned(),
                        jumplist::Section::Custom(name) => shorten(&name, MENU_TITLE_CHARS),
                    }));
                    for entry in group.entries {
                        match entry {
                            jumplist::Entry::Item {
                                label,
                                target,
                                icon,
                            } => {
                                items.push(MenuItem::Action {
                                    command: CMD_JUMP + jump.len() as u32,
                                    label: shorten(&label, MENU_TITLE_CHARS).replace('&', "&&"),
                                    checked: false,
                                    enabled: true,
                                    icon: icon.map(Picture::Image),
                                });
                                jump.push(target);
                            }
                            jumplist::Entry::Separator => items.push(MenuItem::Separator),
                        }
                    }
                }
                if !items.is_empty() {
                    items.push(MenuItem::Separator);
                }
                let jump_rows = items.len();
                for (index, &hwnd) in windows.iter().take(MENU_WINDOWS).enumerate() {
                    let title = tracker::title(hwnd);
                    if !title.is_empty() {
                        items.push(MenuItem::signed(
                            CMD_WINDOW + index as u32,
                            shorten(&title, MENU_TITLE_CHARS).replace('&', "&&"),
                            Sign::Window,
                        ));
                    }
                }
                if items.len() > jump_rows {
                    items.push(MenuItem::Separator);
                }
                items.push(if windows.is_empty() {
                    MenuItem::signed(CMD_OPEN, t.open, Sign::Open)
                } else {
                    MenuItem::signed(CMD_OPEN, t.new_window, Sign::NewWindow)
                });
                items.push(MenuItem::Action {
                    command: CMD_TOGGLE_PIN,
                    label: t.keep_in_dock.into(),
                    checked: self.roster.is_pinned(id),
                    enabled: true,
                    icon: Some(Picture::Sign(Sign::Pin)),
                });
                // A recent app can be dismissed while recent apps stay on.
                if windows.is_empty() && self.roster.recent().iter().any(|recent| recent == id) {
                    items.push(MenuItem::signed(
                        CMD_FORGET_RECENT,
                        t.remove_from_dock,
                        Sign::Remove,
                    ));
                }
                if is_file {
                    items.push(MenuItem::signed(
                        CMD_RUN_AS_ADMIN,
                        t.run_as_admin,
                        Sign::Shield,
                    ));
                    items.push(MenuItem::signed(
                        CMD_REVEAL,
                        t.show_in_explorer,
                        Sign::Folder,
                    ));
                }
                items.push(MenuItem::signed(
                    CMD_CHANGE_ICON,
                    t.change_icon,
                    Sign::Picture,
                ));
                if self.config.custom_icons.contains_key(id) {
                    items.push(MenuItem::signed(
                        CMD_RESTORE_ICON,
                        t.restore_icon,
                        Sign::Undo,
                    ));
                }
                if !windows.is_empty() {
                    items.push(MenuItem::Separator);
                    items.push(MenuItem::signed(CMD_QUIT_APP, t.quit_app, Sign::Quit));
                    if id != explorer_id() {
                        items.push(MenuItem::Action {
                            command: CMD_END_TASK,
                            label: t.end_task.into(),
                            checked: false,
                            enabled: end_task.is_some(),
                            icon: Some(Picture::Sign(Sign::Stop)),
                        });
                    }
                }
            }
            Role::Group => {
                items.push(MenuItem::signed(CMD_OPEN, t.open, Sign::Open));
                items.push(MenuItem::Separator);
                items.push(MenuItem::signed(CMD_UNGROUP, t.ungroup, Sign::Apart));
            }
            Role::Start => items.push(MenuItem::signed(CMD_OPEN, t.open, Sign::Open)),
            // A right-click there puts the drawer away instead.
            Role::Away => {}
            Role::Window => {
                items.push(MenuItem::signed(CMD_OPEN, t.open, Sign::Open));
                items.push(MenuItem::Separator);
                items.push(MenuItem::signed(
                    CMD_CLOSE_WINDOW,
                    t.close_window,
                    Sign::CloseWindow,
                ));
            }
            Role::Folder => {
                items.push(MenuItem::signed(CMD_OPEN, t.open, Sign::Open));
                items.push(MenuItem::signed(
                    CMD_REVEAL,
                    t.show_in_explorer,
                    Sign::Folder,
                ));
            }
            // The folder is chosen in Settings, so changing it opens them.
            Role::Shortcuts => {
                items.push(MenuItem::signed(CMD_OPEN, t.open, Sign::Open));
                items.push(MenuItem::signed(
                    CMD_SETTINGS,
                    t.change_folder,
                    Sign::Folder,
                ));
                items.push(MenuItem::Separator);
                items.push(MenuItem::signed(
                    CMD_REMOVE_FOLDER,
                    t.remove_from_dock,
                    Sign::Remove,
                ));
            }
            Role::Trash => {
                items.push(MenuItem::signed(CMD_OPEN, t.open, Sign::Open));
                items.push(MenuItem::Separator);
                items.push(MenuItem::Action {
                    command: CMD_EMPTY_BIN,
                    label: t.empty_bin.into(),
                    checked: false,
                    enabled: self.bin_full,
                    icon: Some(Picture::Sign(Sign::Bin)),
                });
            }
        }
        if fixed_item_preference(role).is_some() {
            items.push(MenuItem::Separator);
            items.push(MenuItem::signed(
                CMD_HIDE_FIXED,
                t.remove_from_dock,
                Sign::Remove,
            ));
        }
        (items, end_task, jump)
    }

    /// Pins an app to the dock, or takes it out.
    pub(super) fn toggle_pin(&mut self, id: String) -> Result<Option<Outside>> {
        // Unpinning here also unpins on the Windows taskbar, as there is
        // only one taskbar for the user. Pinning cannot go the other way.
        let on_taskbar = self
            .config
            .taskbar_pins
            .as_ref()
            .is_some_and(|pins| pins.contains(&id));
        let unpinning = self.roster.is_pinned(&id);
        if unpinning {
            self.roster.unpin(&id);
            pins::forget_shortcut(&id);
        } else {
            self.roster.pin(&id);
        }
        save_settings(&self.roster, &self.config);
        self.refresh()?;
        Ok((unpinning && on_taskbar).then_some(Outside::UnpinFromTaskbar(id)))
    }

    pub(super) fn on_command(
        &mut self,
        target: MenuTarget,
        command: u32,
    ) -> Result<Option<Outside>> {
        if matches!(&target, MenuTarget::Weather) {
            return self.weather_command(command);
        }
        if matches!(&target, MenuTarget::Clock) {
            return self.clock_command(command);
        }
        if let MenuTarget::Tray { icon, at, ways } = target {
            self.app_tray_command(icon, at, &ways, command);
            return Ok(None);
        }
        if matches!(&target, MenuTarget::StartPower) {
            self.start_power_command(command);
            return Ok(None);
        }
        if let MenuTarget::StartApp(id) = &target {
            return self.start_app_command(id, command);
        }
        if let MenuTarget::StartFile(path) = target {
            return Ok(self.start_file_command(path, command));
        }
        if let MenuTarget::Caffeine(anchor) = target {
            return self.caffeine_command(command, anchor);
        }
        if let MenuTarget::Preview { hwnd, at } = target {
            // Resolve against the current tracker snapshot: the window may
            // have closed while the menu was open.
            let open = self.windows.iter().any(|window| window.hwnd == hwnd);
            return Ok((command == CMD_MOVE_TO_SCREEN && open)
                .then_some(Outside::MoveToScreen { hwnd, at }));
        }
        let MenuTarget::Entry {
            id,
            role,
            windows,
            end_task,
            jump,
        } = target
        else {
            return match command {
                CMD_QUIT_DOCK => Ok(Some(Outside::QuitDock)),
                CMD_TOGGLE_HIDING => self.toggle_hiding().map(|()| None),
                CMD_SHOW_DESKTOP => Ok(Some(Outside::ShowDesktop)),
                CMD_TASK_MANAGER => Ok(Some(Outside::Open("taskmgr.exe".into()))),
                CMD_TASKBAR_SETTINGS => Ok(Some(Outside::Open("ms-settings:taskbar".into()))),
                CMD_SETTINGS => Ok(Some(Outside::OpenSettings)),
                _ => Ok(None),
            };
        };
        Ok(match command {
            CMD_OPEN if role == Role::Group => {
                self.open_group_view(&id)?;
                None
            }
            // The group's apps go back to the dock, in its place.
            CMD_UNGROUP => {
                self.close_group_view();
                self.roster.dissolve(&id);
                save_settings(&self.roster, &self.config);
                self.refresh()?;
                None
            }
            CMD_OPEN if role == Role::Start => self.toggle_start()?,
            CMD_OPEN if role == Role::Window => {
                window_of(&id).and_then(|hwnd| self.activating(vec![hwnd]))
            }
            CMD_CLOSE_WINDOW => {
                launcher::close(&window_of(&id).into_iter().collect::<Vec<_>>());
                None
            }
            CMD_SETTINGS => Some(Outside::OpenSettings),
            CMD_HIDE_FIXED => {
                let saved = hide_fixed_item(&muelle_config::default_path(), role)?;
                self.config.show_start = saved.show_start;
                self.config.show_downloads = saved.show_downloads;
                self.config.show_trash = saved.show_trash;
                self.refresh()?;
                None
            }
            CMD_FORGET_RECENT => {
                if self.roster.forget_recent(&id) {
                    save_settings(&self.roster, &self.config);
                    self.refresh()?;
                }
                None
            }
            CMD_REMOVE_FOLDER => {
                if let Err(error) = forget_shortcuts_folder(&self.config) {
                    eprintln!("muelle: {error}");
                }
                self.config.shortcuts_folder = None;
                self.refresh()?;
                None
            }
            CMD_OPEN => {
                if role == Role::App {
                    self.start_bounce(id.clone(), None);
                }
                Some(Outside::Open(id))
            }
            // It has a switch of its own in Settings.
            CMD_TOGGLE_PIN if id == explorer_id() => {
                self.set_explorer_pin(!self.roster.is_pinned(&id))?;
                None
            }
            CMD_TOGGLE_PIN => self.toggle_pin(id)?,
            CMD_RUN_AS_ADMIN => Some(Outside::OpenAsAdmin(id)),
            CMD_CHANGE_ICON => Some(Outside::ChangeIcon(self.icon_ids_of(id))),
            CMD_RESTORE_ICON => {
                self.restore_icon(&self.icon_ids_of(id));
                None
            }
            CMD_REVEAL => Some(Outside::Reveal(id)),
            CMD_QUIT_APP => {
                launcher::close(&windows);
                None
            }
            CMD_END_TASK => end_task.map(Outside::EndTask),
            CMD_EMPTY_BIN => Some(Outside::EmptyBin),
            command if command >= CMD_JUMP => {
                let target = jump.into_iter().nth((command - CMD_JUMP) as usize);
                target.map(|target| {
                    self.start_bounce(id.clone(), None);
                    Outside::OpenJump {
                        target,
                        program: id,
                    }
                })
            }
            window => {
                let index = window.checked_sub(CMD_WINDOW).map(|index| index as usize);
                index
                    .and_then(|index| windows.get(index))
                    .and_then(|&hwnd| self.activating(vec![hwnd]))
            }
        })
    }
}
