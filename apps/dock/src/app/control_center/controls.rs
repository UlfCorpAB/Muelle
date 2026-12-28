//! What the switches, the timer and the sliders of the control center do.
use super::{
    super::{App, CONFIG_CHANGED, desktop::post},
    Open, Outside, State, set_timer, shift_down, stop_timer,
};
use crate::{
    app::lifecycle::main_window,
    control_center::{
        controls::{Control, Controls, Timer, turned},
        worker::{Order, Report, Worker},
    },
    lyrics, work_timer,
};
use anyhow::Result;
use muelle_config::AppearanceMode;
use muelle_core::work_timer::{State as Work, WorkTimer};
use muelle_shell::{
    audio_outputs::{self, Output},
    hdr::Displays,
    log, night_light,
    status::AudioWatch,
    system,
};
use std::time::Instant;
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// The volume changed, or where sound plays.
pub(in crate::app) const SOUND: u32 = WM_APP + 123;
/// The worker has something to say.
pub(in crate::app) const WORKED: u32 = WM_APP + 124;
/// The volume may be set again.
pub(in crate::app) const VOLUME_TIMER: usize = 39;
/// At most some thirty changes a second.
const VOLUME_MS: u32 = 33;
/// Percent for a notch of the wheel, and with Shift.
const NOTCH: f32 = 5.0;
const FINE: f32 = 1.0;

/// What the controls need while the panel is open, and only then.
pub(super) struct Hands {
    pub controls: Controls,
    sound: Option<AudioWatch>,
    displays: Option<Displays>,
    /// Started once there is something for it to do.
    worker: Option<Worker>,
    /// How large an app's icon is, in pixels.
    icon: u32,
    /// The apps are asked for; they unfold once they are known.
    listing: bool,
    /// The slider that is held.
    held: Option<Held>,
    /// The volume to set next, and whether one was set just now.
    volume: Option<u8>,
    waiting: bool,
    /// What the wheel has turned short of a whole percent.
    turned: f32,
}

struct Held {
    slider: Control,
    /// Its app: the rows may change while it is held.
    program: Option<String>,
}

impl Hands {
    pub(super) fn new(scale: f32) -> Self {
        let displays = Displays::find();
        let brightness = displays.as_ref().and_then(Displays::percent);
        Self {
            controls: Controls {
                brightness,
                night: night_light::is_on().unwrap_or(false),
                ..Controls::default()
            },
            sound: AudioWatch::new(main_window().0 as isize, SOUND),
            displays,
            worker: None,
            icon: (20.0 * scale).round() as u32,
            listing: false,
            held: None,
            volume: None,
            waiting: false,
            turned: 0.0,
        }
    }

    fn ask(&mut self, order: Order) {
        if self.worker.is_none() {
            let tell = || post(WORKED, 0, 0);
            match Worker::start(self.displays.clone(), self.icon, tell) {
                Ok(worker) => self.worker = Some(worker),
                Err(error) => log::line(&format!("centro de control: {error:#}")),
            }
        }
        if let Some(worker) = &mut self.worker {
            worker.ask(order);
        }
    }

    /// The volume as Windows has it, unless ours is on its way there.
    fn read_volume(&mut self) {
        let busy = self.volume.is_some() || self.held.as_ref().is_some_and(Held::is_volume);
        if let (false, Some(sound)) = (busy, &mut self.sound) {
            let now = sound.volume();
            self.controls.volume = now.map(|now| (now.percent, now.muted));
        }
    }

    fn read_outputs(&mut self, hidden: &[String]) {
        let mut outputs = audio_outputs::list();
        outputs.retain(|output| output.default || !hidden.contains(&output.id));
        self.controls.headphones = is_headphones(&outputs);
        if self.controls.outputs.is_some() {
            self.controls.outputs = Some(outputs);
        }
    }

    fn set_volume(&mut self, percent: u8) {
        if self.waiting {
            self.volume = Some(percent);
            return;
        }
        if let Some(sound) = &mut self.sound
            && let Err(error) = sound.set_percent(percent)
        {
            log::line(&format!("ajustar volumen: {error:#}"));
        }
        self.volume = None;
        self.waiting = true;
        set_timer(VOLUME_TIMER, VOLUME_MS);
    }

    /// The last one may be set now.
    fn volume_due(&mut self) {
        stop_timer(VOLUME_TIMER);
        self.waiting = false;
        if let Some(percent) = self.volume.take() {
            self.set_volume(percent);
        }
    }

    /// Moves a slider, and what it stands for. `last`: for now.
    fn slide(&mut self, slider: Control, percent: u8, last: bool) {
        let changed = self.controls.percent(slider) != Some(percent);
        self.controls.slide(slider, percent);
        if !changed && !last {
            return;
        }
        match slider {
            Control::Volume if changed => self.set_volume(percent),
            Control::AppVolume(row) if changed => {
                let program = self.controls.app_mut(row).map(|app| app.program.clone());
                if let Some(program) = program {
                    self.ask(Order::Volume(program, percent));
                }
            }
            Control::Brightness => self.ask(Order::Brightness(percent, last)),
            _ => {}
        }
    }

    /// The slider that is held: its row may be another by now, or gone.
    fn held(&self) -> Option<Control> {
        let held = self.held.as_ref()?;
        let Some(program) = &held.program else {
            return Some(held.slider);
        };
        let mut apps = self.controls.apps.iter().flatten();
        apps.position(|app| app.sound.program == *program)
            .map(Control::AppVolume)
    }

    /// Before the panel goes.
    pub(super) fn finish(&mut self) {
        if let Some(slider) = self.held()
            && let Some(percent) = self.controls.percent(slider)
        {
            self.slide(slider, percent, true);
        }
        self.held = None;
        // At once, however short ago the one before was.
        self.waiting = false;
        if let Some(percent) = self.volume.take() {
            self.set_volume(percent);
        }
    }
}

impl Held {
    fn is_volume(&self) -> bool {
        self.slider == Control::Volume
    }
}

fn is_headphones(outputs: &[Output]) -> bool {
    let default = outputs.iter().find(|output| output.default);
    default.is_some_and(|output| output.headphones)
}

impl Open {
    /// Takes hold of a slider at a point on the panel.
    pub(super) fn hold(&mut self, slider: Control, x: f32) -> Result<()> {
        let hands = &mut self.hands;
        let program = match slider {
            Control::AppVolume(row) => hands.controls.app_mut(row).map(|app| app.program.clone()),
            _ => None,
        };
        hands.held = Some(Held { slider, program });
        self.drag(x)
    }

    pub(super) fn is_dragging(&self) -> bool {
        self.hands.held.is_some()
    }

    /// It stays where it was last.
    pub(super) fn drop_slider(&mut self) {
        self.hands.finish();
    }

    pub(super) fn drag(&mut self, x: f32) -> Result<()> {
        let slider = self.hands.held();
        if let Some(slider) = slider
            && let Some(percent) = self.view.percent_at(slider, x)
        {
            self.hands.slide(slider, percent, false);
            self.view.drag(slider, percent)?;
        }
        Ok(())
    }

    /// The wheel over a control; whether it was one that turns.
    pub(super) fn turn(&mut self, control: Control, notches: f32) -> bool {
        let hands = &mut self.hands;
        if let Some(slider) = control.slider() {
            let Some(percent) = hands.controls.percent(slider) else {
                return true;
            };
            let each = if shift_down() { FINE } else { NOTCH };
            let by = turned(&mut hands.turned, notches * each);
            if by != 0 {
                let to = (i32::from(percent) + by).clamp(0, 100);
                hands.slide(slider, to as u8, true);
            }
            return true;
        }
        let sets = matches!(control, Control::Ring | Control::Less | Control::More);
        if sets && matches!(hands.controls.timer, Timer::Set(_)) {
            let by = turned(&mut hands.turned, notches);
            for _ in 0..by.abs() {
                work_timer::change(|timer| timer.step(by > 0));
            }
            return true;
        }
        false
    }
}

impl App {
    /// Reads the switches from the settings and from Windows.
    pub(in crate::app) fn read_switches(&mut self) {
        let config = &self.config;
        if let Some(open) = &mut self.control.open {
            let controls = &mut open.hands.controls;
            controls.dark = system::uses_dark_apps();
            controls.lyrics = config.menu_bar_lyrics && !lyrics::tucked();
            controls.clock = config.lock_clock;
        }
    }

    pub(super) fn read_controls(&mut self) {
        self.read_switches();
        let hidden = &self.config.menu_bar_hidden_outputs;
        if let Some(open) = &mut self.control.open {
            open.hands.read_volume();
            open.hands.read_outputs(hidden);
        }
        work_timer::change(WorkTimer::open);
    }

    /// The timer as it is this second.
    pub(super) fn read_timer(state: &mut State) {
        let State {
            tile, card, open, ..
        } = state;
        if let Some(open) = open {
            let about = card.as_ref().and_then(|card| tile.title_of(card));
            let now = Instant::now();
            open.hands.controls.timer = Timer::of(&work_timer::get(), now, about);
        }
    }

    /// The settings or Windows' theme may have changed.
    pub(in crate::app) fn control_center_settings(&mut self) -> Result<()> {
        self.read_switches();
        self.draw_control_center()
    }

    pub(in crate::app) fn control_center_sound(&mut self) -> Result<()> {
        let hidden = &self.config.menu_bar_hidden_outputs;
        let Some(open) = &mut self.control.open else {
            return Ok(());
        };
        let before = open.hands.controls.clone();
        open.hands.read_volume();
        let sound = open.hands.sound.as_ref();
        if sound.is_some_and(AudioWatch::take_default_changed) {
            open.hands.read_outputs(hidden);
        }
        if open.hands.controls == before {
            return Ok(());
        }
        self.draw_control_center()
    }

    pub(in crate::app) fn control_center_volume_due(&mut self) -> Result<()> {
        if let Some(open) = &mut self.control.open {
            open.hands.volume_due();
        } else {
            stop_timer(VOLUME_TIMER);
        }
        Ok(())
    }

    pub(in crate::app) fn control_center_worked(&mut self) -> Result<()> {
        let Some(Open { hands, .. }) = &mut self.control.open else {
            return Ok(());
        };
        let reports = hands.worker.as_ref().map(Worker::reports);
        let before = hands.controls.clone();
        for report in reports.unwrap_or_default() {
            match report {
                Report::Apps(apps) if hands.listing => {
                    hands.controls.apps.get_or_insert_default();
                    hands.controls.take_apps(apps);
                }
                Report::Apps(_) => {}
                Report::Icon(program, icon) => hands.controls.take_icon(&program, icon),
            }
        }
        if hands.controls == before {
            return Ok(());
        }
        self.draw_control_center()
    }

    /// Lets go of the slider that is held, if any.
    pub(super) fn let_go(&mut self, x: f32) -> Result<bool> {
        let Some(open) = &mut self.control.open else {
            return Ok(false);
        };
        if !open.is_dragging() {
            return Ok(false);
        }
        open.drag(x)?;
        open.hands.finish();
        self.draw_control_center()?;
        Ok(true)
    }

    fn save_setting(&self, key: &str, value: serde_json::Value) {
        let saved = muelle_config::update_preferences(
            &muelle_config::default_path(),
            serde_json::Map::from_iter([(key.to_owned(), value)]),
        );
        match (saved, CONFIG_CHANGED.get()) {
            // Taken over as if Settings had changed it, once the panel shows it.
            (Ok(_), Some(changed)) => post(*changed, 0, 0),
            (Ok(_), None) => {}
            (Err(error), _) => log::line(&format!("centro de control: {error}")),
        }
    }

    /// Does what a click on a control does.
    pub(super) fn press_control(&mut self, control: Control) -> Result<Option<Outside>> {
        let hidden = &self.config.menu_bar_hidden_outputs;
        let Some(Open { hands, .. }) = &mut self.control.open else {
            return Ok(None);
        };
        let controls = &mut hands.controls;
        let settings = |page: &str| Ok(Some(Outside::Open(format!("ms-settings:{page}"))));
        match control {
            Control::Dark => {
                controls.dark = !controls.dark;
                let dark = controls.dark;
                system::set_dark(dark);
                // Muelle's own mode too, unless it follows Windows.
                if self.config.appearance_mode != AppearanceMode::Auto {
                    self.save_setting("appearanceMode", if dark { "dark" } else { "light" }.into());
                }
            }
            Control::Lyrics => {
                controls.lyrics = !controls.lyrics;
                let on = controls.lyrics;
                self.save_setting("menuBarLyrics", on.into());
                if on && lyrics::tucked() {
                    lyrics::tuck(false);
                    // No setting may have changed for the bars to follow.
                    if let Some(bar) = &mut self.menubar {
                        bar.refresh(&self.gfx)?;
                    }
                }
            }
            Control::Clock => {
                controls.clock = !controls.clock;
                let on = controls.clock;
                self.save_setting("lockClock", on.into());
            }
            Control::Night => {
                if !night_light::set(!controls.night) {
                    self.close_control_center();
                    return settings("nightlight");
                }
                controls.night = !controls.night;
            }
            Control::Ring | Control::Start => {
                let now = Instant::now();
                let stops = work_timer::change(|timer| match timer.state() {
                    Work::Idle => {
                        timer.start(now);
                        false
                    }
                    Work::Paused { .. } => {
                        timer.pause(now);
                        false
                    }
                    Work::Running { .. } | Work::Over => {
                        timer.cancel();
                        timer.open();
                        true
                    }
                });
                if stops {
                    self.control.card = None;
                    self.control.tile.set_timed(None);
                }
                self.time_work()?;
            }
            Control::Less | Control::More => {
                work_timer::change(|timer| timer.step(control == Control::More));
            }
            Control::Mute => {
                let sound = hands.sound.as_mut();
                if let Some(Err(error)) = sound.map(AudioWatch::toggle_mute) {
                    log::line(&format!("silenciar: {error}"));
                }
                hands.read_volume();
            }
            Control::Outputs => {
                controls.outputs = match controls.outputs {
                    Some(_) => None,
                    None => Some(Vec::new()),
                };
                hands.read_outputs(hidden);
            }
            Control::Output(row) => {
                let outputs = controls.outputs.iter_mut().flatten();
                let Some(chosen) = outputs.skip(row).map(|output| output.id.clone()).next() else {
                    return Ok(None);
                };
                if let Err(error) = audio_outputs::set_default(&chosen) {
                    // Windows refused, or no longer lets anyone do it.
                    log::line(&format!("cambiar salida de audio: {error}"));
                    self.close_control_center();
                    return settings("sound");
                }
                hands.read_outputs(hidden);
                hands.read_volume();
            }
            Control::Apps => {
                hands.listing = !hands.listing;
                let list = hands.listing;
                if !list {
                    controls.apps = None;
                }
                hands.ask(Order::List(list));
            }
            Control::AppMute(row) => {
                let app = controls.app_mut(row).map(|app| {
                    app.muted = !app.muted;
                    (app.program.clone(), app.muted)
                });
                if let Some((program, muted)) = app {
                    hands.ask(Order::Mute(program, muted));
                }
            }
            Control::Volume | Control::AppVolume(_) | Control::Brightness => {}
        }
        self.draw_control_center()?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_center::controls::App as Row;
    use muelle_shell::app_volumes::AppSound;

    fn hands(apps: &[(&str, u8)]) -> Hands {
        let row = |(program, percent): &(&str, u8)| Row {
            sound: AppSound {
                program: (*program).into(),
                name: (*program).into(),
                percent: *percent,
                muted: false,
                playing: true,
            },
            icon: None,
        };
        Hands {
            controls: Controls {
                volume: Some((40, false)),
                apps: Some(apps.iter().map(row).collect()),
                ..Controls::default()
            },
            sound: None,
            displays: None,
            worker: None,
            icon: 20,
            listing: true,
            held: None,
            volume: None,
            waiting: false,
            turned: 0.0,
        }
    }

    #[test]
    fn a_held_slider_should_stay_with_its_app() {
        let mut hands = hands(&[("a", 10), ("b", 20)]);
        hands.held = Some(Held {
            slider: Control::AppVolume(1),
            program: Some("b".into()),
        });
        assert_eq!(hands.held(), Some(Control::AppVolume(1)));
        // Another app is heard: the rows move down.
        hands.controls.apps.iter_mut().flatten().for_each(|app| {
            app.sound.program = if app.sound.program == "a" { "b" } else { "c" }.into();
        });
        assert_eq!(hands.held(), Some(Control::AppVolume(0)));
        hands.controls.apps = Some(Vec::new());
        assert_eq!(hands.held(), None, "it has closed");
        hands.finish();
        assert!(hands.held.is_none());
    }

    #[test]
    fn the_last_volume_of_a_drag_should_not_be_lost() {
        let mut hands = hands(&[]);
        // One was set just now: the next ones wait for their turn.
        hands.waiting = true;
        hands.slide(Control::Volume, 55, false);
        hands.slide(Control::Volume, 60, false);
        assert_eq!(hands.controls.volume, Some((60, false)));
        assert_eq!(hands.volume, Some(60), "only the last one");
        hands.volume_due();
        assert_eq!((hands.volume, hands.waiting), (None, true));
        hands.slide(Control::Volume, 61, false);
        hands.finish();
        assert_eq!(hands.volume, None, "set before the panel goes");
        stop_timer(VOLUME_TIMER);
    }
}
