//! The gallery's commands. Only an explicit choice changes Windows here; the
//! work itself, shared with the dock's slideshow, is in `muelle-wallpapers`.

/// Read-only snapshot; an empty/multi-monitor/slideshow result is not a gallery selection.
#[tauri::command]
pub async fn wallpaper_selection() -> Result<Option<u8>, String> {
    tauri::async_runtime::spawn_blocking(muelle_wallpapers::selection)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn apply_wallpaper(id: u8) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || muelle_wallpapers::apply(id))
        .await
        .map_err(|error| error.to_string())?
}
