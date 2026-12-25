//! The work timer's chime: two soft bell notes, made here rather than taken
//! from a sound file.
use std::f32::consts::TAU;
use windows::{
    Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC, SND_SYSTEM},
    core::PCWSTR,
};

const RATE: u32 = 44_100;
const SECONDS: f32 = 2.2;
/// Each note's start in seconds and its pitch in hertz: E5, then B5.
const NOTES: [(f32, f32); 2] = [(0.0, 659.26), (0.16, 987.77)];
/// A bell's overtones: how many times the pitch, how loud, and how fast each
/// dies away. The high ones go first, which keeps it soft.
const OVERTONES: [(f32, f32, f32); 3] = [(1.0, 1.0, 2.6), (2.0, 0.28, 5.0), (3.01, 0.1, 9.0)];
const LOUDNESS: f32 = 0.16;
/// How long a note takes to come in, so it does not click.
const ATTACK: f32 = 0.006;
/// The very end fades to nothing.
const RELEASE: f32 = 0.2;

/// Plays it once, off the caller's thread, at the volume of Windows' own
/// sounds.
pub fn play() {
    std::thread::spawn(|| {
        let sound = wave(&samples());
        // SAFETY: With SND_MEMORY the pointer is to a whole WAV file, which
        // outlives this call: SND_SYNC returns once it has played.
        let played = unsafe {
            PlaySoundW(
                PCWSTR(sound.as_ptr().cast()),
                None,
                SND_MEMORY | SND_SYNC | SND_NODEFAULT | SND_SYSTEM,
            )
        };
        if !played.as_bool() {
            crate::log::line("temporizador: no se pudo tocar el aviso");
        }
    });
}

fn samples() -> Vec<i16> {
    (0..(RATE as f32 * SECONDS) as usize)
        .map(|index| {
            let at = index as f32 / RATE as f32;
            let sound: f32 = NOTES
                .iter()
                .filter(|(start, _)| at >= *start)
                .map(|(start, pitch)| note(at - start, *pitch))
                .sum();
            let release = ((SECONDS - at) / RELEASE).min(1.0);
            (sound * release * LOUDNESS * f32::from(i16::MAX)) as i16
        })
        .collect()
}

/// One note `at` seconds after it was struck.
fn note(at: f32, pitch: f32) -> f32 {
    let attack = (at / ATTACK).min(1.0);
    OVERTONES
        .iter()
        .map(|(times, loud, fades)| {
            (TAU * pitch * times * at).sin() * loud * (-fades * at).exp() * attack
        })
        .sum()
}

/// A mono 16-bit WAV file.
fn wave(samples: &[i16]) -> Vec<u8> {
    let data = size_of_val(samples) as u32;
    let mut file = Vec::with_capacity(44 + data as usize);
    file.extend(b"RIFF");
    file.extend((36 + data).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes()); // PCM
    file.extend(1_u16.to_le_bytes()); // One channel
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(2_u16.to_le_bytes());
    file.extend(16_u16.to_le_bytes());
    file.extend(b"data");
    file.extend(data.to_le_bytes());
    file.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_should_be_soft_and_never_click() {
        let samples = samples();
        assert_eq!(samples.len(), (RATE as f32 * SECONDS) as usize);
        let loudest = samples.iter().map(|sample| sample.unsigned_abs()).max();
        assert!(
            loudest.is_some_and(|peak| (4_000..14_000).contains(&peak)),
            "{loudest:?}"
        );
        assert!(samples[0].abs() < 50 && samples[samples.len() - 1].abs() < 50);
        // No jump from one sample to the next.
        assert!(
            samples
                .windows(2)
                .all(|pair| (i32::from(pair[1]) - i32::from(pair[0])).abs() < 2_500)
        );
    }

    #[test]
    fn it_should_be_a_whole_wav_file() {
        let file = wave(&[1, -2, 3]);
        assert_eq!(file.len(), 44 + 6);
        assert_eq!(
            (&file[0..4], &file[8..16]),
            (&b"RIFF"[..], &b"WAVEfmt "[..])
        );
        let number =
            |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
        assert_eq!(number(4) as usize, file.len() - 8);
        assert_eq!((number(24), number(28)), (RATE, RATE * 2));
        assert_eq!((&file[36..40], number(40)), (&b"data"[..], 6));
        assert_eq!(&file[44..], &[1, 0, 254, 255, 3, 0]);
    }

    #[test]
    #[ignore = "plays the chime"]
    fn native_chime_plays() {
        play();
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}
