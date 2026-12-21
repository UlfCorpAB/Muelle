//! Which app a media session belongs to, and which of its windows to show.
//!
//! Windows names a session's app by an `AppUserModelID`. A Store app's is its
//! own, but a desktop app's can be anything: Spotify's is its file name
//! (`Spotify.exe`), Edge's `MSEdge`, Firefox's a hash of its folder.

use crate::{
    browser_profiles::{self, Profile},
    pins,
    tracker::{self, APPS_FOLDER, TrackedWindow, is_program, normalize_id},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaSource {
    /// The app as Windows names it.
    app: String,
    /// The program behind it, for a desktop app, as window ids name it.
    program: Option<String>,
    /// What opens the app when it has no window.
    opens: Option<String>,
}

impl MediaSource {
    /// Looks up the app Windows names `app`. It asks the shell or lists the
    /// processes, so not for the dock's thread.
    ///
    /// Requires COM to be initialized on the calling thread.
    #[must_use]
    pub fn resolve(app: &str) -> Self {
        let program = if app.contains('!') {
            None // A Store app: its windows carry this same name.
        } else if !is_program(app) {
            pins::registered_program(app)
        } else if app.contains('\\') {
            Some(normalize_id(app))
        } else {
            tracker::running_program(app)
        };
        let opens = program.clone().or_else(|| {
            let id = format!("{APPS_FOLDER}{app}");
            (!app.is_empty() && !is_program(app) && pins::app_exists(&id)).then_some(id)
        });
        Self {
            app: app.to_owned(),
            program,
            opens,
        }
    }

    /// Whether Windows said which app it is.
    #[must_use]
    pub fn is_known(&self) -> bool {
        !self.app.is_empty()
    }

    /// Spotify's own app, desktop or Store, whose artists have pages there.
    #[must_use]
    pub fn is_spotify(&self) -> bool {
        let app = self.app.to_ascii_lowercase();
        app == "spotify.exe"
            || app.starts_with("spotifyab.spotifymusic_")
            || self
                .program
                .as_deref()
                .is_some_and(|program| program.ends_with("\\spotify.exe"))
    }

    /// The app's identifier to open it with, if there is a way to.
    #[must_use]
    pub fn opens(&self) -> Option<&str> {
        self.opens.as_deref()
    }

    /// The app's windows to bring to the front, among `windows` (front to
    /// back): the one that names `song` in its title, as browsers do with the
    /// tab in view, or else all of them.
    #[must_use]
    pub fn windows(&self, windows: &[TrackedWindow], song: &str) -> Vec<isize> {
        self.pick(windows, song, tracker::title)
    }

    fn pick(
        &self,
        windows: &[TrackedWindow],
        song: &str,
        title: impl Fn(isize) -> String,
    ) -> Vec<isize> {
        let mut own: Vec<(u8, isize)> = windows
            .iter()
            .filter_map(|window| Some((self.distance(&window.app_id)?, window.hwnd)))
            .collect();
        own.sort_by_key(|(distance, _)| *distance); // Stable: still front to back.
        let song = song.trim();
        if !song.is_empty()
            && let Some((_, hwnd)) = own.iter().find(|(_, hwnd)| title(*hwnd).contains(song))
        {
            return vec![*hwnd];
        }
        let nearest = own.first().map(|(distance, _)| *distance);
        own.into_iter()
            .filter(|(distance, _)| Some(*distance) == nearest)
            .map(|(_, hwnd)| hwnd)
            .collect()
    }

    /// How surely a window of the app `id` is this source's: 0 the very same
    /// app, 1 the same program (another browser profile), 2 its private
    /// windows (Firefox: `<app>;PrivateBrowsingAUMID`). `None` if it is not.
    fn distance(&self, id: &str) -> Option<u8> {
        if !self.is_known() {
            return None;
        }
        let profile = Profile::parse(id);
        let app = profile
            .as_ref()
            .map(Profile::aumid)
            .or_else(|| id.strip_prefix(APPS_FOLDER));
        if app.is_some_and(|app| app.eq_ignore_ascii_case(&self.app)) {
            return Some(0);
        }
        let program = browser_profiles::program(id).map(|program| normalize_id(&program));
        if self.program.is_some()
            && self.program.as_deref() == Some(program.as_deref().unwrap_or(id))
        {
            return Some(1);
        }
        app.and_then(|app| app.split_once(';'))
            .is_some_and(|(app, _)| app.eq_ignore_ascii_case(&self.app))
            .then_some(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREFOX: &str = r"c:\program files\firefox\firefox.exe";

    fn window(hwnd: isize, app_id: &str) -> TrackedWindow {
        TrackedWindow {
            hwnd,
            app_id: app_id.into(),
            minimized: false,
        }
    }

    fn source(app: &str, program: Option<&str>) -> MediaSource {
        MediaSource {
            app: app.into(),
            program: program.map(str::to_owned),
            opens: None,
        }
    }

    #[test]
    fn a_player_is_found_by_its_program_or_by_its_store_identity() {
        let windows = [
            window(1, FIREFOX),
            window(2, r"c:\users\me\spotify\spotify.exe"),
            window(3, r"shell:AppsFolder\SpotifyAB.SpotifyMusic_x!Spotify"),
        ];
        let untitled = |_| String::new();
        let desktop = source("Spotify.exe", Some(r"c:\users\me\spotify\spotify.exe"));
        assert_eq!(desktop.pick(&windows, "Song", untitled), [2]);
        let store = source("SpotifyAB.SpotifyMusic_x!Spotify", None);
        assert_eq!(store.pick(&windows, "Song", untitled), [3]);
        // Unknown, or with no window: nothing is brought to the front.
        assert!(source("", None).pick(&windows, "Song", untitled).is_empty());
        assert!(
            source("Other.exe", None)
                .pick(&windows, "Song", untitled)
                .is_empty()
        );
    }

    #[test]
    fn spotify_is_told_apart_from_other_players() {
        assert!(source("Spotify.exe", None).is_spotify());
        assert!(source("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", None).is_spotify());
        assert!(source("A1B2", Some(r"c:\users\me\spotify\spotify.exe")).is_spotify());
        assert!(!source("6F193CCC56814779", Some(FIREFOX)).is_spotify());
        assert!(!source("NotSpotify.exe", None).is_spotify());
    }

    #[test]
    fn a_browser_shows_the_window_with_the_song_or_else_its_usual_ones() {
        let windows = [
            window(1, r"shell:AppsFolder\308046B0AF4A39CB;PrivateBrowsingAUMID"),
            window(2, FIREFOX),
            window(3, r"c:\windows\notepad.exe"),
            window(4, FIREFOX),
        ];
        let title = |hwnd| match hwnd {
            2 => "News — Firefox".to_owned(),
            3 => "My Song.txt - Notepad".to_owned(),
            4 => "(2) My Song - YouTube — Firefox".to_owned(),
            _ => "Private".to_owned(),
        };
        let firefox = source("308046B0AF4A39CB", Some(FIREFOX));
        assert_eq!(firefox.pick(&windows, "My Song", title), [4]);
        assert_eq!(firefox.pick(&windows, "Another", title), [2, 4]);
        assert_eq!(firefox.pick(&windows, " ", title), [2, 4]);
        // Playing with only private windows open.
        assert_eq!(firefox.pick(&windows[..1], "Another", title), [1]);
    }

    /// Set `MUELLE_MEDIA_SOURCES` (separated by `|`) to try other names.
    #[test]
    #[ignore = "Asks the shell and lists this PC's processes and windows"]
    fn native_media_sources_resolve_to_programs() -> windows::core::Result<()> {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: This test thread, for as long as it lives.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        let windows = tracker::WindowTracker::default().list();
        let names = std::env::var("MUELLE_MEDIA_SOURCES").unwrap_or_else(|_| "MSEdge".into());
        for name in names.split('|') {
            let source = MediaSource::resolve(name);
            println!(
                "{source:?}: {} windows",
                source.pick(&windows, "", |_| String::new()).len()
            );
            assert!(source.opens().is_some(), "{name}");
        }
        Ok(())
    }
}
