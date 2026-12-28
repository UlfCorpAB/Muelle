//! Persisted dock preferences, pinned apps and menu-bar coordination.

use std::{env, path::Path};

use anyhow::{Context, Result};
use muelle_config::{Config, DockGroup};
use muelle_core::roster::{Group, Roster};
use muelle_shell::{
    pins::{app_exists, taskbar_pins, taskbar_pins_if_readable},
    system::{monitor_at, monitor_rects, primary_monitor},
    tracker::{self, normalize_id},
};

use crate::{
    assets::fallback_name,
    menubar::{MenuBar, MenuBarWidgets},
    strings,
};

use super::{App, Role};

pub(super) fn explorer_id() -> String {
    normalize_id(&format!(
        "{}\\explorer.exe",
        env::var("WINDIR").unwrap_or_default()
    ))
}

/// Saved settings or, on first launch, the defaults with the apps pinned to
/// the Windows taskbar.
pub(super) fn load_config() -> Config {
    let path = muelle_config::default_path();
    match muelle_config::load(&path) {
        Ok(Some(config)) => adopt_main_programs(config),
        Ok(None) => {
            let pins = taskbar_pins();
            let config = Config {
                pinned: pins.clone(),
                taskbar_pins: Some(pins),
                ..Config::default()
            };
            match muelle_config::update(&path, |saved| Ok(saved.unwrap_or_else(|| config.clone())))
            {
                Ok(saved) => saved,
                Err(error) => {
                    eprintln!("muelle: {error}");
                    config
                }
            }
        }
        Err(error) => {
            // Do not overwrite it; the user may want to repair the file.
            eprintln!("muelle: {error}; se usan los valores por defecto");
            Config::default()
        }
    }
}

/// Apply only Explorer's built-in pin, preserving the order of all other apps.
pub(super) fn apply_explorer_pin(roster: &mut Roster, pinned: bool) {
    let explorer = explorer_id();
    if pinned {
        let before = roster.pinned().iter().find(|id| **id != explorer).cloned();
        roster.pin_before(&explorer, before.as_deref());
    } else {
        roster.unpin(&explorer);
        roster.forget_recent(&explorer);
    }
}

/// Moves what was saved for a helper process (`tracker::main_program`) to the
/// program it belongs to: older versions pinned Steam's, which opens nothing.
fn adopt_main_programs(mut config: Config) -> Config {
    let adopt = |ids: &mut Vec<String>| {
        for index in (0..ids.len()).rev() {
            if let Some(program) = tracker::main_program(&ids[index]) {
                if ids.contains(&program) {
                    ids.remove(index);
                } else {
                    ids[index] = program;
                }
            }
        }
    };
    adopt(&mut config.pinned);
    adopt(&mut config.recent);
    for group in &mut config.groups {
        adopt(&mut group.apps);
    }
    if let Some(pins) = &mut config.taskbar_pins {
        adopt(pins);
    }
    let helpers: Vec<String> = config
        .custom_icons
        .keys()
        .filter(|id| tracker::main_program(id).is_some())
        .cloned()
        .collect();
    for helper in helpers {
        if let (Some(program), Some(file)) = (
            tracker::main_program(&helper),
            config.custom_icons.remove(&helper),
        ) {
            config.custom_icons.entry(program).or_insert(file);
        }
    }
    config
}

pub(super) fn roster_from(config: &Config) -> Roster {
    let explorer = explorer_id();
    let mut pinned = config.pinned.clone();
    pinned.retain(|id| *id != explorer);
    let groups = config
        .groups
        .iter()
        .map(|group| Group {
            id: group.id.clone(),
            apps: group
                .apps
                .iter()
                .filter(|id| **id != explorer)
                .cloned()
                .collect(),
        })
        .collect();
    let mut roster = Roster::new(pinned, config.recent.clone()).with_groups(groups);
    apply_explorer_pin(&mut roster, config.pin_explorer);
    roster
}

pub(super) fn save_settings(roster: &Roster, config: &Config) {
    if let Err(error) = save_dock_config(&muelle_config::default_path(), roster, config, false) {
        eprintln!("muelle: {error}");
    }
}

pub(super) fn save_dock_config(
    path: &Path,
    roster: &Roster,
    config: &Config,
    toggle_hide: bool,
) -> Result<Config> {
    let saved = muelle_config::update(path, |saved| {
        let mut saved = saved.unwrap_or_else(|| config.clone());
        saved.pinned = roster.pinned().to_vec();
        saved.groups = roster
            .groups()
            .iter()
            .map(|group| DockGroup {
                id: group.id.clone(),
                apps: group.apps.clone(),
            })
            .collect();
        saved.recent = roster.recent().to_vec();
        saved.taskbar_pins.clone_from(&config.taskbar_pins);
        saved.custom_icons.clone_from(&config.custom_icons);
        saved
            .desktop_clock_place
            .clone_from(&config.desktop_clock_place);
        if toggle_hide {
            saved.auto_hide = !saved.hides_automatically();
            saved.smart_hide = false;
        }
        Ok(saved)
    })?;
    Ok(saved)
}

/// Takes the shortcuts folder out of the dock. Only that preference changes
/// on disk: Settings owns the others and may have changed them since.
pub(super) fn forget_shortcuts_folder(config: &Config) -> Result<()> {
    muelle_config::update(&muelle_config::default_path(), |saved| {
        let mut saved = saved.unwrap_or_else(|| config.clone());
        saved.shortcuts_folder = None;
        Ok(saved)
    })?;
    Ok(())
}

pub(super) fn fixed_item_preference(role: Role) -> Option<&'static str> {
    match role {
        Role::Start => Some("showStart"),
        Role::Folder => Some("showDownloads"),
        Role::Trash => Some("showTrash"),
        _ => None,
    }
}

/// Hides only the shortcut. No folder, file or Windows pin is removed.
pub(super) fn hide_fixed_item(path: &std::path::Path, role: Role) -> Result<Config> {
    let key = fixed_item_preference(role).context("el elemento no es un acceso fijo")?;
    let patch = serde_json::Map::from_iter([(key.to_owned(), serde_json::Value::Bool(false))]);
    Ok(muelle_config::update_preferences(path, patch)?)
}

/// Keeps File Explorer in the dock, or shows it only while a window of it is
/// open. The same switch as in Settings.
fn save_explorer_pin(path: &Path, pinned: bool) -> Result<Config> {
    let patch = serde_json::Map::from_iter([("pinExplorer".to_owned(), pinned.into())]);
    Ok(muelle_config::update_preferences(path, patch)?)
}

impl App {
    pub(super) fn set_explorer_pin(&mut self, pinned: bool) -> Result<()> {
        save_explorer_pin(&muelle_config::default_path(), pinned)?;
        self.config.pin_explorer = pinned;
        apply_explorer_pin(&mut self.roster, pinned);
        save_settings(&self.roster, &self.config);
        self.refresh()
    }

    /// The settings app saved a change: read it and apply what differs.
    pub(super) fn reload_config(&mut self) -> Result<()> {
        self.close_preview();
        self.close_group_view();
        let Ok(Some(saved)) = muelle_config::load(&muelle_config::default_path()) else {
            return Ok(());
        };
        // Pinned and recent apps, the icons chosen for apps and the desktop
        // clock's place belong to the dock; the settings app only changes the
        // rest.
        let config = Config {
            pinned: self.config.pinned.clone(),
            groups: self.config.groups.clone(),
            recent: self.config.recent.clone(),
            taskbar_pins: self.config.taskbar_pins.clone(),
            custom_icons: self.config.custom_icons.clone(),
            desktop_clock_place: self.config.desktop_clock_place.clone(),
            ..saved
        };
        if config == self.config {
            return Ok(());
        }
        self.stop_mascot();
        if config.language != self.config.language {
            strings::set_language(config.language);
            // Labels are drawn text: redraw them in the new language.
            self.assets_for = None;
        }
        // The dock and the menu bar key their looks on it: `refresh` redraws both.
        crate::appearance::set(
            config.appearance,
            config.appearance_mode,
            config.transparency_percent(),
        );
        crate::appearance::set_menu_bar(config.menu_bar_appearance);
        if !config.genie {
            self.restore_transitions();
            self.snapshots.clear();
        }
        let hiding_changed = config.auto_hide != self.config.auto_hide
            || config.smart_hide != self.config.smart_hide;
        let workspaces_changed = config.show_other_workspaces != self.config.show_other_workspaces;
        let moved = config.dock_position != self.config.dock_position
            || config.dock_monitor != self.config.dock_monitor;
        apply_explorer_pin(&mut self.roster, config.pin_explorer);
        self.slide.omega = config.dock_auto_hide_speed.omega();
        // Turned always visible (or the mascot turned on with it): hello.
        let greet = config.mascot
            && config.mascot_always_visible
            && !(self.config.mascot && self.config.mascot_always_visible);
        self.config = config;
        if greet {
            self.greet_companion();
        }
        if moved {
            // A hidden dock comes out of its new edge on every display.
            self.apply_edge_settings();
        }
        // Updates may have been turned on or off, and the break reminder.
        self.schedule_update();
        self.sync_break_timer();
        self.sync_taskband();
        if workspaces_changed {
            self.sync()?;
        }
        self.sync_thumbnails();
        self.apply_menu_bar_setting();
        self.sync_desktop();
        self.sync_slideshow();
        self.update_menu_bar_app()?;
        self.control_center_settings()?;
        self.calm_windows();
        self.refresh()?;
        if hiding_changed {
            // refresh has recomputed overlap for the new policy and geometry.
            self.hide_if_unused()?;
        }
        self.sync_badge_visuals()?;
        self.render()
    }

    /// Adds the apps pinned to the Windows taskbar that the dock does not
    /// have yet, in the taskbar's order, after the dock's own pins. Nothing is
    /// removed or reordered: the dock imports them by itself only the first
    /// time it runs, and pins the user removed since then stay removed until
    /// they ask for this.
    /// Brings pins and unpins made on the Windows taskbar to the dock, as if
    /// it were the taskbar: what was pinned there is pinned here, what was
    /// unpinned there is unpinned here. Apps pinned only in the dock stay.
    /// Windows offers no way to do the reverse (pin to the taskbar).
    pub(super) fn sync_taskbar_pins(&mut self) -> Result<()> {
        let pruned = self.prune_missing_apps();
        let Some(current) = taskbar_pins_if_readable() else {
            if pruned {
                save_settings(&self.roster, &self.config);
                return self.refresh();
            }
            return Ok(());
        };
        let Some(previous) = self.config.taskbar_pins.replace(current.clone()) else {
            // First look since this feature: keep the dock as the user left it,
            // but add the Store apps pinned in Windows. Versions before 0.1.7
            // could not import them, so their absence was never a choice; on
            // Windows 10 most default pins (Store, Mail) are Store apps.
            for id in current
                .iter()
                .filter(|id| id.starts_with("shell:AppsFolder\\"))
            {
                self.roster.pin(id);
            }
            save_settings(&self.roster, &self.config);
            return self.refresh();
        };
        if previous == current {
            if pruned {
                save_settings(&self.roster, &self.config);
                return self.refresh();
            }
            return Ok(());
        }
        for id in current.iter().filter(|id| !previous.contains(id)) {
            self.roster.pin(id);
        }
        for id in previous.iter().filter(|id| !current.contains(id)) {
            self.roster.unpin(id);
        }
        apply_explorer_pin(&mut self.roster, self.config.pin_explorer);
        save_settings(&self.roster, &self.config);
        self.refresh()
    }

    /// Removes apps that were uninstalled, so no broken icon stays behind, as
    /// the Windows taskbar drops them: pinned apps (in groups too) and recent
    /// apps (issue #25). Returns whether anything changed.
    pub(super) fn prune_missing_apps(&mut self) -> bool {
        let missing: Vec<String> = self
            .roster
            .pinned_apps()
            .into_iter()
            .filter(|id| !app_exists(id))
            .collect();
        for id in &missing {
            self.roster.unpin(id);
        }
        let gone: Vec<String> = self
            .roster
            .recent()
            .iter()
            .filter(|id| !app_exists(id))
            .cloned()
            .collect();
        for id in &gone {
            self.roster.forget_recent(id);
        }
        !missing.is_empty() || !gone.is_empty()
    }

    pub(super) fn toggle_hiding(&mut self) -> Result<()> {
        let saved = save_dock_config(
            &muelle_config::default_path(),
            &self.roster,
            &self.config,
            true,
        )?;
        self.config.auto_hide = saved.auto_hide;
        self.config.smart_hide = saved.smart_hide;
        self.apply_edge_settings();
        self.refresh()?;
        self.hide_if_unused()?;
        self.update_fullscreen()
    }

    /// Hides the dock while the foreground window covers the entire screen and
    /// shows it again when it no longer does.
    /// Creates or removes the menu bar to match the settings.
    pub(super) fn apply_menu_bar_setting(&mut self) {
        let widgets = MenuBarWidgets {
            island_style: self.config.menu_bar_island_style,
            island_material: self.config.menu_bar_island_material,
            oled_notch: self.config.menu_bar_oled_notch,
            player_lyrics: self.config.player_lyrics,
            live_lyrics: self.config.menu_bar_lyrics,
            work_timer: self.config.menu_bar_timer,
            notifications: self.config.menu_bar_notifications,
            system_monitor: self.config.menu_bar_system_monitor,
        };
        if !self.config.menu_bar {
            self.drop_control_center();
            self.menubar = None;
            // Without its button there would be no way to turn it off.
            let _ = muelle_shell::caffeine::set(false);
            self.forget_work();
        } else if self.menubar.is_none() {
            self.menubar = MenuBar::create(
                &self.gfx,
                self.config.ai_usage,
                self.config.menu_bar_music,
                self.config.menu_bar_auto_hide,
                widgets,
            )
            .inspect_err(|error| eprintln!("muelle: barra superior: {error:#}"))
            .ok();
        }
        if let Some(bar) = &mut self.menubar {
            bar.set_clock_target(self.config.menu_bar_clock_target.as_deref());
            let applied = bar
                .set_auto_hide(self.config.menu_bar_auto_hide)
                .and_then(|()| bar.set_smart_hide(self.config.menu_bar_smart_hide))
                .and_then(|()| bar.set_usage_enabled(&self.gfx, self.config.ai_usage))
                .and_then(|()| bar.set_media_enabled(&self.gfx, self.config.menu_bar_music))
                .and_then(|()| bar.set_widgets(&self.gfx, widgets))
                .and_then(|()| {
                    let covered = primary_monitor()
                        .is_some_and(|monitor| tracker::foreground_is_fullscreen(monitor.screen));
                    bar.set_visible(!covered)
                })
                .and_then(|()| {
                    bar.set_accessories_enabled(&self.gfx, self.config.accessory_battery)
                });
            if let Err(error) = applied {
                eprintln!("muelle: barra superior: {error:#}");
            }
        }
        self.sync_menu_bar_displays();
        self.apply_edge_settings();
    }

    /// Copies of the menu bar on the other displays, when chosen; run again
    /// when the displays change.
    pub(super) fn sync_menu_bar_displays(&mut self) {
        let Some(bar) = &mut self.menubar else {
            return;
        };
        let primary = primary_monitor().map(|monitor| monitor.screen);
        let displays: Vec<_> = if self.config.menu_bar_all_displays {
            monitor_rects()
                .into_iter()
                .filter(|screen| Some(*screen) != primary)
                .collect()
        } else {
            Vec::new()
        };
        if let Err(error) = bar.set_displays(&self.gfx, &displays) {
            muelle_shell::log::line(&format!("barra superior en otras pantallas: {error:#}"));
        }
    }

    /// Shows the name of the app in front, as the macOS menu bar does.
    pub(super) fn update_menu_bar_app(&mut self) -> Result<()> {
        if self.menubar.is_none() {
            return Ok(());
        }
        let front = tracker::foreground_window();
        // The app it opened over is still the one in use.
        if self.is_control_center(front) {
            return Ok(());
        }
        let id = self
            .windows
            .iter()
            .find(|window| window.hwnd == front)
            .map_or_else(explorer_id, |window| window.app_id.clone());
        if !self.names.contains_key(&id) {
            let name = self
                .icons
                .get(&id, "")
                .map_or_else(|| fallback_name(&id), |visual| visual.name.clone());
            self.names.insert(id.clone(), name);
        }
        let name = self.names.get(&id).map_or("", String::as_str);
        // The display of the app in front: its name dims on the others.
        let display = self
            .windows
            .iter()
            .any(|window| window.hwnd == front)
            .then(|| tracker::visible_rect(front))
            .flatten()
            .and_then(|rect| {
                monitor_at(windows::Win32::Foundation::POINT {
                    x: rect.left + (rect.right - rect.left) / 2,
                    y: rect.top + (rect.bottom - rect.top) / 2,
                })
            })
            .map(|monitor| monitor.screen);
        match &mut self.menubar {
            Some(bar) => {
                bar.set_app_name(&self.gfx, name)?;
                bar.set_active_display(&self.gfx, display)
            }
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod dock_preferences_tests {
    use super::super::visibility::rects_overlap;
    use super::*;
    use muelle_config::DockDensity;
    use muelle_core::{
        layout::{ItemKind, Metrics, layout},
        spring::Spring,
    };
    use windows::Win32::Foundation::RECT;

    #[test]
    fn dock_menu_toggles_the_selected_mode_without_creating_combined_policies() -> Result<()> {
        for (auto_hide, smart_hide) in [(false, false), (true, false), (false, true), (true, true)]
        {
            let path = std::env::temp_dir().join(format!(
                "muelle-hide-menu-{}-{auto_hide}-{smart_hide}.json",
                std::process::id()
            ));
            let config = Config {
                auto_hide,
                smart_hide,
                icon_size: 64,
                ..Config::default()
            };
            muelle_config::save(&path, &config)?;
            let snapshot = Config::default(); // The latest saved choice wins over a stale view.
            let saved = save_dock_config(&path, &Roster::default(), &snapshot, true)?;
            assert_eq!(
                (saved.auto_hide, saved.smart_hide),
                (!(auto_hide || smart_hide), false)
            );
            assert_eq!(saved.icon_size, 64);
            let untouched = save_dock_config(&path, &Roster::default(), &snapshot, false)?;
            assert_eq!(
                (untouched.auto_hide, untouched.smart_hide),
                (saved.auto_hide, saved.smart_hide)
            );
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    #[test]
    fn a_dropped_clock_should_save_its_place_and_nothing_settings_chose() -> Result<()> {
        use muelle_config::{ClockPlace, ClockSize};
        let path =
            std::env::temp_dir().join(format!("muelle-clock-place-{}.json", std::process::id()));
        // Chosen in Settings since the dock last read the file.
        let chosen = Config {
            desktop_clock_size: ClockSize::Large,
            ..Config::default()
        };
        muelle_config::save(&path, &chosen)?;
        let place = Some(ClockPlace {
            display: Some("monitor-b".into()),
            ..ClockPlace::default()
        });
        let dock = Config {
            desktop_clock_place: place.clone(),
            ..Config::default()
        };
        let saved = save_dock_config(&path, &Roster::default(), &dock, false)?;
        std::fs::remove_file(path)?;
        assert_eq!(saved.desktop_clock_place, place);
        assert_eq!(saved.desktop_clock_size, ClockSize::Large);
        Ok(())
    }

    #[test]
    fn intelligent_hiding_requires_real_overlap_on_every_dock_edge() {
        let screen = RECT {
            left: -1600,
            top: -200,
            right: 0,
            bottom: 800,
        };
        for dock in [
            RECT {
                left: -1200,
                top: 710,
                right: -400,
                bottom: 790,
            },
            RECT {
                left: -1590,
                top: 0,
                right: -1510,
                bottom: 600,
            },
            RECT {
                left: -90,
                top: 0,
                right: -10,
                bottom: 600,
            },
        ] {
            assert!(rects_overlap(dock, screen));
            assert!(!rects_overlap(
                dock,
                RECT {
                    left: 10,
                    top: 0,
                    right: 810,
                    bottom: 700
                }
            ));
            assert!(!rects_overlap(
                dock,
                RECT {
                    left: dock.right,
                    top: dock.top,
                    right: dock.right + 10,
                    bottom: dock.bottom
                }
            ));
            assert!(!rects_overlap(
                dock,
                RECT {
                    left: dock.left + 1,
                    right: dock.left + 1,
                    top: dock.top,
                    bottom: dock.bottom
                }
            ));
        }
    }

    #[test]
    fn removing_fixed_shortcuts_preserves_folders_pins_and_other_preferences() -> Result<()> {
        struct Fixture(std::path::PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
                let _ = std::fs::remove_file(self.0.with_extension("json.lock"));
            }
        }
        let file = Fixture(env::temp_dir().join(format!(
            "muelle-fixed-shortcuts-{}.json",
            std::process::id()
        )));
        let initial = Config {
            pinned: vec!["editor".into()],
            shortcuts_folder: Some("C:\\Projects".into()),
            mascot: false,
            ..Config::default()
        };
        muelle_config::save(&file.0, &initial)?;
        let downloads = hide_fixed_item(&file.0, Role::Folder)?;
        assert!(!downloads.show_downloads);
        assert!(downloads.show_trash && downloads.show_start);
        hide_fixed_item(&file.0, Role::Trash)?;
        let saved = hide_fixed_item(&file.0, Role::Start)?;
        assert!(!saved.show_downloads && !saved.show_trash && !saved.show_start);
        assert_eq!(saved.pinned, initial.pinned);
        assert_eq!(saved.shortcuts_folder, initial.shortcuts_folder);
        assert!(!saved.mascot);
        let before = std::fs::read(&file.0)?;
        assert!(hide_fixed_item(&file.0, Role::App).is_err());
        assert_eq!(std::fs::read(&file.0)?, before);
        Ok(())
    }

    #[test]
    fn a_pinned_steam_helper_should_become_steam_and_keep_its_icon() {
        let helper = r"c:\steam\bin\cef\cef.win64\steamwebhelper.exe".to_owned();
        let steam = r"c:\steam\steam.exe".to_owned();
        let config = adopt_main_programs(Config {
            pinned: vec!["editor".into(), helper.clone(), "browser".into()],
            recent: vec![steam.clone(), "player".into()],
            custom_icons: [(helper.clone(), "chosen.png".to_owned())].into(),
            ..Config::default()
        });
        assert_eq!(config.pinned, ["editor", steam.as_str(), "browser"]);
        assert_eq!(
            config.custom_icons.get(&steam).map(String::as_str),
            Some("chosen.png")
        );
        assert!(!config.custom_icons.contains_key(&helper));
        assert_eq!(roster_from(&config).recent(), ["player"]);

        // Both pinned: one stays, with the picture chosen for Steam itself.
        let both = adopt_main_programs(Config {
            pinned: vec![steam.clone(), "editor".into(), helper.clone()],
            custom_icons: [
                (helper, "helper.png".to_owned()),
                (steam.clone(), "steam.png".to_owned()),
            ]
            .into(),
            ..Config::default()
        });
        assert_eq!(both.pinned, [steam.as_str(), "editor"]);
        assert_eq!(
            both.custom_icons.get(&steam).map(String::as_str),
            Some("steam.png")
        );
        assert_eq!(both.custom_icons.len(), 1);
        assert_eq!(adopt_main_programs(both.clone()), both);
    }

    #[test]
    fn explorer_preference_preserves_other_pins_and_follows_open_windows() {
        let explorer = explorer_id();
        let config = Config {
            pinned: vec!["editor".into(), explorer.clone(), "browser".into()],
            pin_explorer: false,
            ..Config::default()
        };
        let mut roster = roster_from(&config);
        assert_eq!(roster.pinned(), ["editor", "browser"]);
        assert!(!roster.apps().iter().any(|app| app.id == explorer));
        roster.sync(["editor", explorer.as_str()]);
        assert!(roster.is_running(&explorer) && !roster.is_pinned(&explorer));
        apply_explorer_pin(&mut roster, true);
        assert_eq!(roster.pinned(), [explorer.as_str(), "editor", "browser"]);
        apply_explorer_pin(&mut roster, false);
        assert!(roster.is_running(&explorer) && !roster.is_pinned(&explorer));
        roster.sync(["editor"]);
        apply_explorer_pin(&mut roster, false);
        assert!(!roster.apps().iter().any(|app| app.id == explorer));
        assert!(!roster.recent().contains(&explorer));
    }

    #[test]
    fn unpinning_explorer_from_its_icon_should_last_and_change_nothing_else() -> Result<()> {
        struct File(std::path::PathBuf);
        impl Drop for File {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
                let _ = std::fs::remove_file(self.0.with_extension("json.lock"));
            }
        }
        let name = format!("muelle-explorer-pin-{}.json", std::process::id());
        let file = File(env::temp_dir().join(name));
        let initial = Config {
            pinned: vec![explorer_id(), "editor".into()],
            mascot: false,
            ..Config::default()
        };
        muelle_config::save(&file.0, &initial)?;

        let mut config = save_explorer_pin(&file.0, false)?;
        assert!(!config.pin_explorer && !config.mascot);
        let mut roster = roster_from(&initial);
        apply_explorer_pin(&mut roster, false);
        // The dock starts again with what is on disk.
        save_dock_config(&file.0, &roster, &config, false)?;
        let again = muelle_config::load(&file.0)?.context("saved")?;
        assert_eq!(roster_from(&again).pinned(), ["editor"]);

        config = save_explorer_pin(&file.0, true)?;
        assert_eq!(
            roster_from(&config).pinned(),
            [explorer_id().as_str(), "editor"]
        );
        Ok(())
    }

    #[test]
    fn density_changes_dimensions_without_changing_icon_size() {
        let mut widths = Vec::new();
        for density in [
            DockDensity::Compact,
            DockDensity::Normal,
            DockDensity::Spacious,
        ] {
            let (gap, padding) = density.spacing();
            let metrics = Metrics {
                icon: 64.0,
                gap,
                padding,
                ..Metrics::DEFAULT
            };
            let result = layout(&[ItemKind::Icon; 3], &metrics);
            assert!(result.slots.iter().all(|slot| slot.rect.width == 64.0));
            widths.push(result.width);
        }
        assert!(widths.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn auto_hide_presets_keep_the_original_speed_as_default() {
        use muelle_config::DockAutoHideSpeed;
        let progress = |speed: DockAutoHideSpeed| {
            let mut spring = Spring::at(1.0, speed.omega());
            spring.target = 0.0;
            for _ in 0..12 {
                spring.step(1.0 / 120.0);
            }
            spring.value
        };
        assert!(progress(DockAutoHideSpeed::Smooth) > progress(DockAutoHideSpeed::Normal));
        assert!(progress(DockAutoHideSpeed::Normal) > progress(DockAutoHideSpeed::Fast));
        assert_eq!(DockAutoHideSpeed::default().omega(), 24.0);
    }
}
