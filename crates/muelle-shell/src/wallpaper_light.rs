//! How bright the wallpaper is under something on the desktop, so that it can
//! be written in white or in dark.
use crate::{icons::IconImage, imagery};
use windows::Win32::{
    Foundation::RECT,
    UI::{
        Shell::{DESKTOP_WALLPAPER_POSITION, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH},
        WindowsAndMessaging::{
            GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN,
        },
    },
};

/// From here on dark letters read better than white ones. White ones are what
/// is expected, so they stay until the wallpaper is clearly bright.
const BRIGHT: f32 = 0.62;

/// Whether the wallpaper is bright in an `area` of a `screen`. Nothing if
/// Windows does not say what is there. Reads the picture: not for the UI
/// thread.
#[must_use]
pub fn is_bright(screen: RECT, area: RECT) -> Option<bool> {
    light(screen, area).map(|light| light >= BRIGHT)
}

/// From 0, black, to 1, white.
fn light(screen: RECT, area: RECT) -> Option<f32> {
    imagery::with_wallpapers(|desktop| {
        // SAFETY: Read-only queries.
        let (color, place) = unsafe {
            (
                desktop.GetBackgroundColor().ok()?,
                desktop.GetPosition().ok()?,
            )
        };
        let [red, green, blue, _] = color.0.to_le_bytes();
        let behind = luma(red, green, blue);
        let path = imagery::wallpaper_path(desktop, screen)?;
        if path.is_empty() {
            return Some(behind);
        }
        let picture = imagery::wallpaper_picture(desktop, &path)?;
        let over = if place == DWPOS_SPAN {
            all_screens()
        } else {
            screen
        };
        mean(&picture, place, over, area, behind)
    })
}

fn all_screens() -> RECT {
    // SAFETY: Read-only queries.
    unsafe {
        let (left, top) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        RECT {
            left,
            top,
            right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

fn luma(red: u8, green: u8, blue: u8) -> f32 {
    (f32::from(red) * 0.2126 + f32::from(green) * 0.7152 + f32::from(blue) * 0.0722) / 255.0
}

/// How bright a picture is in an `area` of the `screen` it is shown on, from
/// some points all over it. `behind` shows where the picture does not reach.
/// Centred and tiled ones are taken for filling: the small copy does not tell
/// how large they are.
fn mean(
    picture: &IconImage,
    place: DESKTOP_WALLPAPER_POSITION,
    screen: RECT,
    area: RECT,
    behind: f32,
) -> Option<f32> {
    const ACROSS: u16 = 48;
    const DOWN: u16 = 24;
    let size = |rect: RECT| {
        (
            (rect.right - rect.left) as f32,
            (rect.bottom - rect.top) as f32,
        )
    };
    let (wide, tall) = (picture.width as f32, picture.height as f32);
    let (screen_wide, screen_tall) = size(screen);
    let (area_wide, area_tall) = size(area);
    if [wide, tall, screen_wide, screen_tall, area_wide, area_tall]
        .iter()
        .any(|side| *side < 1.0)
    {
        return None;
    }
    // Pixels of the screen to one of the picture's.
    let (across, down) = (screen_wide / wide, screen_tall / tall);
    let (across, down) = match place {
        DWPOS_STRETCH => (across, down),
        DWPOS_FIT => (across.min(down), across.min(down)),
        _ => (across.max(down), across.max(down)),
    };
    let part = |index: u16, of: u16| (f32::from(index) + 0.5) / f32::from(of);
    let mut sum = 0.0;
    for row in 0..DOWN {
        for column in 0..ACROSS {
            // From the middle of the screen, where the middle of the picture is.
            let x = (area.left - screen.left) as f32 + area_wide * part(column, ACROSS)
                - screen_wide / 2.0;
            let y =
                (area.top - screen.top) as f32 + area_tall * part(row, DOWN) - screen_tall / 2.0;
            let (x, y) = (x / across + wide / 2.0, y / down + tall / 2.0);
            let inside = (0.0..wide).contains(&x) && (0.0..tall).contains(&y);
            let at = (y as usize * picture.width as usize + x as usize) * 4;
            sum += match picture.bgra.get(at..at + 3) {
                Some(&[blue, green, red]) if inside => luma(red, green, blue),
                _ => behind,
            };
        }
    }
    Some(sum / f32::from(ACROSS * DOWN))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::DWPOS_FILL;

    const SCREEN: RECT = RECT {
        left: -100,
        top: 50,
        right: 300,
        bottom: 250,
    };

    /// 8 by 8, white from a column on.
    fn white_from(column: u32) -> IconImage {
        let pixel = |index: u32| [if index % 8 >= column { 255 } else { 0 }; 4];
        IconImage {
            width: 8,
            height: 8,
            bgra: (0..64).flat_map(pixel).collect(),
        }
    }

    fn part(left: i32, right: i32) -> RECT {
        RECT {
            left,
            right,
            ..SCREEN
        }
    }

    #[test]
    fn only_what_is_under_the_area_should_count() {
        let half = white_from(4);
        let light = |area| mean(&half, DWPOS_FILL, SCREEN, area, 0.5);
        let near = |light: Option<f32>, to: f32| {
            assert!(
                light.is_some_and(|light| (light - to).abs() < 1e-3),
                "{light:?} {to}"
            );
        };
        near(light(part(-100, 100)), 0.0);
        near(light(part(100, 300)), 1.0);
        near(light(SCREEN), 0.5);
        assert_eq!(light(part(0, 0)), None);
    }

    #[test]
    fn a_picture_should_lie_on_the_screen_as_windows_lays_it() {
        // Square, on a screen twice as wide as it is tall.
        let last = white_from(7);
        let light = |place, area| mean(&last, place, SCREEN, area, 0.5);
        // Filling and stretched it ends with the screen.
        for place in [DWPOS_FILL, DWPOS_STRETCH] {
            assert_eq!(light(place, part(251, 300)), Some(1.0));
            assert_eq!(light(place, part(150, 249)), Some(0.0));
        }
        // Whole, it leaves a quarter of the screen free on both sides.
        assert_eq!(light(DWPOS_FIT, part(201, 300)), Some(0.5));
        assert_eq!(light(DWPOS_FIT, part(176, 199)), Some(1.0));
        assert_eq!(light(DWPOS_FIT, part(0, 174)), Some(0.0));
    }

    #[test]
    fn green_should_count_for_more_than_blue() {
        assert!((luma(255, 255, 255) - 1.0).abs() < 1e-6);
        assert!(luma(0, 255, 0) > BRIGHT && luma(0, 0, 255) < 0.1);
    }

    /// How bright each picture of a folder (`MUELLE_LIGHT_OF`) is where the
    /// clock can be, on a display of 2560 by 1440.
    #[test]
    #[ignore = "reads a folder of pictures"]
    fn light_of_a_folder() -> std::io::Result<()> {
        let Ok(folder) = std::env::var("MUELLE_LIGHT_OF") else {
            return Ok(());
        };
        let screen = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        let area = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let places = [
            area(880, 100, 1680, 420),
            area(780, 400, 1780, 900),
            area(40, 1100, 640, 1400),
            area(1920, 1100, 2520, 1400),
        ];
        let mut files: Vec<_> = std::fs::read_dir(folder)?
            .filter_map(Result::ok)
            .map(|file| file.path())
            .collect();
        files.sort();
        for file in files {
            let picture = imagery::with_wallpapers(|_| {
                imagery::decode(&std::fs::read(&file).ok()?, 384, 100_000_000)
            });
            if let Some(picture) = picture {
                let light = places.map(|area| mean(&picture, DWPOS_FILL, screen, area, 0.0));
                let light = light.map(|light| format!("{:.2}", light.unwrap_or(-1.0)));
                println!(
                    "{} {}",
                    file.file_name().unwrap_or_default().to_string_lossy(),
                    light.join(" ")
                );
            }
        }
        Ok(())
    }
}
