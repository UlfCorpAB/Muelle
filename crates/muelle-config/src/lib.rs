//! Persistent Muelle configuration stored in `%APPDATA%\Muelle\config.json`.

use std::{
    collections::BTreeMap,
    env,
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const CURRENT_VERSION: u32 = 1;

/// Error reading or saving the configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("no se pudo acceder a `{path}`")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("`{path}` no es una configuración válida")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("no se pudo serializar la configuración")]
    Serialize(#[from] serde_json::Error),
}

/// User settings. Missing fields use their default values, so adding fields
/// does not break existing configuration files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub version: u32,
    /// Pinned items in dock order: apps, and the ids of `groups`.
    pub pinned: Vec<String>,
    /// Pinned apps gathered in one dock icon each.
    pub groups: Vec<DockGroup>,
    pub recent: Vec<String>,
    /// The apps pinned to the Windows taskbar when the dock last looked, to
    /// bring pins and unpins made there (even while Muelle was closed) to the
    /// dock. `None` until it first looks.
    pub taskbar_pins: Option<Vec<String>>,
    #[serde(alias = "auto_hide")]
    pub auto_hide: bool,
    /// Hide only when the foreground app overlaps the dock; leave desktop visible.
    /// Missing in an existing file means the legacy always-visible mode. New
    /// installations and Reset use Config::default(), which enables this mode.
    #[serde(default)]
    pub smart_hide: bool,
    /// Icon side at rest, in logical pixels.
    pub icon_size: u32,
    pub magnification: bool,
    /// Side of the icon under the cursor, in logical pixels.
    pub magnified_size: u32,
    /// The screen edge the dock sits on. Bottom by default, as on macOS;
    /// never the top, which belongs to the menu bar.
    pub dock_position: DockPosition,
    /// Fixed display interface identity; None preserves automatic edge switching.
    pub dock_monitor: Option<String>,
    /// Distance from the chosen screen edge, in logical pixels.
    pub dock_edge_gap: u32,
    /// How round the dock's corners are, in percent: 0 is square, 100 makes
    /// its ends fully round, 60 (the default) is the macOS dock's.
    pub dock_corner_radius: u32,
    pub dock_density: DockDensity,
    pub dock_auto_hide_speed: DockAutoHideSpeed,
    pub show_start: bool,
    pub show_trash: bool,
    pub show_downloads: bool,
    /// Keep Explorer pinned; otherwise it appears only while its windows are open.
    pub pin_explorer: bool,
    /// Muelle's own start menu, in place of Windows' own.
    pub start_menu: bool,
    /// Where on the dock's display it opens.
    pub start_menu_place: StartMenuPlace,
    /// The Windows key alone opens it.
    pub start_menu_key: bool,
    /// Genie effect when minimizing. On by default; while enabled, the dock
    /// turns off the system's own window transitions (see plan, "Efecto genio").
    pub genie: bool,
    /// How long the genie takes (issue #27). `Normal` is the original speed.
    pub genie_speed: GenieSpeed,
    /// Minimized windows get a live thumbnail in the right section of the
    /// dock. Off by default: they go into their app's icon instead.
    pub show_minimized: bool,
    /// Include shell-cloaked windows from Windows/tiling-WM workspaces.
    /// Off by default to preserve the current-desktop taskbar behavior.
    pub show_other_workspaces: bool,
    /// An app's right-click menu starts with its jump list (pinned and recent
    /// items, tasks), as on the Windows taskbar. Off, the menu has only the
    /// dock's own items and no jump list is read.
    pub jump_lists: bool,
    /// macOS-style bar across the top with the clock and status items.
    pub menu_bar: bool,
    /// Keep the menu bar off screen until the pointer touches the top edge.
    pub menu_bar_auto_hide: bool,
    /// Intelligent hiding of the menu bar, as the dock's (issue #61): it
    /// shows unless the window in front reaches under it. Settings offers it
    /// and `menu_bar_auto_hide` as one choice; auto-hide wins if both are on.
    pub menu_bar_smart_hide: bool,
    /// Show supported AI providers' plan usage in the menu bar.
    pub ai_usage: bool,
    /// Show what is playing (title, controls) in the menu bar. With this and
    /// `ai_usage` off there is no island at all (issue #28).
    pub menu_bar_music: bool,
    /// Visual style and placement of the music and AI usage island in the menu bar.
    pub menu_bar_island_style: IslandStyle,
    /// The notch's panels: black (the default) or frosted glass.
    pub menu_bar_island_material: IslandMaterial,
    /// The notch in pure, solid black in the dark look, for OLED displays;
    /// off, it is dark glass.
    pub menu_bar_oled_notch: bool,
    /// Audio outputs (Windows endpoint ids) left out of the player's output
    /// menu. A list of hidden ones, so a newly plugged device shows at once.
    pub menu_bar_hidden_outputs: Vec<String>,
    /// Synced lyrics in the player (LRCLIB is sent each song's title and
    /// artist).
    pub player_lyrics: bool,
    /// The line being sung, in the menu bar beside the island.
    pub menu_bar_lyrics: bool,
    /// The work timer's icon in the menu bar at all times. Off by default:
    /// it is in the control center, and in the bar while it runs.
    pub menu_bar_timer: bool,
    /// A bell at the right end of the menu bar that opens the Windows
    /// notification center (issue #55). Off by default, so the bar looks as
    /// it always did; the clock opens notifications either way unless
    /// `menu_bar_clock_target` says otherwise.
    pub menu_bar_notifications: bool,
    /// What clicking the clock opens: an app, a shortcut, a document or a URI
    /// (e.g. the Clock app or a calendar). `None` keeps the notification
    /// center and calendar, as on the Windows taskbar.
    pub menu_bar_clock_target: Option<String>,
    /// CPU, memory and network speed in the menu bar (issue #64). Off by
    /// default: off, nothing is sampled; on, every 2 s only while the bar
    /// is on screen.
    pub menu_bar_system_monitor: bool,
    /// The menu bar on every display, as macOS draws it, not only on the
    /// primary one. On by default; the other displays show the same bar,
    /// with the app name dimmed where that app is not.
    pub menu_bar_all_displays: bool,
    /// Opt-in peripheral monitoring. Off means no accessory reader or queries.
    pub accessory_battery: bool,
    /// Weather card; enabled by default.
    pub weather: bool,
    /// A coarse Windows fix obtained by Settings with foreground consent.
    pub weather_location: Option<WeatherLocation>,
    /// City resolved from the automatic fix, never the manual city preference.
    pub weather_auto_city: Option<WeatherCity>,
    pub weather_location_mode: WeatherLocationMode,
    /// An explicit city never replaces the cached Windows location.
    pub weather_city: Option<WeatherCity>,
    /// The dot under apps that have windows open.
    pub show_indicators: bool,
    /// The section of recently used apps that are not pinned.
    pub show_recents: bool,
    /// Icons bounce while the app they open is starting.
    pub bounce_on_open: bool,
    /// The mascot comes out for moments worth it (an AI plan resetting or
    /// running out, the charger, energy saver).
    pub mascot: bool,
    /// Which one: Claude's crab by default, the capybara or Olga the pug.
    pub mascot_character: MascotCharacter,
    /// Keep a lively companion on the visible Dock between events, visiting
    /// the menu bar now and then. On by default; does not prevent automatic
    /// hiding or animate in energy saver.
    pub mascot_always_visible: bool,
    /// The mascot also suggests a break after 90 minutes of work without a
    /// pause. Off by default: a reminder is only welcome when asked for.
    pub mascot_break_reminder: bool,
    /// Settings asks GitHub Releases for a newer version when it opens. The
    /// only network access in Muelle, so it can be turned off.
    pub check_updates: bool,
    /// With `check_updates`: once a day, while the user is away from the
    /// computer, new versions are downloaded and installed without asking.
    pub auto_update: bool,
    /// The glass of the dock, the menu bar and their menus and panels:
    /// `Frosted` or `LiquidGlass`. Older themes read as one of them with a
    /// mode (see `sanitized`).
    pub appearance: Appearance,
    /// Light or dark glass, or `Auto` to follow Windows' mode.
    pub appearance_mode: AppearanceMode,
    /// How see-through the dock and the menu bar are: 0 is solid, 100 is
    /// almost clear, and 50 (the default) is how macOS draws them.
    pub transparency: u32,
    /// A theme of its own for the menu bar and its menus and panels (issue
    /// #54). `None`, the default, gives it the dock's `appearance`.
    pub menu_bar_appearance: Option<Appearance>,
    /// A folder shown at the right of the dock whose contents open as a
    /// menu, with a submenu for each folder inside, like a Windows 10 taskbar
    /// toolbar. Only one: the user arranges the folder as they like.
    pub shortcuts_folder: Option<String>,
    /// Icons the user chose for dock apps, by the app's dock id (its pinned
    /// path, program path or `shell:AppsFolder\…` id): the file name of the
    /// picture Muelle keeps in `%LOCALAPPDATA%\Muelle\custom-icons`. The
    /// dock owns it, so updating or reinstalling the app does not undo it.
    pub custom_icons: BTreeMap<String, String>,
    /// An analogue clock on the desktop, like a macOS widget: above the
    /// wallpaper and its icons, below every window.
    pub desktop_clock: bool,
    pub desktop_clock_size: ClockSize,
    /// Where the user left the clock; `None` is the top right corner of the
    /// primary display. The dock owns it, like `custom_icons`.
    pub desktop_clock_place: Option<ClockPlace>,
    /// The date and the time in large glass numerals on the desktop, as on
    /// the macOS lock screen. It stays where `lock_clock_placement` says.
    pub lock_clock: bool,
    pub lock_clock_style: LockClockStyle,
    /// The glass style's typeface, how thick its strokes are and how much of
    /// the wallpaper shows through it, both in percent.
    pub lock_clock_font: LockClockFont,
    pub lock_clock_weight: u8,
    pub lock_clock_translucency: u8,
    pub lock_clock_placement: LockClockPlacement,
    pub lock_clock_size: ClockSize,
    /// The gallery's wallpapers one after another. Off unless asked for. The
    /// dock changes them, so it goes on with Settings closed.
    pub wallpaper_slideshow: bool,
    /// Minutes each one stays: one of `SLIDESHOW_MINUTES`.
    #[serde(deserialize_with = "slideshow_minutes")]
    pub wallpaper_slideshow_minutes: u32,
    // Retired switches, whose saved values are ignored: the attention
    // indicator follows Windows' own "Show badges on taskbar apps"; icons
    // always bounce for attention; window previews always have a close
    // button.
}

/// Pinned apps the user gathered in one dock icon by dropping one on
/// another. Its `id` stands for it in `pinned`, in its place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[serde(rename_all = "camelCase")]
pub struct DockGroup {
    pub id: String,
    pub apps: Vec<String>,
}

/// Speed of the genie. Three steps, not a slider: a duration in milliseconds
/// would ask the user to guess, and these three cover what anyone asked for.
/// The screen edge the dock sits on: the three macOS offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockPosition {
    Left,
    Right,
    /// Also what an unknown value from a newer version reads as (serde
    /// needs this fallback last).
    #[default]
    #[serde(other)]
    Bottom,
}

/// Which mascot comes out for the moments worth it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MascotCharacter {
    Capybara,
    /// Olga, a pug.
    Olga,
    /// Claude's crab. Also what an unknown value reads as: one from a newer
    /// version, or a mascot this fork removed (the cat, fox, mochi and
    /// girl). Serde needs the fallback variant last.
    #[default]
    #[serde(other)]
    Crab,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GenieSpeed {
    Faster,
    Normal,
    /// Also what an unknown value from a newer version reads as (serde needs
    /// the fallback variant last).
    #[default]
    #[serde(other)]
    Fast,
}

/// How big a clock on the desktop is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockSize {
    Small,
    Large,
    /// Also what an unknown value from a newer version reads as (serde needs
    /// the fallback variant last).
    #[default]
    #[serde(other)]
    Medium,
}

impl ClockSize {
    /// Side of the analogue clock, in logical pixels.
    #[must_use]
    pub const fn side(self) -> u32 {
        match self {
            Self::Small => 120,
            Self::Medium => 160,
            Self::Large => 240,
        }
    }
}

/// What the lock-screen clock is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LockClockStyle {
    /// The cards of a station's departure board, which turn over.
    Flip,
    /// The sun, or the moon, on its way over the time.
    Horizon,
    /// Toy bricks.
    Bricks,
    /// The hour large, and the minutes and the date small beside it.
    Hour,
    /// The hours over the minutes.
    Stack,
    /// The time fills up as the hour passes.
    Passing,
    /// A mark for every minute of the hour around the time.
    Ring,
    /// Signs of frosted glass that lie over each other.
    Layers,
    /// Numerals much taller than they are wide.
    Tall,
    /// Numerals of frosted glass.
    Frosted,
    /// Numerals of clear glass, as on macOS. Also what a style that is gone
    /// becomes: neon, stars and tide.
    #[default]
    #[serde(other)]
    Glass,
}

impl LockClockStyle {
    /// Whether the numerals are cut from glass: in a typeface, as thick and as
    /// clear as the user wants them.
    #[must_use]
    pub const fn is_glass(self) -> bool {
        matches!(self, Self::Glass | Self::Frosted)
    }

    /// Whether it is written in one plain ink without a shadow: white, or dark
    /// where the wallpaper is bright.
    #[must_use]
    pub const fn is_plain(self) -> bool {
        matches!(
            self,
            Self::Hour | Self::Stack | Self::Passing | Self::Ring | Self::Layers | Self::Tall
        )
    }
}

/// The typeface of the lock-screen clock's glass styles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LockClockFont {
    /// Without serifs, as everywhere on macOS.
    Standard,
    /// With round ends.
    Rounded,
    /// With serifs, and thin where it lies flat.
    Serif,
    /// With thick, square serifs.
    Slab,
    /// Two rails along every stroke.
    Rails,
    /// Cut like a stencil.
    #[default]
    #[serde(other)]
    Stencil,
}

impl LockClockFont {
    pub const ALL: [Self; 6] = [
        Self::Standard,
        Self::Rounded,
        Self::Stencil,
        Self::Serif,
        Self::Slab,
        Self::Rails,
    ];
}

/// As thick, and as clear, as the clock of the macOS lock screen.
pub const DEFAULT_LOCK_CLOCK_WEIGHT: u8 = 75;
pub const DEFAULT_LOCK_CLOCK_TRANSLUCENCY: u8 = 60;

/// How long the slideshow can leave each wallpaper, in minutes.
pub const SLIDESHOW_MINUTES: [u32; 5] = [5, 15, 30, 45, 60];
pub const DEFAULT_SLIDESHOW_MINUTES: u32 = 30;

fn nearest_slideshow_minutes(minutes: f64) -> u32 {
    let away = |choice: u32| (f64::from(choice) - minutes).abs();
    SLIDESHOW_MINUTES
        .into_iter()
        .min_by(|a, b| away(*a).total_cmp(&away(*b)))
        .unwrap_or(DEFAULT_SLIDESHOW_MINUTES)
}

/// Whatever the file says must not cost the user the rest of it: a number
/// becomes the nearest choice, and anything else the default.
fn slideshow_minutes<'de, D: serde::Deserializer<'de>>(value: D) -> Result<u32, D::Error> {
    let value = serde_json::Value::deserialize(value)?;
    Ok(value
        .as_f64()
        .map_or(DEFAULT_SLIDESHOW_MINUTES, nearest_slideshow_minutes))
}

/// Where the start menu opens on the dock's display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartMenuPlace {
    /// In the middle of the display.
    Center,
    /// Right above the dock, or beside one on a side.
    #[default]
    #[serde(other)]
    Dock,
}

/// Where the lock-screen clock is on the primary display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LockClockPlacement {
    /// In the middle of the upper part, where macOS has it.
    Top,
    BottomLeft,
    BottomRight,
    /// A little over the middle of the display.
    #[default]
    #[serde(other)]
    Center,
}

/// Where the desktop clock is: on which display, and how far from the edges
/// of its work area that are nearest. So it keeps its corner when the
/// resolution, the scale or the clock's own size changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[serde(rename_all = "camelCase")]
pub struct ClockPlace {
    /// Display interface identity, as `Config::dock_monitor`; the primary
    /// display while it is missing or not connected.
    pub display: Option<String>,
    pub x: ClockGap,
    pub y: ClockGap,
}

/// A distance along one axis, in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[serde(rename_all = "camelCase")]
pub struct ClockGap {
    pub from: ClockEdge,
    /// Not used when centred.
    pub gap: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockEdge {
    /// The right or bottom edge.
    End,
    Center,
    /// The left or top edge.
    #[default]
    #[serde(other)]
    Start,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockDensity {
    Compact,
    Spacious,
    #[default]
    #[serde(other)]
    Normal,
}

impl DockDensity {
    /// Icon spacing and inner padding, in logical pixels, independent of icon size.
    #[must_use]
    pub const fn spacing(self) -> (f32, f32) {
        match self {
            Self::Compact => (8.0, 6.0),
            Self::Normal => (12.0, 9.0),
            Self::Spacious => (16.0, 12.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockAutoHideSpeed {
    Smooth,
    Fast,
    #[default]
    #[serde(other)]
    Normal,
}

impl DockAutoHideSpeed {
    /// Frequency of the existing critically damped slide spring; dwell is unchanged.
    #[must_use]
    pub const fn omega(self) -> f32 {
        match self {
            Self::Smooth => 16.0,
            Self::Normal => 24.0,
            Self::Fast => 36.0,
        }
    }
}

impl GenieSpeed {
    /// How long one genie flight lasts, minimizing or restoring.
    #[must_use]
    pub fn seconds(self) -> f32 {
        match self {
            Self::Normal => 0.5,
            Self::Fast => 0.35,
            Self::Faster => 0.25,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IslandStyle {
    /// Compact rounded bubble placed next to the right-side status indicators.
    Bubble,
    /// Centered curved notch hanging from the top of the menu bar.
    #[default]
    #[serde(other)]
    Notch,
}

/// What the notch is made of when it grows into a panel (Music, AI usage).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IslandMaterial {
    /// Frosted glass over the desktop, like the menu bar's other popups.
    Frosted,
    /// Solid black, as the iPhone's Dynamic Island.
    #[default]
    #[serde(other)]
    Black,
}

/// The themes Settings offers, as macOS offers its appearances. Every glass
/// theme falls back to a solid one while Windows has transparency off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
    /// Diffuse glass following Windows' light or dark palette.
    Frosted,
    /// Barely tinted glass with a bright rim. Light content.
    Clear,
    /// Neutral lens-like glass. Older Aurora preferences migrate on read.
    #[serde(rename = "liquidGlass", alias = "aurora")]
    LiquidGlass,
    /// Follow Windows' light or dark mode. Also what a theme added by a newer
    /// version reads as (serde needs this fallback last).
    #[default]
    #[serde(other)]
    Auto,
}

/// Light or dark glass, for either material. `Auto` follows Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    Light,
    Dark,
    /// Also what a mode added by a newer version reads as (serde needs this
    /// fallback last).
    #[default]
    #[serde(other)]
    Auto,
}

impl Appearance {
    /// The theme as the current Settings offers it: frosted or liquid glass,
    /// with the mode an older theme implied. The automatic, light and dark
    /// themes were frosted glass in all but name; Clear was always dark.
    #[must_use]
    pub const fn migrated(self, mode: AppearanceMode) -> (Self, AppearanceMode) {
        match self {
            Self::Auto | Self::Frosted => (Self::Frosted, mode),
            Self::Light => (Self::Frosted, AppearanceMode::Light),
            Self::Dark => (Self::Frosted, AppearanceMode::Dark),
            Self::Clear => (Self::LiquidGlass, AppearanceMode::Dark),
            Self::LiquidGlass => (Self::LiquidGlass, mode),
        }
    }
}

/// See `Config::transparency`.
pub const DEFAULT_TRANSPARENCY: u32 = 50;
pub const MAX_TRANSPARENCY: u32 = 100;

pub const ICON_SIZE_RANGE: (u32, u32) = (24, 96);
pub const DOCK_EDGE_GAP_RANGE: (u32, u32) = (0, 32);
/// See `Config::dock_corner_radius`.
pub const DEFAULT_DOCK_CORNER_RADIUS: u32 = 60;
pub const MAX_DOCK_CORNER_RADIUS: u32 = 100;
pub const MAX_MAGNIFIED_SIZE: u32 = 160;
/// Wider than any display, so only a broken file is changed.
const MAX_CLOCK_GAP: u32 = 20_000;

fn valid_display(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 512 && !id.chars().any(char::is_control)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WeatherLocationMode {
    #[default]
    Auto,
    City,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherCity {
    pub label: String,
    pub latitude_e2: i32,
    pub longitude_e2: i32,
}

impl std::fmt::Debug for WeatherCity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WeatherCity(redacted)")
    }
}

impl WeatherCity {
    pub fn from_degrees(label: String, latitude: f64, longitude: f64) -> Option<Self> {
        let (latitude_e2, longitude_e2) = coarse_weather_coordinates(latitude, longitude)?;
        let city = Self {
            label,
            latitude_e2,
            longitude_e2,
        };
        city.valid().then_some(city)
    }

    pub fn valid(&self) -> bool {
        !self.label.trim().is_empty()
            && self.label.chars().count() <= 160
            && !self.label.chars().any(char::is_control)
            && (-9000..=9000).contains(&self.latitude_e2)
            && (-18000..=18000).contains(&self.longitude_e2)
    }
}

/// Approximate location only. No precise coordinate, location history or
/// device identifier is kept. The timestamp is the Windows fix's UTC time.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherLocation {
    pub latitude_e2: i32,
    pub longitude_e2: i32,
    pub updated_at: u64,
}

impl std::fmt::Debug for WeatherLocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WeatherLocation(approximate, redacted)")
    }
}

impl WeatherLocation {
    pub fn from_degrees(latitude: f64, longitude: f64, updated_at: u64) -> Option<Self> {
        let (latitude_e2, longitude_e2) = coarse_weather_coordinates(latitude, longitude)?;
        let location = Self {
            latitude_e2,
            longitude_e2,
            updated_at,
        };
        location.valid().then_some(location)
    }

    pub fn valid(self) -> bool {
        (-9000..=9000).contains(&self.latitude_e2)
            && (-18000..=18000).contains(&self.longitude_e2)
            && self.updated_at > 0
            && self.updated_at < 253_402_300_800
    }
}

fn coarse_weather_coordinates(latitude: f64, longitude: f64) -> Option<(i32, i32)> {
    (latitude.is_finite()
        && longitude.is_finite()
        && (-90.0..=90.0).contains(&latitude)
        && (-180.0..=180.0).contains(&longitude))
    .then(|| {
        (
            (latitude * 100.0).round() as i32,
            (longitude * 100.0).round() as i32,
        )
    })
}

impl Config {
    pub fn display_weather_city(&self) -> Option<&WeatherCity> {
        match self.weather_location_mode {
            WeatherLocationMode::City => self.weather_city.as_ref(),
            WeatherLocationMode::Auto => self.weather_auto_city.as_ref().filter(|city| {
                self.weather_location.is_some_and(|loc| {
                    loc.latitude_e2 == city.latitude_e2 && loc.longitude_e2 == city.longitude_e2
                })
            }),
        }
    }

    pub fn selected_weather_city(&self) -> Option<&WeatherCity> {
        (self.weather_location_mode == WeatherLocationMode::City)
            .then_some(self.weather_city.as_ref())
            .flatten()
    }

    pub fn weather_coordinates(&self) -> Option<(i32, i32)> {
        match self.weather_location_mode {
            WeatherLocationMode::Auto => self
                .weather_location
                .map(|loc| (loc.latitude_e2, loc.longitude_e2)),
            WeatherLocationMode::City => self
                .weather_city
                .as_ref()
                .map(|city| (city.latitude_e2, city.longitude_e2)),
        }
    }

    /// Either policy needs a reveal strip and leaves maximized windows the full work area.
    pub fn hides_automatically(&self) -> bool {
        self.auto_hide || self.smart_hide
    }

    /// Brings out-of-range values (a hand-edited file) back into range.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.icon_size = self.icon_size.clamp(ICON_SIZE_RANGE.0, ICON_SIZE_RANGE.1);
        self.dock_edge_gap = self
            .dock_edge_gap
            .clamp(DOCK_EDGE_GAP_RANGE.0, DOCK_EDGE_GAP_RANGE.1);
        self.dock_monitor = self.dock_monitor.filter(|id| valid_display(id));
        if let Some(place) = &mut self.desktop_clock_place {
            place.display = place.display.take().filter(|id| valid_display(id));
            for gap in [&mut place.x.gap, &mut place.y.gap] {
                *gap = (*gap).min(MAX_CLOCK_GAP);
            }
        }
        self.magnified_size = self
            .magnified_size
            .clamp(self.icon_size, MAX_MAGNIFIED_SIZE);
        self.shortcuts_folder = self
            .shortcuts_folder
            .map(|folder| folder.trim().to_owned())
            .filter(|folder| !folder.is_empty());
        self.menu_bar_clock_target = self
            .menu_bar_clock_target
            .map(|target| target.trim().to_owned())
            .filter(|target| !target.is_empty());
        // Only plain file names in Muelle's own folder, never a path.
        self.custom_icons.retain(|id, file| {
            !id.trim().is_empty()
                && !file.is_empty()
                && !file.starts_with('.')
                && !file.contains(['\\', '/', ':'])
        });
        self.weather_location = self.weather_location.filter(|location| location.valid());
        self.weather_city = self.weather_city.filter(WeatherCity::valid);
        (self.appearance, self.appearance_mode) = self.appearance.migrated(self.appearance_mode);
        // The menu bar shares the dock's mode; its own theme keeps only the glass.
        self.menu_bar_appearance = self
            .menu_bar_appearance
            .map(|theme| theme.migrated(self.appearance_mode).0);
        self.transparency = self.transparency.min(MAX_TRANSPARENCY);
        self.lock_clock_weight = self.lock_clock_weight.min(100);
        self.lock_clock_translucency = self.lock_clock_translucency.min(100);
        self.wallpaper_slideshow_minutes =
            nearest_slideshow_minutes(f64::from(self.wallpaper_slideshow_minutes));
        self.dock_corner_radius = self.dock_corner_radius.min(MAX_DOCK_CORNER_RADIUS);
        self.weather_auto_city = self.weather_auto_city.filter(|city| {
            city.valid()
                && self.weather_location.is_some_and(|loc| {
                    loc.latitude_e2 == city.latitude_e2 && loc.longitude_e2 == city.longitude_e2
                })
        });
        self
    }

    /// The dock's corner radius as a share of its depth: half of it at 100%.
    #[must_use]
    pub fn dock_roundness(&self) -> f32 {
        self.dock_corner_radius.min(MAX_DOCK_CORNER_RADIUS) as f32 / 200.0
    }

    /// `transparency` as a percentage, whatever the file said.
    #[must_use]
    pub fn transparency_percent(&self) -> u8 {
        u8::try_from(self.transparency.min(MAX_TRANSPARENCY)).unwrap_or(50)
    }

    /// Scale of the icon under the cursor (1.0 = no magnification).
    #[must_use]
    pub fn max_scale(&self) -> f32 {
        if self.magnification {
            self.magnified_size as f32 / self.icon_size as f32
        } else {
            1.0
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            pinned: Vec::new(),
            groups: Vec::new(),
            recent: Vec::new(),
            taskbar_pins: None,
            auto_hide: false,
            smart_hide: true,
            icon_size: 48,
            dock_monitor: None,
            dock_edge_gap: 8,
            dock_corner_radius: DEFAULT_DOCK_CORNER_RADIUS,
            magnification: true,
            dock_position: DockPosition::Bottom,
            dock_density: DockDensity::Normal,
            dock_auto_hide_speed: DockAutoHideSpeed::Normal,
            show_start: true,
            show_trash: true,
            show_downloads: true,
            pin_explorer: true,
            start_menu: true,
            start_menu_place: StartMenuPlace::Dock,
            start_menu_key: true,
            magnified_size: 77,
            genie: true,
            genie_speed: GenieSpeed::Fast,
            show_minimized: false,
            show_other_workspaces: false,
            jump_lists: true,
            menu_bar: true,
            menu_bar_auto_hide: false,
            menu_bar_smart_hide: false,
            ai_usage: true,
            menu_bar_music: true,
            menu_bar_island_style: IslandStyle::Notch,
            menu_bar_island_material: IslandMaterial::Black,
            menu_bar_oled_notch: true,
            menu_bar_hidden_outputs: Vec::new(),
            player_lyrics: true,
            menu_bar_lyrics: true,
            menu_bar_timer: false,
            menu_bar_notifications: false,
            menu_bar_system_monitor: false,
            menu_bar_all_displays: true,
            menu_bar_clock_target: None,
            accessory_battery: false,
            weather: true,
            weather_location: None,
            weather_auto_city: None,
            weather_location_mode: WeatherLocationMode::Auto,
            weather_city: None,
            show_indicators: true,
            show_recents: true,
            bounce_on_open: true,
            mascot: true,
            mascot_character: MascotCharacter::Crab,
            mascot_always_visible: true,
            mascot_break_reminder: false,
            check_updates: true,
            auto_update: true,
            appearance: Appearance::Frosted,
            appearance_mode: AppearanceMode::Auto,
            transparency: DEFAULT_TRANSPARENCY,
            menu_bar_appearance: None,
            shortcuts_folder: None,
            custom_icons: BTreeMap::new(),
            desktop_clock: true,
            desktop_clock_size: ClockSize::Medium,
            desktop_clock_place: None,
            lock_clock: true,
            lock_clock_style: LockClockStyle::Glass,
            lock_clock_font: LockClockFont::Stencil,
            lock_clock_weight: DEFAULT_LOCK_CLOCK_WEIGHT,
            lock_clock_translucency: DEFAULT_LOCK_CLOCK_TRANSLUCENCY,
            lock_clock_placement: LockClockPlacement::Center,
            lock_clock_size: ClockSize::Medium,
            wallpaper_slideshow: false,
            wallpaper_slideshow_minutes: DEFAULT_SLIDESHOW_MINUTES,
        }
    }
}

/// Moves the settings folder from before the app was renamed to Muelle.
pub fn migrate_legacy_folder() {
    let roaming = PathBuf::from(env::var_os("APPDATA").unwrap_or_default());
    let (old, new) = (roaming.join("WinDock"), roaming.join("Muelle"));
    if old.is_dir() && !new.exists() {
        let _ = fs::rename(old, new);
    }
}

#[must_use]
pub fn default_path() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default())
        .join("Muelle")
        .join("config.json")
}

/// Reads the configuration. Returns `Ok(None)` if the file does not exist yet.
pub fn load(path: &Path) -> Result<Option<Config>, ConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(ConfigError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    serde_json::from_str(&text)
        .map(|config: Config| Some(config.sanitized()))
        .map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })
}

/// Replaces the configuration under the same lock used by incremental edits.
pub fn save(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let _lock = lock_for_write(path)?;
    write_config(path, config)
}

/// Reads, changes and publishes one version while other writers wait. Readers
/// can still load the last complete version without acquiring the lock.
pub fn update(
    path: &Path,
    edit: impl FnOnce(Option<Config>) -> Result<Config, ConfigError>,
) -> Result<Config, ConfigError> {
    let _lock = lock_for_write(path)?;
    let config = edit(load(path)?)?.sanitized();
    write_config(path, &config)?;
    Ok(config)
}

/// Updates only preferences explicitly changed in Settings. The roster, the
/// chosen icons and the schema version belong to the dock and may have
/// changed since Settings opened.
pub fn update_preferences(
    path: &Path,
    patch: serde_json::Map<String, serde_json::Value>,
) -> Result<Config, ConfigError> {
    update(path, |saved| {
        let mut fields = serde_json::to_value(saved.unwrap_or_default())?;
        if let Some(fields) = fields.as_object_mut() {
            for (key, value) in patch {
                if fields.contains_key(&key)
                    && !matches!(
                        key.as_str(),
                        "version"
                            | "pinned"
                            | "groups"
                            | "recent"
                            | "taskbarPins"
                            | "customIcons"
                            | "desktopClockPlace"
                    )
                {
                    fields.insert(key, value);
                }
            }
        }
        serde_json::from_value(fields).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })
    })
}

fn lock_for_write(path: &Path) -> Result<File, ConfigError> {
    let io_error = |source| ConfigError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(io_error)?;
    }
    // Lock a separate file so the atomic rename cannot replace the lock.
    // Closing the handle releases it, including when a process exits.
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("json.lock"))
        .map_err(io_error)?;
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) if start.elapsed() < Duration::from_millis(80) => {
                thread::sleep(Duration::from_millis(4));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(io_error(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Ajustes y el dock están guardando la configuración",
                )));
            }
            Err(TryLockError::Error(error)) => return Err(io_error(error)),
        }
    }
}

fn write_config(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let io_error = |source| ConfigError::Io {
        path: path.to_owned(),
        source,
    };
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_string_pretty(config)?).map_err(io_error)?;
    fs::rename(&temporary, path).map_err(io_error)
}

#[cfg(test)]
mod tests {
    #[test]
    fn automatic_city_tracks_its_fix_without_overriding_the_manual_city()
    -> Result<(), serde_json::Error> {
        let mut config: super::Config = serde_json::from_str(
            r#"{
            "weatherLocation":{"latitudeE2":-1205,"longitudeE2":-7704,"updatedAt":1},
            "weatherAutoCity":{"label":"Lima","latitudeE2":-1205,"longitudeE2":-7704},
            "weatherCity":{"label":"Lisboa","latitudeE2":3872,"longitudeE2":-914}
        }"#,
        )?;
        assert_eq!(
            config
                .display_weather_city()
                .map(|city| city.label.as_str()),
            Some("Lima")
        );
        config.weather_location_mode = super::WeatherLocationMode::City;
        assert_eq!(
            config
                .display_weather_city()
                .map(|city| city.label.as_str()),
            Some("Lisboa")
        );
        config.weather_location_mode = super::WeatherLocationMode::Auto;
        config.weather_location = super::WeatherLocation::from_degrees(1.0, 1.0, 2);
        assert!(
            config.display_weather_city().is_none(),
            "moving must never retain the wrong city name"
        );
        let config = config.sanitized();
        assert!(config.weather_auto_city.is_none());
        assert_eq!(
            config.weather_city.as_ref().map(|city| city.label.as_str()),
            Some("Lisboa")
        );
        assert!(!format!("{config:?}").contains("Lisboa"));
        Ok(())
    }
    #[test]
    fn weather_city_is_explicit_preserves_auto_fix_and_validates_saved_data()
    -> Result<(), serde_json::Error> {
        let mut config: super::Config = serde_json::from_str("{}")?;
        assert_eq!(
            config.weather_location_mode,
            super::WeatherLocationMode::Auto
        );
        config.weather_location = super::WeatherLocation::from_degrees(38.72, -9.14, 1);
        let automatic = config.weather_coordinates();
        config.weather_city = Some(super::WeatherCity {
            label: "Lima, Perú".into(),
            latitude_e2: -1205,
            longitude_e2: -7704,
        });
        assert_eq!(config.weather_coordinates(), automatic);
        assert!(config.selected_weather_city().is_none());
        config.weather_location_mode = super::WeatherLocationMode::City;
        assert_eq!(config.weather_coordinates(), Some((-1205, -7704)));
        let round_trip: super::Config = serde_json::from_str(&serde_json::to_string(&config)?)?;
        assert_eq!(config, round_trip);
        config.weather_location_mode = super::WeatherLocationMode::Auto;
        assert_eq!(config.weather_coordinates(), automatic);
        if let Some(city) = config.weather_city.as_mut() {
            city.label.push('\n');
        }
        config = config.sanitized();
        assert!(config.weather_city.is_none());
        config.weather_location_mode = super::WeatherLocationMode::City;
        assert!(
            config.weather_coordinates().is_none(),
            "manual mode never falls back to Windows"
        );
        assert!(!format!("{config:?}").contains("1205"));
        Ok(())
    }
    #[test]
    fn weather_is_enabled_by_default_and_saves_only_a_valid_coarse_fix()
    -> Result<(), serde_json::Error> {
        let older: super::Config = serde_json::from_str("{}")?;
        assert!(older.weather && older.weather_location.is_none());
        let disabled: super::Config = serde_json::from_str(r#"{"weather":false}"#)?;
        assert!(!disabled.weather);
        let location = super::WeatherLocation::from_degrees(38.72237, -9.13931, 1_795_680_000);
        let Some(location) = location else {
            panic!("valid weather coordinate");
        };
        assert_eq!(location.latitude_e2, 3872);
        assert_eq!(location.longitude_e2, -914);
        assert!(!format!("{location:?}").contains("3872"));
        assert!(super::WeatherLocation::from_degrees(f64::NAN, 0.0, 1).is_none());
        let invalid: super::Config = serde_json::from_str(
            r#"{"weather":true,"weatherLocation":{"latitudeE2":9001,"longitudeE2":0,"updatedAt":1}}"#,
        )?;
        assert!(invalid.sanitized().weather_location.is_none());
        Ok(())
    }
    use super::*;

    #[test]
    fn retired_bluetooth_visibility_does_not_override_system_status()
    -> Result<(), serde_json::Error> {
        for old in [false, true] {
            let config: Config = serde_json::from_value(
                serde_json::json!({"menuBarBluetooth": old, "showStart": false}),
            )?;
            assert!(!config.show_start);
            assert!(
                serde_json::to_value(config)?
                    .get("menuBarBluetooth")
                    .is_none()
            );
        }
        Ok(())
    }

    #[test]
    fn other_workspaces_are_opt_in_and_preserved_when_saving() -> Result<(), serde_json::Error> {
        let legacy: Config = serde_json::from_str("{}")?;
        assert!(!legacy.show_other_workspaces);
        let enabled: Config = serde_json::from_str(r#"{"showOtherWorkspaces":true}"#)?;
        let restored: Config = serde_json::from_str(&serde_json::to_string(&enabled)?)?;
        assert!(restored.show_other_workspaces);
        Ok(())
    }

    #[test]
    fn new_installs_use_intelligent_hiding_and_existing_modes_are_preserved()
    -> Result<(), serde_json::Error> {
        let fresh = Config::default();
        assert!(!fresh.auto_hide && fresh.smart_hide);
        let round_trip: Config = serde_json::from_str(&serde_json::to_string(&fresh)?)?;
        assert_eq!(round_trip, fresh);
        for (json, auto, smart) in [
            (r#"{}"#, false, false),
            (r#"{"autoHide":false}"#, false, false),
            (r#"{"autoHide":true}"#, true, false),
            (r#"{"auto_hide":true}"#, true, false),
            (r#"{"autoHide":false,"smartHide":false}"#, false, false),
            (r#"{"autoHide":false,"smartHide":true}"#, false, true),
            (r#"{"autoHide":true,"smartHide":true}"#, true, true),
        ] {
            let existing: Config = serde_json::from_str(json)?;
            assert_eq!(
                (existing.auto_hide, existing.smart_hide),
                (auto, smart),
                "{json}"
            );
        }
        Ok(())
    }

    #[test]
    fn legacy_visible_mode_and_retired_banner_preferences_are_preserved()
    -> Result<(), serde_json::Error> {
        let old: Config = serde_json::from_value(serde_json::json!({
            "notifications": true, "notificationPosition": "top-right",
            "notificationDuration": 5, "notificationDnd": true,
            "notificationBadges": false, "autoHide": false,
            "notificationBounce": false, "showPreviewCloseButton": false
        }))?;
        assert!(!old.smart_hide && !old.hides_automatically());
        let saved = serde_json::to_value(&old)?;
        assert!(saved.get("notifications").is_none());
        assert!(saved.get("notificationBadges").is_none());
        assert!(saved.get("notificationBounce").is_none());
        assert!(saved.get("showPreviewCloseButton").is_none());
        assert_eq!(saved.get("smartHide"), Some(&serde_json::json!(false)));
        Ok(())
    }

    #[test]
    fn explicitly_enabled_intelligent_hiding_survives_round_trip() -> Result<(), serde_json::Error>
    {
        let enabled: Config = serde_json::from_str(r#"{"smartHide":true,"autoHide":false}"#)?;
        let restored: Config = serde_json::from_str(&serde_json::to_string(&enabled)?)?;
        assert!(restored.smart_hide && restored.hides_automatically());
        Ok(())
    }

    #[test]
    fn a_config_from_before_the_desktop_clock_should_show_it_in_its_corner()
    -> Result<(), serde_json::Error> {
        let older: Config = serde_json::from_str(r#"{"iconSize":64}"#)?;
        assert!(older.desktop_clock);
        assert_eq!(older.desktop_clock_size, ClockSize::Medium);
        assert_eq!(older.desktop_clock_place, None);
        let newer: Config =
            serde_json::from_str(r#"{"desktopClock":false,"desktopClockSize":"huge"}"#)?;
        assert!(!newer.desktop_clock);
        assert_eq!(newer.desktop_clock_size, ClockSize::Medium);
        Ok(())
    }

    #[test]
    fn a_place_for_the_desktop_clock_should_survive_saving_and_mend_what_is_broken()
    -> Result<(), serde_json::Error> {
        let config: Config = serde_json::from_str(
            r#"{"desktopClockSize":"large","desktopClockPlace":
                {"display":"monitor-b","x":{"from":"end","gap":60},"y":{"from":"center"}}}"#,
        )?;
        let place = ClockPlace {
            display: Some("monitor-b".into()),
            x: ClockGap {
                from: ClockEdge::End,
                gap: 60,
            },
            y: ClockGap {
                from: ClockEdge::Center,
                gap: 0,
            },
        };
        assert_eq!(config.desktop_clock_place.as_ref(), Some(&place));
        let restored: Config = serde_json::from_str(&serde_json::to_string(&config)?)?;
        assert_eq!(restored.sanitized(), config.sanitized());

        let broken: Config = serde_json::from_str(
            r#"{"desktopClockPlace":
                {"display":"  ","x":{"from":"middle","gap":4000000000}}}"#,
        )?;
        let mended = broken.sanitized().desktop_clock_place.unwrap_or_default();
        assert_eq!(mended.display, None);
        assert_eq!((mended.x.from, mended.x.gap), (ClockEdge::Start, 20_000));
        assert_eq!(mended.y, ClockGap::default());
        Ok(())
    }

    #[test]
    fn the_wallpaper_slideshow_should_be_off_until_asked_for() -> Result<(), serde_json::Error> {
        let older: Config = serde_json::from_str(r#"{"iconSize":64}"#)?;
        assert!(!older.wallpaper_slideshow && !Config::default().wallpaper_slideshow);
        assert_eq!(older.wallpaper_slideshow_minutes, 30);
        for minutes in SLIDESHOW_MINUTES {
            let chosen: Config = serde_json::from_value(serde_json::json!({
                "wallpaperSlideshow": true, "wallpaperSlideshowMinutes": minutes
            }))?;
            let restored: Config = serde_json::from_str(&serde_json::to_string(&chosen)?)?;
            let restored = restored.sanitized();
            assert!(restored.wallpaper_slideshow);
            assert_eq!(restored.wallpaper_slideshow_minutes, minutes);
        }
        Ok(())
    }

    #[test]
    fn an_unexpected_slideshow_interval_should_not_cost_the_rest_of_the_file()
    -> Result<(), serde_json::Error> {
        for (written, minutes) in [
            ("0", 5),
            ("-3", 5),
            ("7", 5),
            ("22.6", 30),
            ("999999999999", 60),
            ("\"soon\"", 30),
            ("null", 30),
            ("[5]", 30),
        ] {
            let config: Config = serde_json::from_str(&format!(
                r#"{{"iconSize":64,"wallpaperSlideshow":true,"wallpaperSlideshowMinutes":{written}}}"#
            ))?;
            assert_eq!(config.wallpaper_slideshow_minutes, minutes, "{written}");
            assert!(config.icon_size == 64 && config.wallpaper_slideshow);
        }
        let edited = Config {
            wallpaper_slideshow_minutes: 50,
            ..Config::default()
        };
        assert_eq!(edited.sanitized().wallpaper_slideshow_minutes, 45);
        Ok(())
    }

    #[test]
    fn every_lock_clock_style_should_be_read_back_by_its_name() {
        let styles = [
            ("glass", LockClockStyle::Glass),
            ("frosted", LockClockStyle::Frosted),
            ("flip", LockClockStyle::Flip),
            ("horizon", LockClockStyle::Horizon),
            ("bricks", LockClockStyle::Bricks),
            ("hour", LockClockStyle::Hour),
            ("stack", LockClockStyle::Stack),
            ("passing", LockClockStyle::Passing),
            ("ring", LockClockStyle::Ring),
            ("layers", LockClockStyle::Layers),
            ("tall", LockClockStyle::Tall),
        ];
        for (index, (name, style)) in styles.into_iter().enumerate() {
            let json = format!("\"{name}\"");
            assert_eq!(serde_json::to_string(&style).ok(), Some(json.clone()));
            assert_eq!(serde_json::from_str(&json).ok(), Some(style));
            // The glass ones have choices of their own, the plain ones one ink.
            assert_eq!(style.is_plain(), index >= 5, "{name}");
        }
    }

    #[test]
    fn a_config_from_before_the_lock_clock_should_show_it_in_the_middle()
    -> Result<(), serde_json::Error> {
        let older: Config = serde_json::from_str("{}")?;
        assert!(older.lock_clock);
        assert_eq!(older.lock_clock_style, LockClockStyle::Glass);
        assert_eq!(older.lock_clock_placement, LockClockPlacement::Center);
        assert_eq!(older.lock_clock_size, ClockSize::Medium);
        let chosen: Config = serde_json::from_str(
            r#"{"lockClock":false,"lockClockPlacement":"bottomLeft","lockClockStyle":"frosted"}"#,
        )?;
        assert!(!chosen.lock_clock);
        assert_eq!(chosen.lock_clock_style, LockClockStyle::Frosted);
        assert_eq!(chosen.lock_clock_placement, LockClockPlacement::BottomLeft);
        for gone in ["neon", "stars", "tide"] {
            let older: Config = serde_json::from_str(&format!(
                r#"{{"lockClockStyle":"{gone}","lockClockSize":"small"}}"#
            ))?;
            assert_eq!(older.lock_clock_style, LockClockStyle::Glass, "{gone}");
            assert_eq!(older.lock_clock_size, ClockSize::Small, "{gone}");
        }
        let unknown: Config =
            serde_json::from_str(r#"{"lockClockPlacement":"ceiling","lockClockStyle":"cheese"}"#)?;
        assert_eq!(unknown.lock_clock_style, LockClockStyle::Glass);
        assert_eq!(unknown.lock_clock_placement, LockClockPlacement::Center);
        Ok(())
    }

    #[test]
    fn the_glass_clock_should_keep_its_typeface_and_stay_within_its_sliders()
    -> Result<(), serde_json::Error> {
        let older: Config = serde_json::from_str("{}")?;
        assert_eq!(older.lock_clock_font, LockClockFont::Stencil);
        assert_eq!(older.lock_clock_weight, DEFAULT_LOCK_CLOCK_WEIGHT);
        assert_eq!(
            older.lock_clock_translucency,
            DEFAULT_LOCK_CLOCK_TRANSLUCENCY
        );
        let chosen = serde_json::from_str::<Config>(
            r#"{"lockClockFont":"serif","lockClockWeight":200,"lockClockTranslucency":0}"#,
        )?
        .sanitized();
        assert_eq!(chosen.lock_clock_font, LockClockFont::Serif);
        assert_eq!(chosen.lock_clock_weight, 100);
        assert_eq!(chosen.lock_clock_translucency, 0);
        let unknown: Config = serde_json::from_str(r#"{"lockClockFont":"comic"}"#)?;
        assert_eq!(unknown.lock_clock_font, LockClockFont::Stencil);
        Ok(())
    }

    #[test]
    fn settings_should_switch_the_desktop_clock_but_never_move_it() -> Result<(), ConfigError> {
        let path = scratch("clock-place");
        let place = ClockPlace {
            display: Some("monitor-b".into()),
            ..ClockPlace::default()
        };
        save(
            &path,
            &Config {
                desktop_clock_place: Some(place.clone()),
                ..Config::default()
            },
        )?;
        let patch = serde_json::Map::from_iter([
            ("desktopClock".to_owned(), serde_json::json!(false)),
            ("desktopClockSize".to_owned(), serde_json::json!("small")),
            ("desktopClockPlace".to_owned(), serde_json::Value::Null),
        ]);
        let saved = update_preferences(&path, patch)?;
        assert!(!saved.desktop_clock);
        assert_eq!(saved.desktop_clock_size, ClockSize::Small);
        assert_eq!(saved.desktop_clock_place, Some(place));
        Ok(())
    }

    #[test]
    fn older_configs_keep_the_original_dock_defaults() -> Result<(), serde_json::Error> {
        let config: Config = serde_json::from_str(r#"{"iconSize":64}"#)?;
        assert!(
            config.show_start && config.show_trash && config.show_downloads && config.pin_explorer
        );
        assert!(config.start_menu && config.start_menu_key);
        assert_eq!(config.start_menu_place, StartMenuPlace::Dock);
        assert_eq!(config.dock_density.spacing(), (12.0, 9.0));
        assert_eq!(config.dock_auto_hide_speed.omega(), 24.0);
        Ok(())
    }

    #[test]
    fn dock_preferences_round_trip_and_unknown_presets_fall_back() -> Result<(), serde_json::Error>
    {
        let config: Config = serde_json::from_str(
            r#"{
            "showStart":false,"showTrash":false,"showDownloads":false,"pinExplorer":false,
            "startMenu":false,"startMenuKey":false,"startMenuPlace":"center",
            "dockDensity":"compact","dockAutoHideSpeed":"fast"
        }"#,
        )?;
        assert!(
            !config.show_start
                && !config.show_trash
                && !config.show_downloads
                && !config.pin_explorer
        );
        assert!(!config.start_menu && !config.start_menu_key);
        assert_eq!(config.start_menu_place, StartMenuPlace::Center);
        assert_eq!(config.dock_density.spacing(), (8.0, 6.0));
        assert_eq!(config.dock_auto_hide_speed.omega(), 36.0);
        assert_eq!(
            serde_json::from_str::<Config>(&serde_json::to_string(&config)?)?,
            config
        );
        let unknown: Config = serde_json::from_str(
            r#"{"dockDensity":"future","dockAutoHideSpeed":"future","startMenuPlace":"future"}"#,
        )?;
        assert_eq!(unknown.start_menu_place, StartMenuPlace::Dock);
        assert_eq!(unknown.dock_density, DockDensity::Normal);
        assert_eq!(unknown.dock_auto_hide_speed, DockAutoHideSpeed::Normal);
        Ok(())
    }

    fn scratch(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("muelle-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder.join("config.json")
    }

    #[test]
    fn load_should_return_none_when_file_is_missing() {
        assert_eq!(load(&scratch("missing")).ok(), Some(None));
    }

    #[test]
    fn save_then_load_should_round_trip() {
        let path = scratch("round-trip");
        let config = Config {
            pinned: vec!["explorer".into()],
            ..Config::default()
        };
        save(&path, &config).ok();
        assert_eq!(load(&path).ok(), Some(Some(config)));
    }

    #[test]
    fn settings_patch_keeps_dock_edits_made_since_opening() -> Result<(), ConfigError> {
        let path = scratch("settings-patch");
        let initial = Config::default();
        save(&path, &initial)?;
        update(&path, |saved| {
            let mut config = saved.unwrap_or_default();
            config.auto_hide = true;
            config.pinned.push("browser".into());
            Ok(config)
        })?;
        let patch = serde_json::Map::from_iter([
            ("iconSize".into(), 64.into()),
            ("pinned".into(), serde_json::Value::Array(Vec::new())),
        ]);
        let saved = update_preferences(&path, patch)?;
        assert!(saved.auto_hide);
        assert_eq!(saved.pinned, ["browser"]);
        assert_eq!(saved.icon_size, 64);
        Ok(())
    }

    #[test]
    fn accessory_monitoring_is_opt_in_and_its_preference_round_trips() -> Result<(), ConfigError> {
        let path = scratch("accessory-monitoring");
        assert!(!Config::default().accessory_battery);
        for enabled in [true, false] {
            let saved = update_preferences(
                &path,
                serde_json::Map::from_iter([("accessoryBattery".into(), enabled.into())]),
            )?;
            assert_eq!(saved.accessory_battery, enabled);
            assert_eq!(
                load(&path)?.map(|config| config.accessory_battery),
                Some(enabled)
            );
        }
        Ok(())
    }

    #[test]
    fn retired_status_overrides_are_ignored_without_changing_other_preferences()
    -> Result<(), ConfigError> {
        let path = scratch("retired-status-overrides");
        save(&path, &Config::default())?;
        for old in [serde_json::Value::Null, false.into(), true.into()] {
            let mut patch = serde_json::Map::from_iter([
                ("menuBarSearch".into(), old.clone()),
                ("menuBarTaskView".into(), old.clone()),
                ("menuBarWidgets".into(), old.clone()),
                ("menuBarBatteryPercent".into(), old),
                ("showStart".into(), false.into()),
                ("accessoryBattery".into(), true.into()),
            ]);
            // Exercise loading an existing file, then saving a Settings patch.
            fs::write(&path, serde_json::to_vec(&patch)?).map_err(|source| ConfigError::Io {
                path: path.clone(),
                source,
            })?;
            let loaded = load(&path)?.unwrap_or_default();
            assert!(!loaded.show_start && loaded.accessory_battery);
            patch.insert("iconSize".into(), 64.into());
            let saved = update_preferences(&path, patch)?;
            assert!(!saved.show_start && saved.accessory_battery);
            assert_eq!(saved.icon_size, 64);
            let json = serde_json::to_value(load(&path)?.unwrap_or_default())?;
            for key in [
                "menuBarSearch",
                "menuBarTaskView",
                "menuBarWidgets",
                "menuBarBatteryPercent",
            ] {
                assert!(json.get(key).is_none(), "retired override {key}");
            }
        }
        Ok(())
    }

    #[test]
    fn settings_patch_keeps_the_dock_groups() -> Result<(), ConfigError> {
        let path = scratch("settings-patch-groups");
        let group = DockGroup {
            id: "muelle:group:1".into(),
            apps: vec!["a".into(), "b".into()],
        };
        save(
            &path,
            &Config {
                pinned: vec![group.id.clone()],
                groups: vec![group.clone()],
                ..Config::default()
            },
        )?;
        let patch = serde_json::Map::from_iter([
            ("iconSize".into(), 64.into()),
            ("groups".into(), serde_json::Value::Array(Vec::new())),
        ]);
        let saved = update_preferences(&path, patch)?;
        assert_eq!(saved.groups, [group]);
        assert_eq!(saved.icon_size, 64);
        Ok(())
    }

    #[test]
    fn settings_patch_keeps_the_chosen_icons() -> Result<(), ConfigError> {
        let path = scratch("settings-patch-icons");
        let icons = BTreeMap::from([(r"C:\Apps\Notes.exe".to_owned(), "1-a.png".to_owned())]);
        save(
            &path,
            &Config {
                custom_icons: icons.clone(),
                ..Config::default()
            },
        )?;
        let patch = serde_json::Map::from_iter([
            ("iconSize".into(), 64.into()),
            ("customIcons".into(), serde_json::json!({})),
        ]);
        let saved = update_preferences(&path, patch)?;
        assert_eq!(saved.custom_icons, icons);
        assert_eq!(saved.icon_size, 64);
        Ok(())
    }

    #[test]
    fn chosen_icons_name_only_files_in_muelles_folder() -> Result<(), serde_json::Error> {
        let config: Config = serde_json::from_str(
            r#"{"customIcons":{
                "C:\\Apps\\Notes.exe":"1-a.png",
                "shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App":"2-b.png",
                "C:\\Apps\\Away.exe":"..\\..\\secret.png",
                "C:\\Apps\\Drive.exe":"D:\\icon.png",
                "C:\\Apps\\Empty.exe":"",
                " ":"3-c.png"
            }}"#,
        )?;
        let kept: Vec<String> = config.sanitized().custom_icons.into_values().collect();
        assert_eq!(kept, ["1-a.png", "2-b.png"]);
        Ok(())
    }

    #[test]
    fn a_busy_writer_keeps_the_last_complete_configuration() -> Result<(), ConfigError> {
        let path = scratch("write-contention");
        let original = Config::default();
        save(&path, &original)?;
        let _writer = lock_for_write(&path)?;
        let result = update(&path, |_| panic!("contending writer cannot edit"));
        assert!(
            matches!(result, Err(ConfigError::Io { source, .. }) if source.kind() == io::ErrorKind::WouldBlock)
        );
        assert_eq!(load(&path)?, Some(original));
        Ok(())
    }

    #[test]
    fn load_fills_missing_fields_and_preserves_legacy_visibility() {
        let path = scratch("partial");
        save(&path, &Config::default()).ok();
        fs::write(&path, "{}").ok();
        assert_eq!(
            load(&path).ok(),
            Some(Some(Config {
                smart_hide: false,
                ..Config::default()
            }))
        );
    }

    #[test]
    fn load_should_give_older_files_the_new_behavior_defaults() {
        let path = scratch("before-behavior");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"version":1,"iconSize":56}"#).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert_eq!(config.icon_size, 56);
        assert!(config.show_indicators && config.show_recents && config.bounce_on_open);
        assert!(config.check_updates);
        // Files from before automatic updates get them, like new installs.
        assert!(config.auto_update);
        assert!(config.ai_usage);
        assert!(config.menu_bar_music);
        assert!(!config.accessory_battery);
        assert!(!config.show_minimized);
        assert!(config.jump_lists);
    }

    #[test]
    fn load_should_read_dock_groups() {
        let path = scratch("groups");
        save(&path, &Config::default()).ok();
        fs::write(
            &path,
            r#"{"pinned":["a","muelle:group:1"],"groups":[{"id":"muelle:group:1","apps":["b","c"]}]}"#,
        )
        .ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert_eq!(
            config.groups,
            [DockGroup {
                id: "muelle:group:1".into(),
                apps: vec!["b".into(), "c".into()],
            }]
        );
    }

    #[test]
    fn load_should_read_show_minimized() {
        let path = scratch("show-minimized");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"showMinimized":true}"#).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert!(config.show_minimized);
    }

    #[test]
    fn load_should_read_turned_off_update_checks() {
        let path = scratch("no-update-checks");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"checkUpdates":false}"#).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert!(!config.check_updates);
    }

    #[test]
    fn load_should_read_the_behavior_settings() {
        let path = scratch("behavior");
        save(&path, &Config::default()).ok();
        fs::write(
            &path,
            r#"{"activeAppClick":"nothing","showRecents":false,"bounceOnOpen":false}"#,
        )
        .ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert!(!config.show_recents && !config.bounce_on_open);
    }

    #[test]
    fn load_should_leave_out_the_language_of_older_versions() {
        let path = scratch("older-language");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"language":"fr","iconSize":56}"#).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert_eq!(config.icon_size, 56);
        save(&path, &config).ok();
        let saved = fs::read_to_string(&path).unwrap_or_default();
        assert!(saved.contains("iconSize") && !saved.contains("language"));
    }

    #[test]
    fn load_should_read_the_shortcuts_folder() {
        let path = scratch("shortcuts-folder");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"shortcutsFolder":"D:\\Racc"}"#).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert_eq!(config.shortcuts_folder.as_deref(), Some(r"D:\Racc"));
    }

    #[test]
    fn sanitized_should_forget_a_blank_shortcuts_folder() {
        let config = Config {
            shortcuts_folder: Some("  ".into()),
            ..Config::default()
        };
        assert_eq!(config.sanitized().shortcuts_folder, None);
    }

    #[test]
    fn the_menu_bar_stays_visible_unless_another_mode_is_chosen() -> Result<(), serde_json::Error> {
        let fresh = Config::default();
        assert!(!fresh.menu_bar_auto_hide && !fresh.menu_bar_smart_hide);
        let older: Config = serde_json::from_str(r#"{"menuBarAutoHide":true}"#)?;
        assert!(older.menu_bar_auto_hide && !older.menu_bar_smart_hide);
        let chosen: Config = serde_json::from_str(r#"{"menuBarSmartHide":true}"#)?;
        assert!(chosen.menu_bar_smart_hide);
        Ok(())
    }

    #[test]
    fn the_crab_is_the_mascot_unless_another_is_chosen() -> Result<(), serde_json::Error> {
        assert_eq!(Config::default().mascot_character, MascotCharacter::Crab);
        assert!(!Config::default().mascot_break_reminder);
        let older: Config = serde_json::from_str("{}")?;
        assert_eq!(older.mascot_character, MascotCharacter::Crab);
        assert!(older.mascot_always_visible);
        let quiet: Config = serde_json::from_str(r#"{"mascotAlwaysVisible":false}"#)?;
        assert!(!quiet.mascot_always_visible);
        let capybara: Config = serde_json::from_str(r#"{"mascotCharacter":"capybara"}"#)?;
        assert_eq!(capybara.mascot_character, MascotCharacter::Capybara);
        let olga: Config = serde_json::from_str(r#"{"mascotCharacter":"olga"}"#)?;
        assert_eq!(olga.mascot_character, MascotCharacter::Olga);
        // The pets this fork removed come back as the crab.
        for gone in ["cat", "fox", "mochi", "girl"] {
            let old: Config = serde_json::from_str(&format!(r#"{{"mascotCharacter":"{gone}"}}"#))?;
            assert_eq!(old.mascot_character, MascotCharacter::Crab, "{gone}");
        }
        // A mascot added by a newer version falls back to the crab.
        let newer: Config = serde_json::from_str(r#"{"mascotCharacter":"owl"}"#)?;
        assert_eq!(newer.mascot_character, MascotCharacter::Crab);
        assert_eq!(serde_json::to_value(MascotCharacter::Olga)?, "olga");
        Ok(())
    }

    #[test]
    fn the_menu_bar_is_on_every_display_unless_turned_off() -> Result<(), serde_json::Error> {
        assert!(Config::default().menu_bar_all_displays);
        let older: Config = serde_json::from_str("{}")?;
        assert!(older.menu_bar_all_displays);
        let chosen: Config = serde_json::from_str(r#"{"menuBarAllDisplays":false}"#)?;
        assert!(!chosen.menu_bar_all_displays);
        Ok(())
    }

    #[test]
    fn the_notch_is_full_black_unless_turned_off() -> Result<(), serde_json::Error> {
        let older: Config = serde_json::from_str("{}")?;
        assert!(older.menu_bar_oled_notch);
        let chosen: Config = serde_json::from_str(r#"{"menuBarOledNotch":false}"#)?;
        assert!(!chosen.menu_bar_oled_notch);
        Ok(())
    }

    #[test]
    fn the_system_monitor_is_off_unless_chosen() -> Result<(), serde_json::Error> {
        assert!(!Config::default().menu_bar_system_monitor);
        let older: Config = serde_json::from_str("{}")?;
        assert!(!older.menu_bar_system_monitor);
        let chosen: Config = serde_json::from_str(r#"{"menuBarSystemMonitor":true}"#)?;
        assert!(chosen.menu_bar_system_monitor);
        Ok(())
    }

    #[test]
    fn the_clock_opens_notifications_and_the_bell_is_off_unless_chosen()
    -> Result<(), serde_json::Error> {
        let older: Config = serde_json::from_str(r#"{"iconSize":56}"#)?;
        assert!(!older.menu_bar_notifications && !older.menu_bar_timer);
        assert!(older.menu_bar_lyrics && older.player_lyrics);
        assert_eq!(older.menu_bar_clock_target, None);
        let chosen: Config = serde_json::from_str(
            r#"{"menuBarNotifications":true,"menuBarTimer":true,"menuBarClockTarget":"C:\\Apps\\Calendar.lnk"}"#,
        )?;
        assert!(chosen.menu_bar_notifications && chosen.menu_bar_timer);
        assert_eq!(
            chosen.menu_bar_clock_target.as_deref(),
            Some(r"C:\Apps\Calendar.lnk")
        );
        assert_eq!(
            serde_json::from_str::<Config>(&serde_json::to_string(&chosen)?)?,
            chosen
        );
        Ok(())
    }

    #[test]
    fn sanitized_should_forget_a_blank_clock_target() {
        let config = Config {
            menu_bar_clock_target: Some(" \t".into()),
            ..Config::default()
        };
        assert_eq!(config.sanitized().menu_bar_clock_target, None);
        let uri = Config {
            menu_bar_clock_target: Some(" outlookcal: ".into()),
            ..Config::default()
        };
        assert_eq!(
            uri.sanitized().menu_bar_clock_target.as_deref(),
            Some("outlookcal:")
        );
    }

    #[test]
    fn load_should_fail_on_invalid_json() {
        let path = scratch("invalid");
        save(&path, &Config::default()).ok();
        fs::write(&path, "esto no es json").ok();
        assert!(matches!(load(&path), Err(ConfigError::Parse { .. })));
    }

    #[test]
    fn dock_geometry_preferences_preserve_defaults_and_accept_small_icons()
    -> Result<(), serde_json::Error> {
        let old: Config = serde_json::from_str("{}")?;
        assert_eq!(old.dock_edge_gap, 8);
        assert!(old.dock_monitor.is_none());
        let config: Config =
            serde_json::from_str(r#"{"iconSize":24,"dockEdgeGap":999,"dockMonitor":"device-b"}"#)?;
        let config = config.sanitized();
        assert_eq!(config.icon_size, 24);
        assert_eq!(config.dock_edge_gap, 32);
        let saved: Config = serde_json::from_str(&serde_json::to_string(&config)?)?;
        assert_eq!(saved.dock_monitor.as_deref(), Some("device-b"));
        assert_eq!((saved.icon_size, saved.dock_edge_gap), (24, 32));
        let empty = Config {
            dock_monitor: Some(" \n".into()),
            ..Config::default()
        }
        .sanitized();
        assert!(empty.dock_monitor.is_none());
        Ok(())
    }

    #[test]
    fn sanitized_should_clamp_icon_size() {
        let config = Config {
            icon_size: 500,
            ..Config::default()
        };
        assert_eq!(config.sanitized().icon_size, ICON_SIZE_RANGE.1);
    }

    #[test]
    fn sanitized_should_never_magnify_below_the_icon_size() {
        let config = Config {
            icon_size: 80,
            magnified_size: 40,
            ..Config::default()
        };
        assert_eq!(config.sanitized().magnified_size, 80);
    }

    #[test]
    fn max_scale_should_be_one_when_magnification_is_off() {
        let config = Config {
            magnification: false,
            ..Config::default()
        };
        assert_eq!(config.max_scale(), 1.0);
    }

    #[test]
    fn genie_should_be_on_by_default() {
        assert!(Config::default().genie);
        assert_eq!(Config::default().genie_speed, GenieSpeed::Fast);
    }

    #[test]
    fn the_dock_stays_at_the_bottom_unless_moved() {
        for json in [r#"{}"#, r#"{"dockPosition":"top"}"#] {
            let config: Config = serde_json::from_str(json).unwrap_or_default();
            assert_eq!(config.dock_position, DockPosition::Bottom);
        }
        let left: Config = serde_json::from_str(r#"{"dockPosition":"left"}"#).unwrap_or_default();
        assert_eq!(left.dock_position, DockPosition::Left);
    }

    #[test]
    fn the_appearance_follows_windows_unless_chosen() {
        // Files from before the setting, and themes from newer versions.
        for json in [
            r#"{}"#,
            r#"{"appearance":"sepia"}"#,
            r#"{"appearance":"auto"}"#,
        ] {
            let config = serde_json::from_str::<Config>(json)
                .unwrap_or_default()
                .sanitized();
            assert_eq!(config.appearance, Appearance::Frosted);
            assert_eq!(config.appearance_mode, AppearanceMode::Auto);
            assert_eq!(config.transparency, DEFAULT_TRANSPARENCY);
        }
        let frosted: Config =
            serde_json::from_str(r#"{"appearance":"frosted"}"#).unwrap_or_default();
        assert_eq!(frosted.appearance, Appearance::Frosted);
    }

    #[test]
    fn older_themes_become_a_glass_and_a_mode() {
        for (old, glass, mode) in [
            ("light", Appearance::Frosted, AppearanceMode::Light),
            ("dark", Appearance::Frosted, AppearanceMode::Dark),
            ("frosted", Appearance::Frosted, AppearanceMode::Auto),
            ("clear", Appearance::LiquidGlass, AppearanceMode::Dark),
            ("liquidGlass", Appearance::LiquidGlass, AppearanceMode::Auto),
            ("aurora", Appearance::LiquidGlass, AppearanceMode::Auto),
        ] {
            let config = serde_json::from_str::<Config>(&format!(r#"{{"appearance":"{old}"}}"#))
                .unwrap_or_default()
                .sanitized();
            assert_eq!(
                (config.appearance, config.appearance_mode),
                (glass, mode),
                "{old}"
            );
            // Already migrated: saving and loading again changes nothing.
            assert_eq!(config.clone().sanitized(), config);
        }
        let chosen = serde_json::from_str::<Config>(
            r#"{"appearance":"liquidGlass","appearanceMode":"light","transparency":80,"menuBarAppearance":"dark"}"#,
        )
        .unwrap_or_default()
        .sanitized();
        assert_eq!(chosen.appearance_mode, AppearanceMode::Light);
        assert_eq!(chosen.transparency, 80);
        assert_eq!(chosen.menu_bar_appearance, Some(Appearance::Frosted));
        let clamped = serde_json::from_str::<Config>(r#"{"transparency":250}"#)
            .unwrap_or_default()
            .sanitized();
        assert_eq!(clamped.transparency, MAX_TRANSPARENCY);
    }

    #[test]
    fn the_dock_corners_default_to_the_macos_shape_and_stay_in_range() {
        let config = serde_json::from_str::<Config>("{}")
            .unwrap_or_default()
            .sanitized();
        assert_eq!(config.dock_corner_radius, DEFAULT_DOCK_CORNER_RADIUS);
        assert!((config.dock_roundness() - 0.30).abs() < 1e-6);
        let round = serde_json::from_str::<Config>(r#"{"dockCornerRadius":400}"#)
            .unwrap_or_default()
            .sanitized();
        assert_eq!(round.dock_corner_radius, MAX_DOCK_CORNER_RADIUS);
        assert!((round.dock_roundness() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_menu_bar_shares_the_dock_theme_unless_given_its_own() -> Result<(), serde_json::Error> {
        // Files from before the setting, and an explicit "same as the dock".
        for json in [
            r#"{"appearance":"aurora"}"#,
            r#"{"menuBarAppearance":null}"#,
        ] {
            let config: Config = serde_json::from_str(json)?;
            assert_eq!(config.menu_bar_appearance, None);
        }
        let own: Config =
            serde_json::from_str(r#"{"appearance":"aurora","menuBarAppearance":"dark"}"#)?;
        assert_eq!(
            (own.appearance, own.menu_bar_appearance),
            (Appearance::LiquidGlass, Some(Appearance::Dark))
        );
        assert_eq!(
            serde_json::from_str::<Config>(&serde_json::to_string(&own)?)?,
            own
        );
        // A theme from a newer version reads as automatic, as for the dock.
        let newer: Config = serde_json::from_str(r#"{"menuBarAppearance":"sepia"}"#)?;
        assert_eq!(newer.menu_bar_appearance, Some(Appearance::Auto));
        Ok(())
    }

    #[test]
    fn aurora_migrates_to_liquid_glass_for_both_surfaces() -> Result<(), serde_json::Error> {
        let old: Config = serde_json::from_str(
            r#"{"appearance":"aurora","menuBarAppearance":"aurora","iconSize":64}"#,
        )?;
        assert_eq!(old.appearance, Appearance::LiquidGlass);
        assert_eq!(old.menu_bar_appearance, Some(Appearance::LiquidGlass));
        assert_eq!(old.icon_size, 64);
        let saved = serde_json::to_value(&old)?;
        assert_eq!(saved["appearance"], "liquidGlass");
        assert_eq!(saved["menuBarAppearance"], "liquidGlass");
        assert_eq!(serde_json::from_value::<Config>(saved)?, old);
        Ok(())
    }

    #[test]
    fn genie_speed_defaults_to_fast_and_preserves_saved_choices() {
        let missing: Config = serde_json::from_str(r#"{}"#).unwrap_or_default();
        assert_eq!(missing.genie_speed, GenieSpeed::Fast);

        let unknown: Config = serde_json::from_str(r#"{"genieSpeed":"warp"}"#).unwrap_or_default();
        assert_eq!(unknown.genie_speed, GenieSpeed::Fast);

        let normal: Config = serde_json::from_str(r#"{"genieSpeed":"normal"}"#).unwrap_or_default();
        assert_eq!(normal.genie_speed, GenieSpeed::Normal);

        let fast: Config = serde_json::from_str(r#"{"genieSpeed":"fast"}"#).unwrap_or_default();
        assert_eq!(fast.genie_speed, GenieSpeed::Fast);

        let faster: Config = serde_json::from_str(r#"{"genieSpeed":"faster"}"#).unwrap_or_default();
        assert_eq!(faster.genie_speed, GenieSpeed::Faster);
        assert!(GenieSpeed::Faster.seconds() < GenieSpeed::Fast.seconds());
        assert!(GenieSpeed::Fast.seconds() < GenieSpeed::Normal.seconds());
    }

    #[test]
    fn load_should_read_files_written_before_camel_case_keys() {
        let path = scratch("legacy-keys");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"version":1,"pinned":["a"],"auto_hide":true}"#).ok();
        let loaded = load(&path).ok().flatten();
        assert_eq!(loaded.map(|config| config.auto_hide), Some(true));
    }
}
