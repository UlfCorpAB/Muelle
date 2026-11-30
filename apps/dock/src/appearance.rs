//! The theme Settings chose for the dock, the menu bar and their menus and
//! panels: frosted or liquid glass, light, dark or following Windows' mode,
//! and how see-through the dock and the bar are. Older themes (automatic,
//! light, dark, clear) are migrated by `muelle_config` and still resolve as
//! they always did here. The menu bar takes the dock's glass unless it was
//! given its own (#54); the mode and transparency are shared.
//!
//! It is process state, like the Windows theme it replaces: everything that
//! draws reads `current()` when it builds, and a change rebuilds through the
//! same keys a Windows theme change does.

use std::sync::atomic::{AtomicU8, Ordering};

use muelle_config::{Appearance, AppearanceMode, DEFAULT_TRANSPARENCY};
use muelle_shell::system::{transparency_enabled, uses_light_theme};

/// What the glass is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// The dock as it always was: the light or dark macOS glass.
    Standard,
    Frosted,
    Clear,
    LiquidGlass,
}

#[cfg(test)]
impl Material {
    pub const ALL: [Self; 4] = [
        Self::Standard,
        Self::Frosted,
        Self::Clear,
        Self::LiquidGlass,
    ];
}

/// What a surface is drawn for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub material: Material,
    /// Light surfaces with dark content; otherwise the reverse.
    pub light: bool,
    /// See `system::transparency_enabled`: without it every material is solid.
    pub glass: bool,
    /// How see-through the dock and the menu bar are, 0 (solid) to 100
    /// (almost clear); 50 is how macOS draws them. Menus and panels keep
    /// their own density so that their text stays readable.
    pub transparency: u8,
}

static CHOICE: AtomicU8 = AtomicU8::new(Appearance::Frosted as u8);
static MODE: AtomicU8 = AtomicU8::new(AppearanceMode::Auto as u8);
#[allow(clippy::cast_possible_truncation)]
static TRANSPARENCY: AtomicU8 = AtomicU8::new(DEFAULT_TRANSPARENCY as u8);
/// The menu bar's own theme, or `SAME` for the dock's.
static MENU_BAR_CHOICE: AtomicU8 = AtomicU8::new(SAME);
/// Stored for "the menu bar takes the dock's theme": no theme has this value.
const SAME: u8 = u8::MAX;

pub fn set(choice: Appearance, mode: AppearanceMode, transparency: u8) {
    CHOICE.store(choice as u8, Ordering::Relaxed);
    MODE.store(mode as u8, Ordering::Relaxed);
    TRANSPARENCY.store(transparency.min(100), Ordering::Relaxed);
}

/// The menu bar's own theme; `None` gives it the dock's.
pub fn set_menu_bar(choice: Option<Appearance>) {
    MENU_BAR_CHOICE.store(encode_menu_bar(choice), Ordering::Relaxed);
}

fn encode_menu_bar(choice: Option<Appearance>) -> u8 {
    choice.map_or(SAME, |choice| choice as u8)
}

fn decode_menu_bar(stored: u8) -> Option<Appearance> {
    (stored != SAME).then(|| decode(stored))
}

const CHOICES: [Appearance; 6] = [
    Appearance::Light,
    Appearance::Dark,
    Appearance::Frosted,
    Appearance::Clear,
    Appearance::LiquidGlass,
    Appearance::Auto,
];

fn decode(stored: u8) -> Appearance {
    CHOICES
        .into_iter()
        .find(|choice| *choice as u8 == stored)
        .unwrap_or_default()
}

const MODES: [AppearanceMode; 3] = [
    AppearanceMode::Light,
    AppearanceMode::Dark,
    AppearanceMode::Auto,
];

fn decode_mode(stored: u8) -> AppearanceMode {
    MODES
        .into_iter()
        .find(|mode| *mode as u8 == stored)
        .unwrap_or_default()
}

/// `mode` applies to the two glasses Settings offers; the older themes keep
/// the tone they always had.
#[must_use]
pub fn resolve(
    choice: Appearance,
    mode: AppearanceMode,
    system_light: bool,
    glass: bool,
    transparency: u8,
) -> Look {
    let chosen_light = match mode {
        AppearanceMode::Auto => system_light,
        AppearanceMode::Light => true,
        AppearanceMode::Dark => false,
    };
    let (material, light) = match choice {
        Appearance::Auto => (Material::Standard, system_light),
        Appearance::Light => (Material::Standard, true),
        Appearance::Dark => (Material::Standard, false),
        Appearance::Frosted => (Material::Frosted, chosen_light),
        Appearance::Clear => (Material::Clear, false),
        Appearance::LiquidGlass => (Material::LiquidGlass, chosen_light),
    };
    Look {
        material,
        light,
        glass,
        transparency: transparency.min(100),
    }
}

fn look_of(choice: Appearance) -> Look {
    let mode = decode_mode(MODE.load(Ordering::Relaxed));
    let follows_windows = match choice {
        Appearance::Auto => true,
        Appearance::Frosted | Appearance::LiquidGlass => mode == AppearanceMode::Auto,
        Appearance::Light | Appearance::Dark | Appearance::Clear => false,
    };
    resolve(
        choice,
        mode,
        follows_windows && uses_light_theme(),
        transparency_enabled(),
        TRANSPARENCY.load(Ordering::Relaxed),
    )
}

/// The dock's look, and its menus' and panels'.
#[must_use]
pub fn current() -> Look {
    look_of(decode(CHOICE.load(Ordering::Relaxed)))
}

/// The menu bar's look, and its menus' and panels': its own theme, or the
/// dock's.
#[must_use]
pub fn menu_bar() -> Look {
    let dock = decode(CHOICE.load(Ordering::Relaxed));
    look_of(decode_menu_bar(MENU_BAR_CHOICE.load(Ordering::Relaxed)).unwrap_or(dock))
}

/// Whether the dock's menus and labels are drawn light, with dark content.
#[must_use]
pub fn light() -> bool {
    current().light
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTO: AppearanceMode = AppearanceMode::Auto;

    #[test]
    fn explicit_palettes_remain_independent_of_windows() {
        for system_light in [true, false] {
            assert_eq!(
                resolve(Appearance::Auto, AUTO, system_light, true, 50).light,
                system_light
            );
            assert!(resolve(Appearance::Light, AUTO, system_light, true, 50).light);
            for dark in [Appearance::Dark, Appearance::Clear] {
                assert!(!resolve(dark, AUTO, system_light, true, 50).light);
            }
        }
    }

    #[test]
    fn frosted_follows_windows_palette_and_preserves_the_transparency_policy() {
        for light in [false, true] {
            for glass in [false, true] {
                let look = resolve(Appearance::Frosted, AUTO, light, glass, 50);
                assert_eq!(look.material, Material::Frosted);
                assert_eq!(look.light, light);
                assert_eq!(look.glass, glass);
            }
        }
    }

    #[test]
    fn liquid_glass_follows_windows_and_its_transparency_policy() {
        for light in [false, true] {
            for glass in [false, true] {
                assert_eq!(
                    resolve(Appearance::LiquidGlass, AUTO, light, glass, 30),
                    Look {
                        material: Material::LiquidGlass,
                        light,
                        glass,
                        transparency: 30,
                    }
                );
            }
        }
    }

    #[test]
    fn an_explicit_mode_overrides_windows_for_both_glasses() {
        for glass_theme in [Appearance::Frosted, Appearance::LiquidGlass] {
            for system_light in [false, true] {
                assert!(resolve(glass_theme, AppearanceMode::Light, system_light, true, 50).light);
                assert!(!resolve(glass_theme, AppearanceMode::Dark, system_light, true, 50).light);
            }
        }
        assert_eq!(
            resolve(Appearance::Frosted, AUTO, true, true, 250).transparency,
            100
        );
    }

    #[test]
    fn every_mode_decodes_as_itself() {
        for mode in MODES {
            assert_eq!(decode_mode(mode as u8), mode);
        }
    }

    #[test]
    fn every_choice_decodes_as_itself() {
        for choice in CHOICES {
            assert_eq!(decode(choice as u8), choice);
        }
    }

    #[test]
    fn the_menu_bar_keeps_its_own_choice_or_none_for_the_docks() {
        assert_eq!(decode_menu_bar(encode_menu_bar(None)), None);
        for choice in CHOICES {
            assert_ne!(choice as u8, SAME);
            assert_eq!(decode_menu_bar(encode_menu_bar(Some(choice))), Some(choice));
        }
    }
}
