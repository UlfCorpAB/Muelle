//! When the Windows key counts as pressed alone. Every key that goes through
//! the keyboard hook is told here; nothing about it is kept but that.

/// A key going down or up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    /// One of the two Windows keys.
    pub is_win: bool,
    pub down: bool,
    /// Pressed by the dock itself, for a shortcut of Windows'.
    pub ours: bool,
    /// Windows' clock, in milliseconds. It starts over every 49 days.
    pub at: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Windows gets it as it is.
    Pass,
    /// It was pressed alone: this release opens the start menu, and Windows
    /// must not take it for its own.
    Alone,
}

/// A held key repeats: the first time after a second at most, by Windows'
/// own settings, and then all the time. A press this long after the last one
/// is a new one: its release went to the lock screen.
const REPEATS_WITHIN: u32 = 1500;

#[derive(Clone, Copy, Debug)]
pub struct Lone {
    /// When it was last seen going down.
    down: Option<u32>,
    /// Another key has gone down meanwhile.
    used: bool,
}

impl Default for Lone {
    fn default() -> Self {
        Self::new()
    }
}

impl Lone {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            down: None,
            used: false,
        }
    }

    pub fn on(&mut self, stroke: Stroke) -> Verdict {
        if stroke.ours {
            return Verdict::Pass;
        }
        if !stroke.is_win {
            // Its release alone says nothing: it may have been down before.
            self.used |= stroke.down;
            return Verdict::Pass;
        }
        if stroke.down {
            let repeats = self
                .down
                .is_some_and(|before| stroke.at.wrapping_sub(before) < REPEATS_WITHIN);
            if !repeats {
                self.used = false;
            }
            self.down = Some(stroke.at);
            return Verdict::Pass;
        }
        let was_down = self.down.take().is_some();
        if was_down && !std::mem::take(&mut self.used) {
            Verdict::Alone
        } else {
            Verdict::Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `W` and `w`: the Windows key down and up. `A` and `a`: another key.
    /// Each a tenth of a second after the one before.
    fn verdicts(keys: &str) -> Vec<Verdict> {
        let mut lone = Lone::default();
        keys.chars()
            .enumerate()
            .map(|(index, key)| {
                lone.on(Stroke {
                    is_win: key.eq_ignore_ascii_case(&'w'),
                    down: key.is_ascii_uppercase(),
                    ours: false,
                    at: index as u32 * 100,
                })
            })
            .collect()
    }

    fn opens(keys: &str) -> usize {
        let verdicts = verdicts(keys);
        verdicts
            .iter()
            .filter(|one| **one == Verdict::Alone)
            .count()
    }

    #[test]
    fn it_should_open_only_when_pressed_alone() {
        assert_eq!(verdicts("Ww"), [Verdict::Pass, Verdict::Alone]);
        assert_eq!(opens("WwWw"), 2);
        // Win+E, let go of in either order, and with a second letter.
        assert_eq!(opens("WAaw"), 0);
        assert_eq!(opens("WAwa"), 0);
        assert_eq!(opens("WAaAaw"), 0);
        // And right after a shortcut it works again.
        assert_eq!(opens("WAawWw"), 1);
    }

    #[test]
    fn a_held_key_should_count_once_and_remember_the_shortcut() {
        assert_eq!(opens("WWWWw"), 1);
        assert_eq!(opens("WWAaWWw"), 0);
    }

    #[test]
    fn a_letter_let_go_of_late_should_not_spoil_it() {
        assert_eq!(opens("AWaw"), 1);
    }

    #[test]
    fn a_release_lost_to_the_lock_screen_should_not_spoil_the_next_press() {
        let mut lone = Lone::default();
        let win = |down, at| Stroke {
            is_win: true,
            down,
            ours: false,
            at,
        };
        // Win+L: neither release comes back.
        lone.on(win(true, 0));
        lone.on(Stroke {
            is_win: false,
            down: true,
            ours: false,
            at: 80,
        });
        assert_eq!(lone.on(win(true, 60_000)), Verdict::Pass);
        assert_eq!(lone.on(win(false, 60_100)), Verdict::Alone);
        // A release without a press is nobody's.
        assert_eq!(lone.on(win(false, 60_200)), Verdict::Pass);
    }

    #[test]
    fn the_docks_own_presses_should_pass() {
        let mut lone = Lone::default();
        for down in [true, false] {
            let own = Stroke {
                is_win: true,
                down,
                ours: true,
                at: 0,
            };
            assert_eq!(lone.on(own), Verdict::Pass);
        }
    }

    #[test]
    fn the_clock_starting_over_should_not_matter() {
        let mut lone = Lone::default();
        let win = |down, at| Stroke {
            is_win: true,
            down,
            ours: false,
            at,
        };
        lone.on(win(true, u32::MAX - 50));
        lone.on(win(true, 40));
        assert_eq!(lone.on(win(false, 90)), Verdict::Alone);
    }
}
