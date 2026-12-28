//! How loud each app is, as in Windows' volume mixer: one row a program, for
//! those that play, or could, on the default output.
use crate::{names, tracker};
use windows::{
    Win32::{
        Foundation::S_OK,
        Media::Audio::{
            AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl2,
            IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
            eConsole, eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::{Interface, Result},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSound {
    /// The program's file: what tells one row from another.
    pub program: String,
    pub name: String,
    /// The loudest of its sounds.
    pub percent: u8,
    /// All of them are.
    pub muted: bool,
    pub playing: bool,
}

struct Session {
    program: String,
    volume: ISimpleAudioVolume,
}

/// Needs COM on its thread (the dock's has it).
#[derive(Default)]
pub struct Mixer {
    sessions: Vec<Session>,
    /// What a program is called: reading it once is enough.
    names: Vec<(String, String)>,
}

impl Mixer {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads them again: those that play first, then by name.
    pub fn refresh(&mut self) -> Vec<AppSound> {
        self.sessions.clear();
        let mut apps: Vec<AppSound> = Vec::new();
        for (program, session, volume) in sessions().unwrap_or_default() {
            // SAFETY: Plain queries on live objects.
            let read = unsafe {
                volume
                    .GetMasterVolume()
                    .and_then(|level| Ok((level, volume.GetMute()?.as_bool(), session.GetState()?)))
            };
            let Ok((level, muted, state)) = read else {
                continue; // It ended just now.
            };
            let percent = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
            let playing = state == AudioSessionStateActive;
            match apps.iter_mut().find(|app| app.program == program) {
                Some(app) => {
                    app.percent = app.percent.max(percent);
                    app.muted &= muted;
                    app.playing |= playing;
                }
                None => apps.push(AppSound {
                    name: self.name(&program),
                    program: program.clone(),
                    percent,
                    muted,
                    playing,
                }),
            }
            self.sessions.push(Session { program, volume });
        }
        apps.sort_by_key(|app| (!app.playing, app.name.to_lowercase()));
        apps
    }

    /// All of a program's sounds; heard again if they were muted.
    pub fn set(&self, program: &str, percent: u8) {
        let level = f32::from(percent.min(100)) / 100.0;
        for volume in self.of(program) {
            // SAFETY: Plain changes to a live object; if its app has ended
            // there is nothing to change.
            unsafe {
                let _ = volume.SetMasterVolume(level, std::ptr::null());
                if percent > 0 && volume.GetMute().is_ok_and(|muted| muted.as_bool()) {
                    let _ = volume.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn mute(&self, program: &str, mute: bool) {
        for volume in self.of(program) {
            // SAFETY: As above.
            let _ = unsafe { volume.SetMute(mute, std::ptr::null()) };
        }
    }

    fn of<'a>(&'a self, program: &'a str) -> impl Iterator<Item = &'a ISimpleAudioVolume> {
        let sessions = self.sessions.iter();
        sessions
            .filter(move |session| session.program == program)
            .map(|session| &session.volume)
    }

    fn name(&mut self, program: &str) -> String {
        if let Some((_, name)) = self.names.iter().find(|(known, _)| known == program) {
            return name.clone();
        }
        let name = names::display_name(program);
        self.names.push((program.to_owned(), name.clone()));
        name
    }
}

type Found = (String, IAudioSessionControl2, ISimpleAudioVolume);

/// Every sound of an app on the default output, with the app's program.
fn sessions() -> Result<Vec<Found>> {
    // SAFETY: Core Audio enumeration on a COM thread.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        let found = (0..list.GetCount()?).filter_map(|at| {
            let session: IAudioSessionControl2 = list.GetSession(at).ok()?.cast().ok()?;
            // Windows' own sounds are none of an app's.
            if session.IsSystemSoundsSession() == S_OK
                || session.GetState().ok()? == AudioSessionStateExpired
            {
                return None;
            }
            let program = tracker::process_image(session.GetProcessId().ok()?)?;
            let volume = session.cast().ok()?;
            Some((program, session, volume))
        });
        Ok(found.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads the sounds of whoever runs it; changes nothing"]
    fn native_apps_tell_how_loud_they_are() {
        // SAFETY: This test's own thread.
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let mut mixer = Mixer::new();
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let apps = mixer.refresh();
            let took = start.elapsed();
            let mut programs: Vec<_> = apps.iter().map(|app| &app.program).collect();
            programs.sort();
            programs.dedup();
            assert_eq!(programs.len(), apps.len(), "one row a program");
            println!(
                "{} apps, {} sounds in {took:?}",
                apps.len(),
                mixer.sessions.len()
            );
        }
    }
}
