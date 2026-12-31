//! DPI/theme-aware icon and label cache; bounded shell asset delivery; the
//! icons the user chose for apps.

use std::{
    collections::BTreeMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use muelle_core::frame::DockEdge;
use muelle_shell::{custom_icons, icons::IconImage, recycle_bin, tracker};

use crate::{assets::fallback_name, shell_work, strings::text};

use super::{
    App, Asset, GROUP_LABEL_CHARS, Role, START_ID, WINDOW_TITLE_CHARS, away_app, away_id,
    preferences::explorer_id, shorten, window_of,
};

impl App {
    /// `wanted` is the pixel side icons are drawn at: their magnified size.
    pub(super) fn prepare_assets(
        &mut self,
        wanted: u32,
        scale: f32,
        look: crate::appearance::Look,
        edge: DockEdge,
    ) {
        let light = look.light;
        if self.assets_for != Some((scale, look, wanted, edge)) {
            self.assets.clear();
            self.remove_label = None;
            self.placeholder = None;
            self.assets_for = Some((scale, look, wanted, edge));
        }
        if self.remove_label.is_none() {
            self.remove_label = self.gfx.label_brush(text().remove, scale, light, edge).ok();
        }
        if self.placeholder.is_none() {
            self.placeholder = self.gfx.placeholder_brush(wanted, light).ok();
        }
        for entry in &self.entries {
            let Some(id) = entry.id.as_ref() else {
                continue;
            };
            if entry.role == Role::Group {
                if self
                    .assets
                    .get(id)
                    .is_some_and(|asset| asset.drawn_for == entry.members)
                {
                    continue;
                }
                // Every app is asked for, not only the four on the tile: the
                // unfolded group shows them all.
                for member in &entry.members {
                    let _ = self.icons.get(member, "");
                }
                let images: Vec<Option<&IconImage>> = entry
                    .members
                    .iter()
                    .take(4)
                    .map(|member| self.icons.peek(member, "").map(|visual| &visual.icon))
                    .collect();
                let icon = self
                    .gfx
                    .group_brush(
                        wanted,
                        &images,
                        entry.members.len(),
                        crate::scene::Theme::new(look).group_style(),
                    )
                    .inspect_err(|error| eprintln!("muelle: icono del grupo `{id}`: {error:#}"))
                    .ok()
                    .or_else(|| self.placeholder.clone());
                let names: Vec<String> = entry
                    .members
                    .iter()
                    .map(|member| {
                        self.icons
                            .peek(member, "")
                            .map_or_else(|| fallback_name(member), |visual| visual.name.clone())
                    })
                    .collect();
                let label = self
                    .gfx
                    .label_brush(
                        &shorten(&names.join(", "), GROUP_LABEL_CHARS),
                        scale,
                        light,
                        edge,
                    )
                    .inspect_err(|error| eprintln!("muelle: etiqueta del grupo `{id}`: {error:#}"))
                    .ok();
                self.assets.insert(
                    id.clone(),
                    Asset {
                        icon,
                        label,
                        drawn_for: entry.members.clone(),
                    },
                );
                continue;
            }
            let variant = if id == recycle_bin::PARSING_NAME {
                if self.bin_full {
                    recycle_bin::FULL
                } else {
                    recycle_bin::EMPTY
                }
            } else {
                ""
            };
            let app = away_app(id).unwrap_or(id);
            let visual = if id == START_ID || window_of(id).is_some() {
                None
            } else {
                self.icons.get(app, variant)
            };
            if self.assets.contains_key(id) {
                continue;
            }
            if let Some(hwnd) = window_of(id) {
                let title = shorten(&tracker::title(hwnd), WINDOW_TITLE_CHARS);
                let label = self.gfx.label_brush(&title, scale, light, edge).ok();
                self.assets.insert(
                    id.clone(),
                    Asset {
                        icon: None,
                        label,
                        drawn_for: Vec::new(),
                    },
                );
                continue;
            }
            if id == START_ID {
                let icon = self.gfx.start_brush(wanted).ok();
                let label = self.gfx.label_brush(text().start, scale, light, edge).ok();
                self.assets.insert(
                    id.clone(),
                    Asset {
                        icon,
                        label,
                        drawn_for: Vec::new(),
                    },
                );
                continue;
            }
            // A missing icon should not prevent the rest of the dock from rendering.
            let icon = visual
                .and_then(|visual| {
                    let image = visual.unbadged.as_ref().unwrap_or(&visual.icon);
                    let side = wanted.min(image.width);
                    self.gfx
                        .icon_brush(image, side)
                        .inspect_err(|error| eprintln!("muelle: icono de `{id}`: {error:#}"))
                        .ok()
                })
                .or_else(|| self.placeholder.clone());
            let name = visual.map_or_else(|| fallback_name(app), |visual| visual.name.clone());
            let label = self
                .gfx
                .label_brush(&name, scale, light, edge)
                .inspect_err(|error| eprintln!("muelle: etiqueta de `{id}`: {error:#}"))
                .ok();
            self.assets.insert(
                id.clone(),
                Asset {
                    icon,
                    label,
                    drawn_for: Vec::new(),
                },
            );
        }
        let entries = &self.entries;
        self.assets
            .retain(|id, _| entries.iter().any(|entry| entry.id.as_ref() == Some(id)));
        let windows = &self.windows;
        let explorer = explorer_id();
        // The apps in groups keep their icons: their group's tile and its
        // unfolded view draw them.
        self.icons.retain(|id| {
            id == explorer
                || entries.iter().any(|entry| {
                    entry.id.as_deref() == Some(id) || entry.members.iter().any(|app| app == id)
                })
                || windows.iter().any(|window| window.app_id == id)
        });
    }

    /// Draws `icon` for the app `id` from now on, in place of its own. Muelle
    /// keeps a copy, so the app's updates and the original file do not
    /// matter. A failure is logged and told; the icon stays as it was.
    /// `ids`: all that one app is known by.
    pub(super) fn change_icon(&mut self, ids: &[String], icon: &IconImage) {
        let Some(id) = ids.first() else {
            return;
        };
        let folder = custom_icons::folder();
        let file = chosen_icon_file(id);
        let path = folder.join(&file);
        let mut chosen = self.config.custom_icons.clone();
        chosen.extend(ids.iter().map(|id| (id.clone(), file.clone())));
        let saved = fs::create_dir_all(&folder)
            .map_err(anyhow::Error::from)
            .and_then(|()| Ok(custom_icons::save(icon, &path)?))
            .and_then(|()| self.save_chosen_icons(chosen));
        if let Err(error) = saved {
            let _ = fs::remove_file(&path);
            muelle_shell::log::line(&format!("cambiar el icono de `{id}`: {error:#}"));
            shell_work::notify_not_started();
        }
    }

    /// Draws the app's own icon again.
    pub(super) fn restore_icon(&mut self, ids: &[String]) {
        let mut chosen = self.config.custom_icons.clone();
        chosen.retain(|id, _| !ids.contains(id));
        if let Err(error) = self.save_chosen_icons(chosen) {
            muelle_shell::log::line(&format!("restaurar el icono de {ids:?}: {error:#}"));
            shell_work::notify_not_started();
        }
    }

    /// Saves `chosen` as the icons chosen for apps and draws them. The dock's
    /// own list is what counts, as for pins: an older Settings may have
    /// saved the file without it. The pictures no app uses any more are
    /// deleted.
    fn save_chosen_icons(&mut self, chosen: BTreeMap<String, String>) -> Result<()> {
        let saved = muelle_config::update(&muelle_config::default_path(), |saved| {
            let mut saved = saved.unwrap_or_else(|| self.config.clone());
            saved.custom_icons = chosen;
            Ok(saved)
        })?;
        self.icons.choose_icons(&saved.custom_icons);
        forget_unused_icons(&custom_icons::folder(), &saved.custom_icons);
        self.config.custom_icons = saved.custom_icons;
        Ok(())
    }

    pub(super) fn assets_ready(&mut self) -> Result<()> {
        let loaded = self.icons.collect();
        if loaded.is_empty() {
            return Ok(());
        }
        for id in &loaded {
            self.assets.remove(id);
            self.assets.remove(&away_id(id));
            self.names.remove(id);
        }
        // A group's tile and label show its apps' icons and names.
        let groups: Vec<String> = self
            .entries
            .iter()
            .filter(|entry| entry.members.iter().any(|app| loaded.contains(app)))
            .filter_map(|entry| entry.id.clone())
            .collect();
        for id in &groups {
            self.assets.remove(id);
        }
        self.stage = None;
        self.refresh()?;
        self.update_menu_bar_app()
    }
}

/// A new file name for a picture chosen for the app `id`: never one in use,
/// so the icon loaders never read a half-written file.
fn chosen_icon_file(id: &str) -> String {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    format!("{:016x}-{now}.png", hasher.finish())
}

/// Deletes the pictures in `folder` that no app in `chosen` uses: replaced
/// and restored icons, and any left by a failed change.
fn forget_unused_icons(folder: &Path, chosen: &BTreeMap<String, String>) {
    let Ok(files) = fs::read_dir(folder) else {
        return;
    };
    for file in files.flatten() {
        let name = file.file_name();
        let picture = Path::new(&name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
        let used = chosen
            .values()
            .any(|used| name.to_str() == Some(used.as_str()));
        if picture && !used {
            let _ = fs::remove_file(file.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pictures_no_app_uses_are_deleted() -> std::io::Result<()> {
        let folder =
            std::env::temp_dir().join(format!("muelle-chosen-icons-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder)?;
        for name in ["used.png", "old.png", "notes.txt"] {
            fs::write(folder.join(name), b"x")?;
        }
        let chosen = BTreeMap::from([("app".to_owned(), "used.png".to_owned())]);
        forget_unused_icons(&folder, &chosen);
        let mut left: Vec<String> = fs::read_dir(&folder)?
            .flatten()
            .map(|file| file.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let _ = fs::remove_dir_all(&folder);
        assert_eq!(left, ["notes.txt", "used.png"]);
        Ok(())
    }

    #[test]
    fn each_chosen_picture_gets_a_png_name_without_a_path() {
        let name = chosen_icon_file(r"C:\Apps\Notes.exe");
        assert!(name.ends_with(".png"));
        assert!(!name.contains(['\\', '/', ':']));
    }
}
