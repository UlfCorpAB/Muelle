//! The wallpaper slideshow: the gallery's wallpapers one after another. The
//! dock has the timer because Settings is closed most of the time; the
//! wallpapers themselves are in `muelle-wallpapers`.
use super::{
    App,
    desktop::{set_timer, stop_timer},
};
use muelle_config::Config;
use std::path::PathBuf;

/// The next wallpaper.
pub(super) const TIMER: usize = 35;

#[derive(Default)]
pub(super) struct State {
    /// How long each wallpaper stays, in milliseconds, while it is on.
    every: Option<u32>,
    /// What was on the desktop when the wait began.
    wallpaper: Option<PathBuf>,
}

fn wait_of(config: &Config) -> Option<u32> {
    config
        .wallpaper_slideshow
        .then(|| config.wallpaper_slideshow_minutes * 60_000)
}

impl App {
    /// Starts, stops or times the slideshow again to match the settings.
    /// Changing any other setting leaves the wait as it is.
    pub(super) fn sync_slideshow(&mut self) {
        let every = wait_of(&self.config);
        if every == self.slideshow.every {
            return;
        }
        self.slideshow.every = every;
        self.slideshow.wallpaper = muelle_wallpapers::in_use();
        match every {
            Some(every) => set_timer(TIMER, every),
            None => stop_timer(TIMER),
        }
    }

    /// Windows may have another wallpaper. One the user has just chosen stays
    /// its whole time, instead of what was left of the one before.
    pub(super) fn wallpaper_changed(&mut self) {
        let Some(every) = self.slideshow.every else {
            return;
        };
        let wallpaper = muelle_wallpapers::in_use();
        if wallpaper != self.slideshow.wallpaper {
            self.slideshow.wallpaper = wallpaper;
            set_timer(TIMER, every);
        }
    }

    /// Off this thread: it may download, and waits for every window to hear.
    pub(super) fn next_wallpaper(&self) {
        if self.slideshow.every.is_none() {
            return;
        }
        std::thread::spawn(|| {
            // The timer goes on, so a failure is tried again on its next turn.
            if let Err(error) = muelle_wallpapers::advance() {
                muelle_shell::log::line(&format!("pase de fondos: {error}"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_should_wait_as_long_as_chosen_and_only_while_on() {
        let mut config = Config::default();
        assert_eq!(wait_of(&config), None);
        config.wallpaper_slideshow = true;
        for (minutes, wait) in [
            (5, 300_000),
            (15, 900_000),
            (30, 1_800_000),
            (45, 2_700_000),
            (60, 3_600_000),
        ] {
            config.wallpaper_slideshow_minutes = minutes;
            assert_eq!(wait_of(&config), Some(wait));
        }
    }
}
