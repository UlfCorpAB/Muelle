//! What the panel shows below Session Desk: four switches, the work timer,
//! sound and brightness. No Windows here.
use muelle_core::work_timer::{State, WorkTimer};
use muelle_shell::{app_volumes::AppSound, audio_outputs::Output, icons::IconImage};
use std::{rc::Rc, time::Instant};

/// What can be clicked or dragged. The numbers count the rows in view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Dark,
    Lyrics,
    Clock,
    Night,
    /// The timer itself: starts it, or stops it.
    Ring,
    Less,
    More,
    Start,
    Mute,
    Volume,
    /// Unfolds where sound can play.
    Outputs,
    Output(usize),
    /// Unfolds how loud each app is.
    Apps,
    AppMute(usize),
    AppVolume(usize),
    Brightness,
}

impl Control {
    /// Whether it is dragged, and follows the wheel.
    pub fn is_slider(self) -> bool {
        matches!(self, Self::Volume | Self::AppVolume(_) | Self::Brightness)
    }

    /// The slider that the wheel moves with the pointer on it.
    pub fn slider(self) -> Option<Self> {
        match self {
            Self::Mute => Some(Self::Volume),
            Self::AppMute(row) => Some(Self::AppVolume(row)),
            _ => self.is_slider().then_some(self),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Timer {
    /// Minutes, to be changed or started.
    Set(u32),
    Under {
        left: String,
        /// Of the whole time, 1 to 0.
        part: f32,
        paused: bool,
        /// The card it is for, if any.
        about: Option<String>,
    },
    /// Time's up, and nobody has seen it yet.
    Over,
}

impl Timer {
    pub fn of(timer: &WorkTimer, now: Instant, about: Option<String>) -> Self {
        match (timer.state(), timer.shown(now)) {
            (State::Idle, _) | (_, None) if timer.state() != State::Over => {
                Self::Set(timer.minutes())
            }
            (state, Some(left)) => Self::Under {
                left,
                part: timer.part_left(now).unwrap_or_default(),
                paused: matches!(state, State::Paused { .. }),
                about,
            },
            _ => Self::Over,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub sound: AppSound,
    pub icon: Option<Rc<IconImage>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Controls {
    pub dark: bool,
    pub lyrics: bool,
    pub clock: bool,
    pub night: bool,
    pub timer: Timer,
    /// How loud, 0 to 100, and whether it is muted; nothing without speakers.
    pub volume: Option<(u8, bool)>,
    pub headphones: bool,
    /// The lists, while they are unfolded.
    pub outputs: Option<Vec<Output>>,
    pub apps: Option<Vec<App>>,
    /// Of the displays in HDR, 0 to 100; nothing without one.
    pub brightness: Option<u8>,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            dark: false,
            lyrics: false,
            clock: false,
            night: false,
            timer: Timer::Set(muelle_core::work_timer::USUAL),
            volume: None,
            headphones: false,
            outputs: None,
            apps: None,
            brightness: None,
        }
    }
}

impl Controls {
    /// Takes the apps as they are now. Those already listed keep their
    /// places, so that nothing moves from under the pointer.
    pub fn take_apps(&mut self, now: Vec<AppSound>) {
        let Some(old) = &mut self.apps else {
            return; // Folded meanwhile.
        };
        let mut now = now;
        old.retain_mut(|app| {
            let at = now.iter().position(|one| one.program == app.sound.program);
            at.map(|at| app.sound = now.remove(at)).is_some()
        });
        old.extend(now.into_iter().map(|sound| App { sound, icon: None }));
    }

    pub fn take_icon(&mut self, program: &str, icon: IconImage) {
        let icon = Rc::new(icon);
        for app in self.apps.iter_mut().flatten() {
            if app.sound.program == program {
                app.icon = Some(icon.clone());
            }
        }
    }

    pub fn app_mut(&mut self, row: usize) -> Option<&mut AppSound> {
        Some(&mut self.apps.as_mut()?.get_mut(row)?.sound)
    }

    /// Where a slider is, 0 to 100.
    pub fn percent(&self, slider: Control) -> Option<u8> {
        match slider {
            Control::Volume => self.volume.map(|(percent, _)| percent),
            Control::AppVolume(row) => Some(self.apps.as_ref()?.get(row)?.sound.percent),
            Control::Brightness => self.brightness,
            _ => None,
        }
    }

    /// Moves a slider; what was muted is heard again.
    pub fn slide(&mut self, slider: Control, percent: u8) {
        match slider {
            Control::Volume => {
                if let Some(volume) = &mut self.volume {
                    *volume = (percent, volume.1 && percent == 0);
                }
            }
            Control::AppVolume(row) => {
                if let Some(sound) = self.app_mut(row) {
                    (sound.percent, sound.muted) = (percent, sound.muted && percent == 0);
                }
            }
            Control::Brightness => self.brightness = self.brightness.map(|_| percent),
            _ => {}
        }
    }
}

/// Adds up a wheel's small steps; whole percents, or notches, come out.
pub fn turned(rest: &mut f32, by: f32) -> i32 {
    if by * *rest < 0.0 {
        *rest = 0.0; // The other way now.
    }
    *rest += by;
    let whole = rest.trunc();
    *rest -= whole;
    whole as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    pub fn sound(program: &str, percent: u8) -> AppSound {
        AppSound {
            program: program.into(),
            name: program.into(),
            percent,
            muted: false,
            playing: true,
        }
    }

    fn listed(controls: &Controls) -> Vec<(&str, u8)> {
        let apps = controls.apps.iter().flatten();
        apps.map(|app| (app.sound.program.as_str(), app.sound.percent))
            .collect()
    }

    #[test]
    fn apps_should_keep_their_places_while_listed() {
        let mut controls = Controls::default();
        controls.take_apps(vec![sound("a", 10)]);
        assert_eq!(controls.apps, None, "folded");
        controls.apps = Some(Vec::new());
        controls.take_apps(vec![sound("a", 10), sound("b", 20), sound("c", 30)]);
        let icon = IconImage {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        };
        controls.take_icon("c", icon);
        controls.take_apps(vec![sound("c", 31), sound("d", 40), sound("a", 11)]);
        assert_eq!(listed(&controls), [("a", 11), ("c", 31), ("d", 40)]);
        let icons = controls.apps.iter().flatten().map(|app| app.icon.is_some());
        assert_eq!(icons.collect::<Vec<_>>(), [false, true, false]);
    }

    #[test]
    fn a_slider_should_be_heard_again() {
        let mut controls = Controls {
            volume: Some((40, true)),
            apps: Some(Vec::new()),
            ..Controls::default()
        };
        controls.take_apps(vec![AppSound {
            muted: true,
            ..sound("a", 0)
        }]);
        controls.slide(Control::Volume, 0);
        assert_eq!(controls.volume, Some((0, true)), "still silent");
        controls.slide(Control::Volume, 7);
        assert_eq!(controls.volume, Some((7, false)));
        controls.slide(Control::AppVolume(0), 50);
        controls.slide(Control::AppVolume(9), 50);
        assert!(controls.app_mut(0).is_some_and(|app| !app.muted));
        assert_eq!(controls.percent(Control::AppVolume(0)), Some(50));
        controls.slide(Control::Brightness, 50);
        assert_eq!(controls.brightness, None, "no such display");
        assert_eq!(controls.percent(Control::AppVolume(9)), None);
    }

    #[test]
    fn the_timer_should_tell_what_it_is_doing() {
        let (mut timer, now) = (WorkTimer::new(), Instant::now());
        let shown = |timer: &WorkTimer, after| Timer::of(timer, now + after, Some("Mix".into()));
        let minute = Duration::from_secs(60);
        assert_eq!(shown(&timer, minute), Timer::Set(25));
        timer.start_for(2, now);
        let under = |paused| Timer::Under {
            left: "1:00".into(),
            part: 0.5,
            paused,
            about: Some("Mix".into()),
        };
        assert_eq!(shown(&timer, minute), under(false));
        timer.pause(now + minute);
        assert_eq!(shown(&timer, minute * 9), under(true));
        timer.pause(now);
        assert!(timer.ran_out(now + minute * 9));
        assert_eq!(shown(&timer, minute * 9), Timer::Over);
    }

    #[test]
    fn small_turns_of_the_wheel_should_add_up() {
        let mut rest = 0.0;
        let turns = [0.4, 0.4, 0.4, 2.5, -0.5, -0.6].map(|by| turned(&mut rest, by));
        assert_eq!(turns, [0, 0, 1, 2, 0, -1]);
    }

    #[test]
    fn the_wheel_should_reach_a_slider_from_its_speaker() {
        assert_eq!(Control::Mute.slider(), Some(Control::Volume));
        assert_eq!(Control::AppMute(2).slider(), Some(Control::AppVolume(2)));
        assert_eq!(Control::Brightness.slider(), Some(Control::Brightness));
        assert_eq!(Control::Apps.slider(), None);
    }
}
